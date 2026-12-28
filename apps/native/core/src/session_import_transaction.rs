//! A killed initial import is either still wholly staged or has a durable
//! receipt naming every turn it must publish. Never recreate it from a changed
//! source transcript or replace a ledger that another operation wrote.
use super::*;
use sha2::{Digest, Sha256};

pub(super) const INDEX: &str = "terminal-imports.json";
const UNFINISHED: &str = "An earlier import was interrupted and its saved turns could not all be verified. Open the conversation already brought in; nothing was imported again.";

pub(super) struct StagedTurn {
    pub mission: String,
    pub digest: String,
}

pub(super) struct Pending {
    pub turns: Vec<StagedTurn>,
    pub through: String,
    pub title: String,
    pub skipped: usize,
    pub runtime: String,
}

impl Pending {
    fn from_value(value: &Value) -> Result<Self, String> {
        let words = |key: &str| value[key].as_str().map(str::to_owned).ok_or_else(|| UNFINISHED.to_owned());
        let turns = value["turns"].as_array().filter(|rows| !rows.is_empty() && rows.len() <= MAX_IMPORTED_EXCHANGES)
            .ok_or(UNFINISHED)?.iter().map(|row| {
                Ok(StagedTurn {
                    mission: row["mission"].as_str().ok_or(UNFINISHED)?.to_owned(),
                    digest: row["digest"].as_str().ok_or(UNFINISHED)?.to_owned(),
                })
            }).collect::<Result<Vec<_>, &str>>()?;
        Ok(Self { turns, through: words("through")?, title: words("title")?, runtime: words("runtime")?,
            skipped: usize::try_from(value["skipped"].as_u64().ok_or(UNFINISHED)?).map_err(|_| UNFINISHED)? })
    }

    fn to_value(&self) -> Value {
        json!({"turns": self.turns.iter().map(|turn| json!({"mission":turn.mission,"digest":turn.digest})).collect::<Vec<_>>(),
            "through":self.through,"title":self.title,"runtime":self.runtime,"skipped":self.skipped})
    }
}

pub(super) fn read_locked(store: &Store) -> Result<Value, String> {
    store.seeded_json_locked(INDEX, json!({})).ok().filter(Value::is_object)
        .ok_or_else(|| "Terminal import history could not be read. Nothing was imported.".into())
}

pub(super) fn staged_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!(".{id}.tmp"))
}

fn digest_reader(mut file:impl Read)->Result<String,String>{
    let mut digest=Sha256::new();
    let mut bytes=[0u8;8192];
    loop{
        let n=file.read(&mut bytes).map_err(|_|UNFINISHED)?;
        if n==0{break;}
        digest.update(&bytes[..n]);
    }
    Ok(format!("{:x}",digest.finalize()))
}

#[cfg(windows)]
fn checked_import_source(store:&Store,path:&Path,publish:bool)->Result<crate::store_windows::Held,String>{
    if store.check(path).map_err(|_|UNFINISHED)?!=path{return Err(UNFINISHED.into());}
    let dir=path.parent().ok_or(UNFINISHED)?;
    let name=path.file_name().and_then(|name|name.to_str()).ok_or(UNFINISHED)?;
    crate::store_windows::open_import_source(store,dir,name,publish).map_err(|_|UNFINISHED.into())
}

pub(super) fn digest_file(store: &Store, path: &Path) -> Result<String, String> {
    #[cfg(windows)]
    {
        let mut file=checked_import_source(store,path,false)?;
        return digest_reader(&mut *file);
    }
    #[cfg(not(windows))]
    {
        if store.check(path).map_err(|_| UNFINISHED)? != path
            || !fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
        {
            return Err(UNFINISHED.into());
        }
        let file = File::open(path).map_err(|_| UNFINISHED)?;
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        store.check_open_file(&file).map_err(|_| UNFINISHED)?;
        digest_reader(file)
    }
}

fn first_records(file:impl Read)->Result<(Value,Value),String>{
    let mut records=BufReader::new(file).lines();
    let mut next=||->Result<Value,String>{
        let line=records.next().ok_or(UNFINISHED)?.map_err(|_|UNFINISHED)?;
        serde_json::from_str(&line).map_err(|_|UNFINISHED.into())
    };
    Ok((next()?,next()?))
}

fn verify_turn_file(store:&Store,path:&Path,digest:&str)->Result<(Value,Value),String>{
    #[cfg(windows)]
    {
        use std::io::{Seek,SeekFrom};
        // Keep verification and the header inspection on one checked,
        // unshared-for-write source. A replaced file cannot qualify by
        // supplying a different header in a second path-based open.
        let mut file=checked_import_source(store,path,false)?;
        if digest_reader(&mut *file)?!=digest{return Err(UNFINISHED.into());}
        file.seek(SeekFrom::Start(0)).map_err(|_|UNFINISHED)?;
        return first_records(&mut *file);
    }
    #[cfg(not(windows))]
    {
        if digest_file(store,path)?!=digest{return Err(UNFINISHED.into());}
        first_records(File::open(path).map_err(|_|UNFINISHED)?)
    }
}

fn final_turn_path(store:&Store,dir:&Path,id:&str)->Result<PathBuf,String>{
    let path=store.write_path(id).map_err(|_|UNFINISHED)?;
    #[cfg(windows)]
    if path!=dir.join(format!("{id}.jsonl")){return Err(UNFINISHED.into());}
    #[cfg(not(windows))]
    let _=dir;
    Ok(path)
}

/// Presence is distinguished from an ordinary completed receipt. Invalid
/// pending data is a refusal, not permission to start another conversation.
pub(super) fn existing(store: &Store, imports: &mut Value, session: &str, runtime: ImportRuntime) -> Result<Option<ImportSuccess>, String> {
    if imports[session].get("pending").is_some() {
        if imports[session]["pending"]["runtime"].as_str() != Some(runtime.as_str()) {
            return Err(UNFINISHED.into());
        }
        return finish(store, imports, session).map(Some);
    }
    if imports.get(session).is_some_and(|v| !v.is_null()) {
        return Err("That conversation is already in Locust.".into());
    }
    Ok(None)
}

/// Held by the caller: the terminal-imports shared write gate. The journal
/// was published before any visible turn. Verify the entire set before
/// exposing a missing member, keep original IDs, and never replace a file.
fn finish(store: &Store, imports: &mut Value, session: &str) -> Result<ImportSuccess, String> {
    let pending = Pending::from_value(&imports[session]["pending"])?;
    if pending.turns.is_empty() || pending.turns.len() > MAX_IMPORTED_EXCHANGES || parse_iso_ms(&pending.through).is_none()
        || !["claude", "codex", "cursor", "opencode"].contains(&pending.runtime.as_str())
        || !runtime_terminal::is_resumable_session_id(session)
    {
        return Err(UNFINISHED.into());
    }
    let dir = store.ledger_dir().map_err(|_| UNFINISHED)?;
    let mut seen = HashSet::new();
    let mut previous: Option<&str> = None;
    for turn in &pending.turns {
        if !turn.mission.starts_with("mission_") || !seen.insert(&turn.mission)
            || turn.digest.len() != 64 || !turn.digest.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(UNFINISHED.into());
        }
        let final_path = final_turn_path(store,&dir,&turn.mission)?;
        let file = match fs::symlink_metadata(&final_path) {
            Ok(_) => final_path,
            Err(e) if e.kind() == io::ErrorKind::NotFound => staged_path(&dir, &turn.mission),
            Err(_) => return Err(UNFINISHED.into()),
        };
        // Even a syntactically valid receipt may not name an unrelated
        // mission, runtime or source. These are the first two records the
        // initial importer writes, never a running or hand-off mission.
        let (header,started)=verify_turn_file(store,&file,&turn.digest)?;
        if header["recordType"] != "mission.created" || header["metadata"]["startedBy"]["kind"] != "terminal"
            || header["metadata"]["missionId"] != turn.mission || header["metadata"]["runtime"] != pending.runtime
            || header["metadata"]["continuesFrom"]["missionId"].as_str() != previous
            || started["event"]["type"] != "run.started" || started["event"]["runtimeThreadId"] != session
            || started["event"]["payload"]["evidence"]["runtimeEventType"] != "import.transcript"
        {
            return Err(UNFINISHED.into());
        }
        previous = Some(&turn.mission);
    }
    for turn in &pending.turns {
        let final_path = final_turn_path(store,&dir,&turn.mission)?;
        let staged = staged_path(&dir, &turn.mission);
        match fs::symlink_metadata(&final_path) {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                #[cfg(windows)]
                {
                    // A restart cannot keep an old handle, so reopen the
                    // staged source and recheck its exact journal digest
                    // before moving that handle (never a pathname hard link).
                    let mut source=checked_import_source(store,&staged,true)?;
                    if digest_reader(&mut *source)?!=turn.digest{return Err(UNFINISHED.into());}
                    let name=final_path.file_name().ok_or(UNFINISHED)?;
                    crate::store_windows::publish(&source,name,false).map_err(|_|UNFINISHED)?;
                    // The journal remains pending on every failed/unknown
                    // result; an already moved exact final name settles on
                    // the next deliberate recovery without a new ID.
                }
                #[cfg(not(windows))]
                {
                    // A link is a no-replace publication on the same filesystem.
                    fs::hard_link(&staged, &final_path).map_err(|_| UNFINISHED)?;
                }
                #[cfg(test)]
                tell_import_published();
            }
            Err(_) => return Err(UNFINISHED.into()),
        }
        if digest_file(store, &final_path)? != turn.digest {
            return Err(UNFINISHED.into());
        }
        // A restart can have both names for a single complete ledger.
        #[cfg(windows)]
        if let Ok(mut source)=checked_import_source(store,&staged,true) {
            // The final exact file is already verified. Delete only the
            // exact now-redundant held staging object, never a changed path.
            if digest_reader(&mut *source).is_ok_and(|sha|sha==turn.digest){
                crate::store_windows::cleanup(&source);
            }
        }
        #[cfg(not(windows))]
        if digest_file(store, &staged).is_ok_and(|sha| sha == turn.digest) {
            let _ = fs::remove_file(staged);
        }
    }
    imports[session] = json!({"through":pending.through});
    store.save_json(INDEX, imports).map_err(|_| UNFINISHED)?;
    Ok(ImportSuccess {
        mission_id: pending.turns.last().unwrap().mission.clone(),
        first_mission_id: pending.turns.first().unwrap().mission.clone(),
        title: pending.title,
        turns: pending.turns.len(),
        skipped: pending.skipped,
    })
}

pub(super) fn publish(store: &Store, imports: &mut Value, session: &str, pending: Pending) -> Result<ImportSuccess, String> {
    imports[session] = json!({"through":pending.through,"pending":pending.to_value()});
    // This arrives before any conversation ledger becomes visible.
    store.save_json(INDEX, imports)?;
    finish(store, imports, session)
}

/// The import list is an existing worker-side entry. Do not wait behind a
/// running import or hide an interrupted copy: publish the rest of its staged
/// turns, or describe why it cannot safely be resumed.
pub(super) fn recover_interrupted_imports(store: &Store) -> Vec<String> {
    let snapshot = match store.seeded_json(INDEX, json!({})) {
        Ok(snapshot) if snapshot.is_object() => snapshot,
        _ => return vec!["Terminal import history could not be read. Nothing was imported.".into()],
    };
    if !snapshot.as_object().is_some_and(|obj| obj.values().any(|entry| entry.get("pending").is_some())) {
        return vec![];
    }
    let Ok(_guard) = crate::shared_write::try_lock(store, INDEX) else {
        return vec!["Another Locust window is bringing in a conversation. Open the list again when it finishes.".into()];
    };
    let Ok(mut imports) = read_locked(store) else { return vec![UNFINISHED.into()] };
    let pending: Vec<_> = imports.as_object().unwrap().iter().filter(|(_, entry)| entry.get("pending").is_some())
        .map(|(id, _)| id.clone()).collect();
    let mut warnings = Vec::new();
    for id in pending {
        let result = finish(store, &mut imports, &id);
        if let Ok(done) = &result {
            // The window names a conversation after a whole import; nobody else will name this one.
            let named = crate::conversation_names::Named { name: Some(done.title.clone()), tried: 1 };
            let _ = crate::conversation_names::keep(store, &done.first_mission_id, &named);
        }
        let words = if result.is_ok() {
            "An interrupted import was finished. Its conversation is already in Locust."
        } else {
            // Reload after a failure in case the in-memory value changed but
            // its final receipt did not get saved.
            if let Ok(disk) = read_locked(store) { imports = disk; }
            UNFINISHED
        };
        if !warnings.iter().any(|w| w == words) {
            warnings.push(words.to_owned());
        }
    }
    warnings
}
