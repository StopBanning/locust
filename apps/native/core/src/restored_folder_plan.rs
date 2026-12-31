//! The local, durable continuation of one reviewed restored-folder Apply.
//! No background work resumes it. Each phase compares the exact old or
//! already-written value under its own store gate before advancing.
use super::{FolderMove, FOLDERS_CHANGED, NOT_SAVED, ONE_UNTOLD};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashSet}, io, path::{Path, PathBuf}};

pub const PLAN_FILE: &str = "restored-folder-plan.json";
pub const WAITING: &str = "A folder move is waiting to finish. Press Apply folders to finish it.";
pub const UNREADABLE: &str = "The saved folder move could not be read. Nothing was changed.";
const MAX_MOVES: usize = 2000;
const MAX_MISSIONS: usize = 8192;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TeamField {
    key: String,
    old: Option<Value>,
    target: Option<Value>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Mission {
    mission: String,
    run: String,
    done: bool,
    /// It could not be told, and will not be: said when the whole move is over, however many presses that took.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    untold: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    reviewed: FolderMove,
    identity: String,
    previous: Option<String>,
    new_id: String,
    fields: Vec<TeamField>,
    teammates: Vec<String>,
    missions: Vec<Mission>,
    registry_done: bool,
    team_done: bool,
}
impl Move {
    fn done(&self) -> bool {
        self.registry_done && self.team_done && self.missions.iter().all(|m| m.done)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    version: u32,
    id: String,
    moves: Vec<Move>,
    complete: bool,
}
impl Plan {
    /// What a finished move says, also when it is asked again because its first answer was lost.
    fn told(&self) -> Result<(), String> {
        if self.moves.iter().flat_map(|one| &one.missions).any(|one| one.untold) { return Err(ONE_UNTOLD.into()); }
        Ok(())
    }
    fn valid(&self) -> bool {
        if self.version != 1 || !crate::ledger::safe_id(&self.id) || self.moves.is_empty()
            || self.moves.len() > MAX_MOVES { return false; }
        let mut ids = HashSet::new();
        let mut destinations = HashSet::new();
        let mut old_paths = HashSet::new();
        let mut new_ids = HashSet::new();
        let mut teammates = HashSet::new();
        let mut missions = HashSet::new();
        self.moves.iter().all(|m| {
            crate::ledger::safe_id(&m.reviewed.id) && !m.identity.is_empty()
                && ids.insert(&m.reviewed.id) && destinations.insert(&m.identity)
                && old_paths.insert(&m.reviewed.old_path) && new_ids.insert(&m.new_id)
                && crate::folders::absolute_anywhere(&m.reviewed.old_path)
                && Path::new(&m.reviewed.path).is_absolute()
                && m.reviewed.old_path != m.reviewed.path
                && m.new_id == crate::people::workspace_id(Path::new(&m.reviewed.path))
                && m.fields.len() == 2
                && m.fields[0].key == "checkCommands" && m.fields[1].key == "checkFixes"
                && m.fields.iter().all(|field| valid_setting(&field.key, &field.old) && valid_setting(&field.key, &field.target)
                    && (field.old.is_none() || field.target.is_none() || field.old == field.target))
                && m.teammates.iter().all(|id| crate::ledger::safe_id(id) && teammates.insert(id))
                && m.missions.iter().all(|one| crate::ledger::safe_id(&one.mission)
                    && crate::ledger::safe_id(&one.run) && missions.insert(&one.mission))
                && (!m.team_done || m.registry_done)
                && (m.team_done || m.missions.iter().all(|one| !one.done))
        }) && missions.len() <= MAX_MISSIONS
            && (!self.complete || self.moves.iter().all(Move::done))
    }
}

fn read(store: &Store) -> Result<Option<Plan>, String> {
    let path = store.check(&store.root().join(PLAN_FILE)).map_err(|_| UNREADABLE)?;
    let Some(value) = crate::scout::store::checked_receipt(&path, crate::store::most_bytes(PLAN_FILE))
        .map_err(|_| UNREADABLE)? else { return Ok(None) };
    let plan: Plan = serde_json::from_value(value).map_err(|_| UNREADABLE)?;
    if !plan.valid() { return Err(UNREADABLE.into()); }
    Ok(Some(plan))
}
fn sync_root(store: &Store) -> Result<(), String> {
    #[cfg(unix)]
    std::fs::File::open(store.root()).and_then(|f| f.sync_all()).map_err(|_| NOT_SAVED.to_owned())?;
    #[cfg(not(unix))]
    let _ = store;
    Ok(())
}
#[cfg(test)]
thread_local! { static FAIL_PLAN_SYNC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
fn save(store: &Store, plan: &Plan) -> Result<(), String> {
    if !plan.valid() { return Err(UNREADABLE.into()); }
    let bytes = serde_json::to_vec(plan).map_err(|_| NOT_SAVED)?;
    if bytes.len() as u64 > crate::store::most_bytes(PLAN_FILE) { return Err(NOT_SAVED.into()); }
    store.save_json(PLAN_FILE, &serde_json::to_value(plan).map_err(|_| NOT_SAVED)?)?;
    #[cfg(test)]
    if FAIL_PLAN_SYNC.with(|slot| slot.replace(false)) { return Err(NOT_SAVED.into()); }
    sync_root(store)
}

pub(super) fn pending(store: &Store) -> Result<Option<(String, Vec<FolderMove>)>, String> {
    Ok(read(store)?.filter(|p| !p.complete).map(|p| (p.id, p.moves.into_iter().map(|m| m.reviewed).collect())))
}

/// The way out of a plan that cannot be read: it is kept under another name, and what it had not moved is found again.
/// One that can be read is only put away when the person was shown that very move and why it cannot be finished.
pub(super) fn set_aside(store: &Store, shown: Option<&str>) -> Result<(), String> {
    crate::shared_write::set_aside(store, PLAN_FILE, || match read(store) {
        Ok(plan) if !plan.as_ref().is_some_and(|plan| !plan.complete && shown == Some(plan.id.as_str())) => Err(FOLDERS_CHANGED.into()),
        _ => Ok(()),
    })
}

pub(super) fn directory_identity(path: &Path) -> Result<String, String> {
    if !path.is_absolute() { return Err(FOLDERS_CHANGED.into()); }
    let held = crate::file_authority::rooted_file(path, &[path.to_owned()]).map_err(|_| FOLDERS_CHANGED)?;
    let meta = held.file.metadata().map_err(|_| FOLDERS_CHANGED)?;
    if !meta.is_dir() { return Err(FOLDERS_CHANGED.into()); }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.ino() == 0 { return Err(FOLDERS_CHANGED.into()); }
        Ok(format!("{}:{}", meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        let (id, _) = crate::store_windows::file_cache_identity(&held.file).map_err(|_| FOLDERS_CHANGED)?;
        Ok(format!("{}:{:?}", id.volume, id.id))
    }
    #[cfg(not(any(unix,windows)))]
    { Err(FOLDERS_CHANGED.into()) }
}
// A turn holds a shared lease of the actual project/folder, the Apply
// holds exclusive leases only of its planned folders. The OS releases
// either one on process death; no process-wide admission freeze.
fn folder_lease(store: &Store, id: &str, exclusive: bool) -> Result<crate::shared_write::Locked, String> {
    use sha2::{Digest, Sha256};
    let dir = store.root().join("restored-folder-operations");
    let name = format!("{:x}", Sha256::digest(id.as_bytes()));
    let file = crate::shared_write::open_at(store, &dir, &name)?;
    let result = if exclusive { file.try_lock() } else { file.try_lock_shared() };
    result.map_err(|_| super::WAIT_FOR_RUNS.to_owned())?;
    Ok(crate::shared_write::Locked::new(file))
}
fn reserve<P: AsRef<Path>>(store: &Store, paths: impl IntoIterator<Item = P>, exclusive: bool)
    -> Result<BTreeMap<String, crate::shared_write::Locked>, String> {
    let mut ids = std::collections::BTreeSet::new();
    for path in paths { ids.insert(directory_identity(path.as_ref())?); }
    ids.into_iter().map(|id| Ok((id.clone(), folder_lease(store, &id, exclusive)?))).collect()
}
pub(super) fn run_lease(store: &Store, paths: &[&Path]) -> Result<Vec<crate::shared_write::Locked>, String> {
    let mut leases = BTreeMap::new();
    for path in paths {
        // A plan only holds folders it could identify, so one that cannot be (a network drive, a OneDrive folder on
        // Windows) is in none, and a run there has nothing to wait for.
        let Ok(id) = directory_identity(path) else { continue };
        if !leases.contains_key(&id) {
            let lease = folder_lease(store, &id, false)?;
            leases.insert(id, lease);
        }
    }
    // A plan that cannot be read names no folder. Its card says so; it does not stop every message in Locust.
    if read(store).ok().flatten().is_some_and(|plan| !plan.complete && plan.moves.iter().any(|one| leases.contains_key(&one.identity))) {
        return Err(WAITING.into());
    }
    Ok(leases.into_values().collect())
}
fn valid_setting(key: &str, value: &Option<Value>) -> bool {
    match (key, value) {
        ("checkCommands" | "checkFixes", None) => true,
        ("checkCommands", Some(command)) => command.as_str().and_then(crate::edit_check::parsed_check_command).is_some(),
        ("checkFixes", Some(tries)) => tries.as_u64().is_some_and(|n| (1..=5).contains(&n)),
        _ => false,
    }
}
fn field(settings: &Value, key: &str, id: &str) -> Result<Option<Value>, String> {
    if !settings.is_object() && !settings.is_null() { return Err(FOLDERS_CHANGED.into()); }
    match settings.get(key) {
        None => Ok(None),
        Some(Value::Object(rows)) => Ok(rows.get(id).cloned()),
        _ => Err(FOLDERS_CHANGED.into()),
    }
}
fn team_plan(team: &Value, reviewed: &FolderMove, new_id: &str) -> Result<(Vec<TeamField>, Vec<String>), String> {
    let settings = &team["settings"];
    let fields = ["checkCommands", "checkFixes"].into_iter().map(|key| {
        let old = field(settings, key, &reviewed.id)?;
        let target = field(settings, key, new_id)?;
        if !valid_setting(key,&old) || !valid_setting(key,&target)
            || (old.is_some() && target.is_some() && old != target) { return Err(FOLDERS_CHANGED.to_owned()); }
        Ok(TeamField {key: key.into(), old, target})
    }).collect::<Result<Vec<_>,String>>()?;
    let teammates = team["teammates"].as_array().ok_or(FOLDERS_CHANGED)?
        .iter().filter(|row| row["folder"] == reviewed.old_path)
        .map(|row| crate::native::safe_id(&row["teammateId"]).map(str::to_owned).ok_or(FOLDERS_CHANGED.to_owned()))
        .collect::<Result<Vec<_>,_>>()?;
    Ok((fields, teammates))
}

fn prepare(store: &Store, reviewed: &[FolderMove]) -> Result<Plan, String> {
    if reviewed.is_empty() || reviewed.len() > MAX_MOVES { return Err(FOLDERS_CHANGED.into()); }
    let known = crate::folders::load(store)?;
    let team = crate::people::team(store)?;
    let mut moves = Vec::with_capacity(reviewed.len());
    for one in reviewed {
        let old = known.iter().find(|f| f.id == one.id && f.path == one.old_path).ok_or(FOLDERS_CHANGED)?;
        if super::directory_exists(&one.old_path) || !Path::new(&one.path).is_absolute() { return Err(FOLDERS_CHANGED.into()); }
        let identity = directory_identity(Path::new(&one.path))?;
        let new_id = crate::people::workspace_id(Path::new(&one.path));
        let (fields, teammates) = team_plan(&team, one, &new_id)?;
        moves.push(Move {reviewed: one.clone(), identity, previous: old.previous_path.clone(), new_id,
            fields, teammates, missions: Vec::new(), registry_done: false, team_done: false});
    }
    let dir = store.ledger_dir().map_err(|_| NOT_SAVED)?;
    let mut mission_count = 0usize;
    match std::fs::read_dir(&dir) {
        Ok(files) => for file in files {
            let file = file.map_err(|_| NOT_SAVED)?;
            if file.path().extension().is_none_or(|ext| ext != "jsonl") { continue; }
            if !file.file_type().map_err(|_| NOT_SAVED)?.is_file() { return Err(NOT_SAVED.into()); }
            // A conversation whose first record cannot be read names no folder (an empty file Locust stopped writing).
            let Some(meta) = crate::ledger::read_metadata(&file.path()) else { continue };
            let Some(one) = moves.iter_mut().find(|m| meta.workspace_id.as_deref() == Some(m.reviewed.id.as_str())) else { continue };
            let mission = meta.mission_id;
            let run = meta.run_id.ok_or(NOT_SAVED)?;
            if file.file_name().to_str() != Some(format!("{mission}.jsonl").as_str()) { return Err(NOT_SAVED.into()); }
            mission_count += 1;
            if mission_count > MAX_MISSIONS { return Err(NOT_SAVED.into()); }
            one.missions.push(Mission {mission, run, done: false, untold: false});
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => {},
        Err(_) => return Err(NOT_SAVED.into()),
    }
    for one in &mut moves { one.missions.sort_by(|a,b| a.mission.cmp(&b.mission)); }
    let plan = Plan {version: 1, id: crate::native::uuid_v4().map_err(|_| NOT_SAVED)?, moves, complete: false};
    if !plan.valid() { return Err(FOLDERS_CHANGED.into()); }
    Ok(plan)
}

// One lock and one raw-current team write. New fields, unrelated settings,
// newly added teammates, and the newest choice for another teammate survive.
fn apply_team(store: &Store, one: &Move) -> Result<(), String> {
    let _gate = crate::people::hold_writes_for(store)?;
    let mut raw = crate::people::team_locked(store)?;
    let settings = &raw["settings"];
    for change in &one.fields {
        let from = field(settings, &change.key, &one.reviewed.id)?;
        let target = field(settings, &change.key, &one.new_id)?;
        if from != change.old || (target != change.target && target != change.old) { return Err(FOLDERS_CHANGED.into()); }
    }
    let rows = raw["teammates"].as_array().ok_or(FOLDERS_CHANGED)?;
    for id in &one.teammates {
        let mut matching = rows.iter().filter(|r| r["teammateId"] == id.as_str());
        let row = matching.next().ok_or(FOLDERS_CHANGED)?;
        if matching.next().is_some() || (row["folder"] != one.reviewed.old_path && row["folder"] != one.reviewed.path) {
            return Err(FOLDERS_CHANGED.into());
        }
    }
    let before = raw.clone();
    for change in &one.fields {
        if let Some(value) = &change.old {
            if raw["settings"].is_null() { raw["settings"] = json!({}); }
            if raw["settings"][change.key.as_str()].is_null() { raw["settings"][change.key.as_str()] = json!({}); }
            raw["settings"][change.key.as_str()][one.new_id.as_str()] = value.clone();
        }
    }
    for row in raw["teammates"].as_array_mut().ok_or(FOLDERS_CHANGED)? {
        if row["teammateId"].as_str().is_some_and(|id| one.teammates.iter().any(|m| m == id)) {
            row["folder"] = json!(one.reviewed.path);
        }
    }
    if raw != before {
        store.save_json("teammates.json", &raw)?;
        sync_root(store)?;
    }
    Ok(())
}

pub(super) fn apply(store: &Store, reviewed: &[FolderMove], plan_id: Option<&str>) -> (Vec<FolderMove>, Result<(), String>) {
    let mut applied = Vec::new();
    let result = (|| {
        let _gate = crate::shared_write::lock(store, PLAN_FILE)?;
        let existing = read(store)?;
        let paths: Vec<PathBuf> = if let Some(plan) = existing.as_ref().filter(|p| !p.complete || plan_id == Some(p.id.as_str())) {
            plan.moves.iter().map(|m| PathBuf::from(&m.reviewed.path)).collect()
        } else {
            reviewed.iter().map(|m| PathBuf::from(&m.path)).collect()
        };
        let reserved = reserve(store, &paths, true)?;
        let mut plan = match existing {
            Some(plan) if plan_id == Some(plan.id.as_str()) => {
                if reviewed != plan.moves.iter().map(|m| m.reviewed.clone()).collect::<Vec<_>>() {
                    return Err(FOLDERS_CHANGED.into());
                }
                plan
            },
            Some(plan) if !plan.complete => {
                // A lost initial answer retains the exact accepted group.
                // Only an exact repeat of those original reviewed rows can resume.
                if plan_id.is_some() || reviewed != plan.moves.iter().map(|m| m.reviewed.clone()).collect::<Vec<_>>() {
                    return Err(WAITING.into());
                }
                plan
            }
            Some(plan) if reviewed == plan.moves.iter().map(|m| m.reviewed.clone()).collect::<Vec<_>>() => plan,
            _ if plan_id.is_none() => {
                let plan = prepare(store, reviewed)?;
                if !plan.moves.iter().all(|m| reserved.contains_key(&m.identity)) {
                    return Err(FOLDERS_CHANGED.into());
                }
                // Whole plan durably published before the first registry write.
                save(store, &plan)?;
                plan
            }
            _ => return Err(FOLDERS_CHANGED.into()),
        };
        if plan.complete {
            // Replaying a completed positive receipt cannot select a
            // project the person has since moved or replaced.
            for one in &plan.moves {
                if !reserved.contains_key(&one.identity) { return Err(FOLDERS_CHANGED.into()); }
                crate::folders::move_folder_reviewed(store, &one.reviewed.id, &one.reviewed.old_path,
                    &one.reviewed.path, one.previous.as_deref(), true, &one.identity)?;
            }
            sync_root(store)?;
            applied.extend(plan.moves.iter().map(|m| m.reviewed.clone()));
            return plan.told();
        }
        if !plan.moves.iter().all(|m| reserved.contains_key(&m.identity)) {
            return Err(FOLDERS_CHANGED.into());
        }
        // A preceding write could have lost its directory-sync answer.
        sync_root(store)?;
        let dir = store.ledger_dir().map_err(|_| NOT_SAVED)?;
        let mut refused = false;
        for i in 0..plan.moves.len() {
            let one = &plan.moves[i];
            if directory_identity(Path::new(&one.reviewed.path))? != one.identity { return Err(FOLDERS_CHANGED.into()); }
            // Recheck the registry even for a completed phase, in case a
            // newer owner moved it again. Never roll back that owner.
            crate::folders::move_folder_reviewed(store, &one.reviewed.id, &one.reviewed.old_path,
                &one.reviewed.path, one.previous.as_deref(), one.registry_done, &one.identity)?;
            if !one.registry_done {
                sync_root(store)?;
                plan.moves[i].registry_done = true;
                save(store, &plan)?;
            }
            if !plan.moves[i].team_done {
                if directory_identity(Path::new(&plan.moves[i].reviewed.path))? != plan.moves[i].identity { return Err(FOLDERS_CHANGED.into()); }
                apply_team(store, &plan.moves[i])?;
                plan.moves[i].team_done = true;
                save(store, &plan)?;
            }
            for j in 0..plan.moves[i].missions.len() {
                let mut untold = false;
                let one = &plan.moves[i];
                let mission = &one.missions[j];
                if mission.done { continue; }
                if directory_identity(Path::new(&one.reviewed.path))? != one.identity { return Err(FOLDERS_CHANGED.into()); }
                let path = store.write_path(&mission.mission).map_err(|_| NOT_SAVED)?;
                if path.parent() != Some(dir.as_path()) { return Err(NOT_SAVED.into()); }
                let message = format!("Folder moved from {} to {}.", one.reviewed.old_path, one.reviewed.path);
                match crate::ledger_write::append_folder_move_once(&path, &mission.mission, &mission.run,
                    &one.reviewed.id, &plan.id, &message) {
                    Ok(()) => {}
                    // Deleted, or in the Trash, since the move was reviewed: there is nobody to tell.
                    Err(why) if why.kind() == io::ErrorKind::NotFound => {}
                    // One that has changed or cannot be read is never told, on this press or the next: the move goes on
                    // without it, or its folder would wait for ever and no message could be sent there.
                    Err(why) if why.kind() == io::ErrorKind::InvalidData => untold = true,
                    Err(_) => {
                        // Healthy reviewed records continue even when another
                        // has an unreadable tail. Each phase is kept.
                        refused = true;
                        continue;
                    }
                }
                plan.moves[i].missions[j].done = true;
                plan.moves[i].missions[j].untold = untold;
                save(store, &plan)?;
            }
            if plan.moves[i].done() {
                applied.push(plan.moves[i].reviewed.clone());
            }
        }
        if refused || !plan.moves.iter().all(Move::done) { return Err(NOT_SAVED.into()); }
        plan.complete = true;
        save(store, &plan)?;
        plan.told()
    })();
    (applied, result)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture {
        root: PathBuf,
        store: Store,
        moved: FolderMove,
        other: PathBuf,
    }
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("locust-folder-plan-{}", crate::invariants::unique_nanos()));
            let destination = root.join("work").join("destination");
            let other = root.join("work").join("other");
            std::fs::create_dir_all(&destination).unwrap();
            std::fs::create_dir(&other).unwrap();
            let store = Store::new(root.join("native"), root.join("electron")).unwrap();
            let old = root.join("work").join("not-present");
            let id = crate::people::workspace_id(&old);
            let moved = FolderMove {id: id.clone(), old_path: old.to_string_lossy().into_owned(), path: destination.to_string_lossy().into_owned()};
            crate::folders::learn(&store,&[(id.clone(),moved.old_path.clone())]).unwrap();
            store.save_json("teammates.json", &json!({
                "schemaVersion":1,"missionOwners":{}, "teammates":[
                    {"teammateId":"tm_one","name":"Sample","role":"Custom","hue":"teal","createdAt":"2026-09-23T05:00:00.000Z","folder":moved.old_path}
                ],"settings":{"checkCommands":{(id.clone()):"sample check"},"checkFixes":{(id.clone()):2},"replySize":"large"}
            })).unwrap();
            Self{root,store,moved,other}
        }
        fn reviewed(&self) -> &[FolderMove] { std::slice::from_ref(&self.moved) }
        fn ready(&self) -> Plan {
            let p = prepare(&self.store,self.reviewed()).unwrap();
            save(&self.store,&p).unwrap();
            p
        }
        fn registry(&self) -> Option<String> {
            crate::folders::path_of(&self.store,&self.moved.id).unwrap()
        }
        fn ledger(&self, id: &str) -> PathBuf {
            let meta=json!({"workspaceId":self.moved.id,"mode":"ask"});
            crate::ledger_write::LedgerWriter::create_runtime_with(&self.store,id,"Made up words","model","fixture","codex",&[],None,&meta).unwrap();
            self.store.ledger_dir().unwrap().join(format!("{id}.jsonl"))
        }
    }
    impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); } }

    #[test]
    fn a_refused_plan_sync_never_moves_a_folder_and_the_next_press_can_finish() {
        let f=Fixture::new();
        FAIL_PLAN_SYNC.with(|slot|slot.set(true));
        assert!(apply(&f.store,f.reviewed(),None).1.is_err());
        assert_eq!(f.registry().as_deref(),Some(f.moved.old_path.as_str()));
        let (id, reviewed)=pending(&f.store).unwrap().unwrap();
        assert_eq!(reviewed,f.reviewed());
        apply(&f.store,&reviewed,Some(&id)).1.unwrap();
        assert_eq!(f.registry().as_deref(),Some(f.moved.path.as_str()));
    }

    #[test]
    fn a_durable_plan_does_not_move_anything_until_a_deliberate_apply() {
        let f=Fixture::new();
        let p=f.ready();
        assert_eq!(f.registry().as_deref(),Some(f.moved.old_path.as_str()));
        let pending=pending(&f.store).unwrap().unwrap();
        assert_eq!(pending,(p.id.clone(),vec![f.moved.clone()]));
        assert_eq!(f.registry().as_deref(),Some(f.moved.old_path.as_str()));
        apply(&f.store,f.reviewed(),Some(&p.id)).1.unwrap();
        assert_eq!(f.registry().as_deref(),Some(f.moved.path.as_str()));
        assert!(self::pending(&f.store).unwrap().is_none());
    }

    #[test]
    fn a_lost_registry_and_marker_receipt_recovers_the_same_move_once() {
        let f=Fixture::new();
        let ledger=f.ledger("mission_sample");
        let mut p=f.ready();
        let one=&p.moves[0];
        // The two phase owners have published their exact results, but the
        // plan's phase write had not reached the disk.
        crate::folders::move_folder_reviewed(&f.store,&one.reviewed.id,&one.reviewed.old_path,&one.reviewed.path,one.previous.as_deref(),false,&one.identity).unwrap();
        apply_team(&f.store,one).unwrap();
        let mission=&one.missions[0];
        let message=format!("Folder moved from {} to {}.",one.reviewed.old_path,one.reviewed.path);
        crate::ledger_write::append_folder_move_once(&ledger,&mission.mission,&mission.run,&one.reviewed.id,&p.id,&message).unwrap();
        let original=std::fs::read(&ledger).unwrap();
        // A fresh owner reloads the still-pending before-image plan.
        p=read(&f.store).unwrap().unwrap();
        assert!(!p.moves[0].registry_done&&!p.moves[0].team_done&&!p.moves[0].missions[0].done);
        apply(&f.store,f.reviewed(),Some(&p.id)).1.unwrap();
        assert_eq!(std::fs::read(&ledger).unwrap(),original,"the existing marker is never repeated");
    }

    #[test]
    fn a_conversation_with_another_run_or_folder_gets_no_note_about_the_move() {
        let f=Fixture::new();
        let ledger=f.ledger("mission_sample");
        let p=f.ready();
        let one=&p.moves[0];
        let run=one.missions[0].run.as_str();
        let before=std::fs::read(&ledger).unwrap();
        let note=|run:&str,workspace:&str|crate::ledger_write::append_folder_move_once(&ledger,"mission_sample",run,workspace,&p.id,"Folder moved.");
        assert_eq!(note("run_of_another",&one.reviewed.id).unwrap_err().kind(),io::ErrorKind::InvalidData);
        assert_eq!(note(run,"ws_another").unwrap_err().kind(),io::ErrorKind::InvalidData);
        assert_eq!(std::fs::read(&ledger).unwrap(),before);
        note(run,&one.reviewed.id).unwrap();
        assert_ne!(std::fs::read(&ledger).unwrap(),before);
    }

    #[test]
    fn unrelated_new_settings_and_team_members_survive_the_exact_plan() {
        let f=Fixture::new();
        let p=f.ready();
        let mut raw=crate::people::team(&f.store).unwrap();
        raw["settings"]["anotherSetting"]=json!("another choice");
        raw["teammates"][0]["name"]=json!("New name");
        raw["teammates"].as_array_mut().unwrap().push(json!({"teammateId":"tm_added","folder":f.moved.old_path}));
        f.store.save_json("teammates.json",&raw).unwrap();
        apply(&f.store,f.reviewed(),Some(&p.id)).1.unwrap();
        let after=crate::people::team(&f.store).unwrap();
        assert_eq!(after["settings"]["anotherSetting"],"another choice");
        assert_eq!(after["teammates"][0]["name"],"New name");
        assert_eq!(after["teammates"][0]["folder"],f.moved.path);
        assert_eq!(after["teammates"][1]["folder"],f.moved.old_path);
    }

    #[test]
    fn a_newer_choice_for_the_target_is_not_overwritten_and_the_plan_waits() {
        let f=Fixture::new();
        let p=f.ready();
        let mut raw=crate::people::team(&f.store).unwrap();
        let target=p.moves[0].new_id.as_str();
        raw["settings"]["checkCommands"][target]=json!("new check");
        f.store.save_json("teammates.json",&raw).unwrap();
        assert!(apply(&f.store,f.reviewed(),Some(&p.id)).1.is_err());
        assert_eq!(crate::people::team(&f.store).unwrap(),raw);
        assert_eq!(f.registry().as_deref(),Some(f.moved.path.as_str()),"no rollback");
        assert!(pending(&f.store).unwrap().is_some());
    }

    #[test]
    fn a_duplicate_current_teammate_is_not_changed_by_the_planned_id() {
        let f=Fixture::new();
        let p=f.ready();
        let mut raw=crate::people::team(&f.store).unwrap();
        let mut duplicate=raw["teammates"][0].clone();
        duplicate["folder"]=json!(f.other);
        raw["teammates"].as_array_mut().unwrap().push(duplicate);
        f.store.save_json("teammates.json",&raw).unwrap();
        assert!(apply(&f.store,f.reviewed(),Some(&p.id)).1.is_err());
        assert_eq!(crate::people::team(&f.store).unwrap(),raw);
        assert!(pending(&f.store).unwrap().is_some());
    }

    #[test]
    fn a_bad_saved_check_is_not_copied_into_another_folder() {
        let f=Fixture::new();
        let mut raw=crate::people::team(&f.store).unwrap();
        raw["settings"]["checkCommands"][f.moved.id.as_str()]=json!(42);
        f.store.save_json("teammates.json",&raw).unwrap();
        assert!(apply(&f.store,f.reviewed(),None).1.is_err());
        assert_eq!(crate::people::team(&f.store).unwrap(),raw);
        assert!(pending(&f.store).unwrap().is_none());
        assert_eq!(f.registry().as_deref(),Some(f.moved.old_path.as_str()));
    }

    #[test]
    fn a_replaced_target_or_a_new_registry_choice_stays_unmodified() {
        for replace_target in [false,true] {
            let f=Fixture::new();
            let p=f.ready();
            let target=Path::new(&f.moved.path);
            let expected=if replace_target {
                std::fs::rename(target,f.root.join("original-directory")).unwrap();
                std::fs::create_dir(target).unwrap();
                f.moved.old_path.clone()
            } else {
                crate::folders::move_folder(&f.store,&f.moved.id,&f.other).unwrap();
                f.other.to_string_lossy().into_owned()
            };
            assert!(apply(&f.store,f.reviewed(),Some(&p.id)).1.is_err());
            assert_eq!(f.registry().as_deref(),Some(expected.as_str()));
            assert!(pending(&f.store).unwrap().is_some());
        }
    }

    #[test]
    fn no_new_mission_is_adopted_after_the_plan_was_reviewed() {
        let f=Fixture::new();
        let old=f.ledger("mission_sample");
        let p=f.ready();
        let newer=f.ledger("mission_newer");
        let bytes=std::fs::read(&newer).unwrap();
        apply(&f.store,f.reviewed(),Some(&p.id)).1.unwrap();
        assert_eq!(std::fs::read(&newer).unwrap(),bytes);
        assert!(std::fs::read_to_string(old).unwrap().contains("host.folder_moved"));
    }

    #[test]
    fn an_active_run_holds_only_its_own_restore_folder_and_a_pending_plan_is_not_a_send() {
        let f=Fixture::new();
        let target=Path::new(&f.moved.path);
        let active=run_lease(&f.store,&[target]).unwrap();
        assert!(apply(&f.store,f.reviewed(),None).1.is_err());
        assert!(pending(&f.store).unwrap().is_none());
        assert_eq!(f.registry().as_deref(),Some(f.moved.old_path.as_str()));
        drop(active);
        let unrelated=run_lease(&f.store,&[&f.other]).unwrap();
        let p=f.ready();
        assert!(run_lease(&f.store,&[target]).is_err());
        apply(&f.store,f.reviewed(),Some(&p.id)).1.unwrap();
        assert!(run_lease(&f.store,&[target]).is_ok());
        drop(unrelated);
    }

    #[test]
    fn a_completed_receipt_refuses_to_reselect_a_newer_folder_choice() {
        let f=Fixture::new();
        let p=f.ready();
        apply(&f.store,f.reviewed(),Some(&p.id)).1.unwrap();
        crate::folders::move_folder(&f.store,&f.moved.id,&f.other).unwrap();
        let (applied, result)=apply(&f.store,f.reviewed(),Some(&p.id));
        assert!(result.is_err()&&applied.is_empty());
        assert_eq!(f.registry(),Some(f.other.to_string_lossy().into_owned()));
    }

    #[test]
    fn unreadable_plan_is_not_an_empty_plan() {
        let f=Fixture::new();
        let path=f.store.root().join(PLAN_FILE);
        std::fs::write(&path,b"unreadable plan fixture").unwrap();
        assert!(pending(&f.store).is_err());
        assert!(apply(&f.store,f.reviewed(),None).1.is_err());
        assert_eq!(std::fs::read(&path).unwrap(),b"unreadable plan fixture");
        assert_eq!(f.registry().as_deref(),Some(f.moved.old_path.as_str()));
        assert!(run_lease(&f.store,&[Path::new(&f.moved.path)]).is_ok(),"it does not stop a message");
        set_aside(&f.store,None).unwrap();
        assert!(pending(&f.store).unwrap().is_none());
        assert!(set_aside(&f.store,None).is_err(),"only one that cannot be read");
        let kept=std::fs::read_dir(f.store.root()).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("restored-folder-plan.json.unreadable-")).expect("it is kept");
        assert_eq!(std::fs::read(kept.path()).unwrap(),b"unreadable plan fixture");
        assert!(apply(&f.store,f.reviewed(),None).1.is_ok(),"and the folder can be moved again");
    }

    #[test]
    fn a_plan_that_can_be_read_is_never_set_aside() {
        let f=Fixture::new();
        let p=f.ready();
        assert!(set_aside(&f.store,None).is_err());
        assert_eq!(pending(&f.store).unwrap().unwrap().0,p.id,"the move still waits to be finished");
    }

    #[test]
    fn a_waiting_plan_is_set_aside_only_by_its_own_name() {
        let f=Fixture::new();
        let p=f.ready();
        assert!(set_aside(&f.store,Some("another-plan")).is_err());
        assert_eq!(pending(&f.store).unwrap().unwrap().0,p.id);
        set_aside(&f.store,Some(&p.id)).unwrap();
        assert!(pending(&f.store).unwrap().is_none());
        assert!(run_lease(&f.store,&[Path::new(&f.moved.path)]).is_ok(),"nothing holds the folder any more");
        // One that is finished is a receipt, not a plan that waits.
        let p=f.ready();
        apply(&f.store,f.reviewed(),Some(&p.id)).1.unwrap();
        assert!(set_aside(&f.store,Some(&p.id)).is_err());
    }

    #[test]
    fn a_plan_another_window_finishes_meanwhile_is_not_set_aside() {
        let f=Fixture::new();
        let p=f.ready();
        let id=p.id.clone();
        let other=crate::shared_write::lock(&f.store,PLAN_FILE).unwrap();
        let store=f.store.clone();
        crate::shared_write::on_contention_for_test(move || {
            let mut p=p;
            for one in &mut p.moves { one.registry_done=true; one.team_done=true; }
            p.complete=true;
            save(&store,&p).unwrap();
            drop(other);
        });
        assert_eq!(set_aside(&f.store,Some(&id)),Err(FOLDERS_CHANGED.into()));
        assert!(read(&f.store).unwrap().is_some_and(|p| p.complete),"the finished move's receipt stays");
    }

    #[test]
    fn a_conversation_deleted_since_the_move_was_reviewed_does_not_hold_the_folder() {
        let f=Fixture::new();
        let ledger=f.ledger("mission_sample");
        let p=f.ready();
        std::fs::remove_file(&ledger).unwrap();
        apply(&f.store,f.reviewed(),Some(&p.id)).1.unwrap();
        assert!(!ledger.exists(),"it is not made again");
        assert!(pending(&f.store).unwrap().is_none());
        assert!(run_lease(&f.store,&[Path::new(&f.moved.path)]).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_teammate_given_another_folder_while_the_rest_waits_keeps_it() {
        use std::os::unix::fs::PermissionsExt;
        let may=|path:&Path,mode| std::fs::set_permissions(path,std::fs::Permissions::from_mode(mode)).unwrap();
        let f=Fixture::new();
        let ledger=f.ledger("mission_sample");
        let p=f.ready();
        // A refusal that passes: the file may not be opened for the moment.
        may(&ledger,0o000);
        assert!(apply(&f.store,f.reviewed(),Some(&p.id)).1.is_err());
        let waiting=read(&f.store).unwrap().unwrap();
        assert!(waiting.moves[0].team_done&&!waiting.moves[0].missions[0].done);
        let mut team=crate::people::team(&f.store).unwrap();
        assert_eq!(team["teammates"][0]["folder"],f.moved.path);
        team["teammates"][0]["folder"]=json!(f.other);
        f.store.save_json("teammates.json",&team).unwrap();
        may(&ledger,0o600);
        apply(&f.store,f.reviewed(),Some(&p.id)).1.unwrap();
        assert_eq!(crate::people::team(&f.store).unwrap()["teammates"][0]["folder"],json!(f.other));
        assert!(pending(&f.store).unwrap().is_none());
    }

    #[test]
    fn a_folder_that_cannot_be_identified_does_not_stop_a_message() {
        let f=Fixture::new();
        assert!(directory_identity(Path::new("a/relative/one")).is_err());
        assert!(run_lease(&f.store,&[Path::new("a/relative/one")]).unwrap().is_empty());
        assert_eq!(run_lease(&f.store,&[Path::new("a/relative/one"),Path::new(&f.moved.path),Path::new(&f.moved.path)]).unwrap().len(),1);
    }

    #[test]
    fn an_empty_conversation_file_of_another_folder_does_not_stop_the_move() {
        let f=Fixture::new();
        let ledger=f.ledger("mission_sample");
        // Another conversation whose file was made but never written (Locust stopped at that moment).
        std::fs::write(f.store.ledger_dir().unwrap().join("mission_other.jsonl"),b"").unwrap();
        apply(&f.store,f.reviewed(),None).1.unwrap();
        assert_eq!(f.registry().as_deref(),Some(f.moved.path.as_str()));
        assert!(std::fs::read_to_string(ledger).unwrap().contains("host.folder_moved"));
    }

    #[cfg(unix)]
    #[test]
    fn a_skipped_conversation_is_reported_after_retrying_another() {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;

        let f = Fixture::new();
        let damaged = f.ledger("mission_a");
        let retry = f.ledger("mission_b");
        let plan = f.ready();
        std::fs::OpenOptions::new().append(true).open(damaged).unwrap()
            .write_all(b"{\"recordType\":").unwrap();
        let mode = |bits| std::fs::set_permissions(&retry, std::fs::Permissions::from_mode(bits)).unwrap();
        mode(0o400);
        assert_eq!(apply(&f.store, f.reviewed(), Some(&plan.id)).1, Err(NOT_SAVED.into()));
        assert!(pending(&f.store).unwrap().is_some());
        mode(0o600);
        assert_eq!(apply(&f.store, f.reviewed(), Some(&plan.id)).1, Err(ONE_UNTOLD.into()));
        // The answer was lost and the move is asked again: it is over, and still says one was left out.
        let (applied, said) = apply(&f.store, f.reviewed(), Some(&plan.id));
        assert_eq!((applied.as_slice(), said), (f.reviewed(), Err(ONE_UNTOLD.into())));
    }

    #[test]
    fn a_conversation_whose_last_line_was_cut_off_does_not_hold_the_moved_folder_for_ever() {
        use std::io::Write;
        let f=Fixture::new();
        let ledger=f.ledger("mission_sample");
        // Locust stopped while it was writing: the last line has no end.
        std::fs::OpenOptions::new().append(true).open(&ledger).unwrap().write_all(b"{\"recordType\":\"mission.ev").unwrap();
        assert_eq!(apply(&f.store,f.reviewed(),None).1,Err(ONE_UNTOLD.to_owned()),"it says the folders were moved");
        assert_eq!(f.registry().as_deref(),Some(f.moved.path.as_str()));
        // The card says to press Apply folders again; the person does.
        if let Some((id,reviewed))=pending(&f.store).unwrap() { let _=apply(&f.store,&reviewed,Some(&id)); }
        assert!(pending(&f.store).unwrap().is_none(),"the move finishes");
        assert!(run_lease(&f.store,&[Path::new(&f.moved.path)]).is_ok(),"a message in the moved folder can be sent");
    }

    #[test]
    fn a_saved_move_written_by_another_version_is_not_acted_on() {
        let f=Fixture::new();
        f.ready();
        let path=f.store.root().join(PLAN_FILE);
        let mut saved: Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        saved["version"]=json!(2);
        std::fs::write(&path,serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(pending(&f.store),Err(UNREADABLE.to_owned()));
        assert!(apply(&f.store,f.reviewed(),None).1.is_err());
        assert_eq!(f.registry().as_deref(),Some(f.moved.old_path.as_str()),"nothing was moved");
    }

    #[test]
    fn a_finished_move_pressed_again_after_an_older_folder_list_came_back_moves_nothing() {
        // The folder list from before the move is put back (an older backup). A second press on the finished move's
        // card, whose answer was lost, does not move the folder again on its old receipt.
        let f=Fixture::new();
        let list=f.store.root().join(crate::folders::FOLDERS_FILE);
        let before=std::fs::read(&list).unwrap();
        let p=f.ready();
        apply(&f.store,f.reviewed(),Some(&p.id)).1.unwrap();
        assert_eq!(f.registry().as_deref(),Some(f.moved.path.as_str()));
        std::fs::write(&list,&before).unwrap();
        assert!(apply(&f.store,f.reviewed(),Some(&p.id)).1.is_err());
        assert_eq!(f.registry().as_deref(),Some(f.moved.old_path.as_str()));
    }

    #[test]
    fn a_conversation_replaced_after_the_move_was_reviewed_is_not_written_to() {
        // The plan names each conversation by its run. One put back from another computer under the same name since is
        // not the one reviewed, and gets no note of this move.
        let f=Fixture::new();
        let ledger=f.ledger("mission_sample");
        let p=f.ready();
        // Same conversation name, another run: written somewhere else and put here since.
        let text=std::fs::read_to_string(&ledger).unwrap().replace("\"runId\":\"run_mission_sample\"","\"runId\":\"run_from_elsewhere\"");
        assert!(text.contains("run_from_elsewhere"));
        std::fs::remove_file(&ledger).unwrap();
        std::fs::write(&ledger,&text).unwrap();
        let (replaced,bytes)=(ledger.clone(),text.into_bytes());
        assert_eq!(apply(&f.store,f.reviewed(),Some(&p.id)).1,Err(ONE_UNTOLD.to_owned()));
        assert_eq!(std::fs::read(&replaced).unwrap(),bytes);
        assert!(pending(&f.store).unwrap().is_none(),"and the folder does not wait for it");
    }
    #[test]
    fn a_press_for_another_choice_does_not_finish_the_move_that_is_waiting() {
        // A move was reviewed and is waiting. The person now picks another place for the same project: that press is
        // told a move is waiting, and the waiting one is not finished in its name.
        let f=Fixture::new();
        let p=f.ready();
        let instead=FolderMove{id:f.moved.id.clone(),old_path:f.moved.old_path.clone(),path:f.other.to_string_lossy().into_owned()};
        let (applied,result)=apply(&f.store,std::slice::from_ref(&instead),None);
        assert_eq!(result,Err(WAITING.to_owned()));
        assert!(applied.is_empty());
        assert_eq!(f.registry().as_deref(),Some(f.moved.old_path.as_str()),"nothing moved");
        assert_eq!(pending(&f.store).unwrap(),Some((p.id,vec![f.moved.clone()])),"the reviewed move still waits for its own press");
    }

    #[test]
    fn a_project_whose_old_folder_is_back_is_not_moved() {
        let f=Fixture::new();
        std::fs::create_dir_all(&f.moved.old_path).unwrap();
        let (applied,result)=apply(&f.store,f.reviewed(),None);
        assert_eq!(result,Err(FOLDERS_CHANGED.to_owned()));
        assert!(applied.is_empty());
        assert_eq!(f.registry().as_deref(),Some(f.moved.old_path.as_str()));
        assert!(pending(&f.store).unwrap().is_none());
    }

    #[test]
    fn a_conversation_whose_note_cannot_be_confirmed_keeps_the_move_waiting() {
        // The conversation already holds a note of this move in other words: it is neither told again nor counted as
        // told, and the move waits for a later press rather than being called finished.
        let f=Fixture::new();
        let ledger=f.ledger("mission_sample");
        let p=f.ready();
        let one=&p.moves[0];
        let mission=&one.missions[0];
        crate::ledger_write::append_folder_move_once(&ledger,&mission.mission,&mission.run,&one.reviewed.id,&p.id,"Folder moved somewhere else.").unwrap();
        assert_eq!(apply(&f.store,f.reviewed(),Some(&p.id)).1,Err(NOT_SAVED.to_owned()));
        assert!(pending(&f.store).unwrap().is_some(),"the move still waits");
    }
}
