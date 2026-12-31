//! Remembered conversation folders — port of `main/folders.ts`.

use crate::people::workspace_id;
use crate::store::Store;
use serde_json::{Value, json};
use std::path::Path;

pub const FOLDERS_FILE: &str = "folders.json";
pub const UNKNOWN_FOLDER: &str = "Unknown folder";
pub const CHOOSE_EXISTING: &str = "Choose an existing folder";
pub const NO_FOLDER_CHOSEN: &str = "No folder chosen";
pub const CHOOSE_FOLDER: &str = "Choose folder";
pub const FOLDER_LEDE: &str =
    "Every teammate works inside one project folder. Pick it before the first conversation.";
pub const MADE_FOLDER: &str = "Locust made a folder to work in";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownFolder {
    pub id: String,
    pub path: String,
    pub name: String,
    pub previous_path: Option<String>,
    pub remote: Option<String>,
    pub last_used_at: Option<String>,
}

pub fn folder_name(path: &str) -> String {
    path.trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_owned()
}

/// `workspace.ts` `holdsNothingYet` (2026-10-30): whether a folder holds nothing yet, as far as the person is concerned --
/// nothing in it, or nothing but dot-files (the `.locust` folder the first turn makes, a `.DS_Store`). A teammate there
/// offers to make something rather than to read a project that is not there. The first real file ends it, and a folder
/// that cannot be read, or an entry that cannot be, is never called empty.
pub fn holds_nothing_yet(folder: &Path) -> bool {
    checked_holds_nothing_yet(folder).unwrap_or(false)
}

/// The window remembers its last answer on an unreadable folder. A failed
/// walk establishes neither an empty folder nor a nonempty one.
pub fn checked_holds_nothing_yet(folder: &Path) -> Option<bool> {
    only_dot_files(std::fs::read_dir(folder).ok()?.map(|entry| entry.map(|e| e.file_name())))
}

/// An entry that cannot be read may be the one real file, so the walk that met it says nothing.
fn only_dot_files(names: impl Iterator<Item = std::io::Result<std::ffi::OsString>>) -> Option<bool> {
    for name in names {
        if !name.ok()?.to_string_lossy().starts_with('.') {
            return Some(false);
        }
    }
    Some(true)
}

// Electron's path.resolve keeps a symlink's spelling; identity checks are separate.
fn absolute_path(path: &Path) -> Result<std::path::PathBuf, String> {
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(path)
    };
    let mut full = std::path::PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                full.pop();
            }
            std::path::Component::CurDir => {}
            other => full.push(other),
        }
    }
    Ok(full)
}

/// Recover a folder path from absolute paths in conversation text that hash to `id`.
pub fn recover_folder_path(id: &str, text: &str) -> Option<String> {
    let mut tried = std::collections::HashSet::new();
    let re = regex::Regex::new(
        r#"[A-Za-z]:(?:\\\\|\\|/)[^"\s<>|*?\r\n]+|/(?:Users|home|Volumes|mnt|opt|srv|tmp|var)/[^"\s<>|*?\r\n]+"#,
    )
    .ok()?;
    for found in re.find_iter(text) {
        let mut path = found.as_str().replace("\\\\", "\\");
        if path.chars().nth(1) == Some(':') {
            path = path.replace('/', "\\");
        }
        loop {
            if tried.insert(path.clone()) && workspace_id(Path::new(&path)) == id {
                return Some(path);
            }
            let parent = if path.chars().nth(1) == Some(':') {
                windows_parent(&path)
            } else {
                Path::new(&path)
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
            };
            match parent {
                Some(p) if p != path => path = p,
                _ => break,
            }
        }
    }
    None
}

fn windows_parent(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('\\');
    let cut = trimmed.rfind('\\')?;
    if cut <= 2 {
        return None;
    }
    Some(trimmed[..cut].to_owned())
}

fn identity_of(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_dir() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let ino = meta.ino();
        if ino == 0 {
            return None;
        }
        Some(format!("{}:{ino}", meta.dev()))
    }
    #[cfg(not(unix))]
    {
        Some(path.to_string_lossy().into_owned())
    }
}

/// `isAbsolute || win32.isAbsolute || posix.isAbsolute` (folders.ts): a folder restored from another computer's backup
/// is kept whichever computer named it -- `C:\\work\\demo` on this Mac, `/Users/old/work/demo` on Windows.
pub fn absolute_anywhere(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with(['/', '\\']) || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
}

pub(crate) fn parse_folders(value: &Value) -> Vec<KnownFolder> {
    value
        .get("folders")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = entry.get("id")?.as_str()?.to_owned();
            let path = entry.get("path")?.as_str()?.to_owned();
            if !absolute_anywhere(&path) {
                return None;
            }
            Some(KnownFolder {
                id,
                name: folder_name(&path),
                previous_path: entry
                    .get("previousPath")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                remote: entry
                    .get("remote")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                last_used_at: entry
                    .get("lastUsedAt")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                path,
            })
        })
        .collect()
}

fn to_json(folders: &[KnownFolder]) -> Value {
    json!({
        "schemaVersion": 1,
        "folders": folders.iter().map(|f| {
            let mut row = json!({
                "id": f.id,
                "path": f.path,
                "name": f.name,
            });
            if let Some(prev) = &f.previous_path {
                row["previousPath"] = json!(prev);
            }
            if let Some(remote) = &f.remote {
                row["remote"] = json!(remote);
            }
            if let Some(at) = &f.last_used_at {
                row["lastUsedAt"] = json!(at);
            }
            row
        }).collect::<Vec<_>>()
    })
}

pub fn load(store: &Store) -> Result<Vec<KnownFolder>, String> {
    let value = store.seeded_json(FOLDERS_FILE, json!({"schemaVersion": 1, "folders": []}))?;
    Ok(parse_folders(&value))
}

fn load_locked(store: &Store) -> Result<Vec<KnownFolder>, String> {
    let value = store.seeded_json_locked(FOLDERS_FILE, json!({"schemaVersion": 1, "folders": []}))?;
    Ok(parse_folders(&value))
}

pub fn save(store: &Store, folders: &[KnownFolder]) -> Result<(), String> {
    let _gate = crate::shared_write::lock(store, FOLDERS_FILE)?;
    save_locked(store, folders)
}

/// What a save says when the file holds folders this version cannot read. It is left as it is.
pub const FOLDERS_NOT_READ: &str = "The list of folders was saved by another version or is damaged, so it was left as it is.";
/// The fields a folder row is written with; any other a row holds is kept as it was.
const FOLDER_FIELDS: [&str; 6] = ["id", "path", "name", "previousPath", "remote", "lastUsedAt"];

fn save_locked(store: &Store, folders: &[KnownFolder]) -> Result<(), String> {
    // The file as it stands, under the same gate: what this version does not read is kept, never written over.
    let before = store.seeded_json_locked(FOLDERS_FILE, json!({"schemaVersion": 1, "folders": []}))?;
    let rows = match (before.as_object(), before.get("folders")) {
        (Some(_), None) => Vec::new(),
        (Some(_), Some(Value::Array(rows))) => rows.clone(),
        _ => return Err(FOLDERS_NOT_READ.into()),
    };
    if before.get("schemaVersion").is_some_and(|v| v.as_u64() != Some(1)) {
        return Err(FOLDERS_NOT_READ.into());
    }
    let mut file = to_json(folders);
    let readable = parse_folders(&json!({"folders": rows}));
    let written = |id: &str| folders.iter().any(|f| f.id == id);
    let out = file["folders"].as_array_mut().expect("to_json writes an array");
    for row in out.iter_mut() {
        let id = row["id"].as_str().unwrap_or_default().to_owned();
        if let Some(old) = rows.iter().find(|r| r.get("id").and_then(Value::as_str) == Some(id.as_str())) {
            for (key, value) in old.as_object().into_iter().flatten() {
                if !FOLDER_FIELDS.contains(&key.as_str()) {
                    row[key] = value.clone();
                }
            }
        }
    }
    // A row this version could not read is kept, unless the folder it names was written again.
    for row in &rows {
        let id = row.get("id").and_then(Value::as_str);
        if !readable.iter().any(|f| Some(f.id.as_str()) == id) && !id.is_some_and(written) {
            out.push(row.clone());
        }
    }
    for (key, value) in before.as_object().into_iter().flatten() {
        if file.get(key).is_none() {
            file[key] = value.clone();
        }
    }
    store.save_json(FOLDERS_FILE, &file)
}

pub fn list(store: &Store) -> Result<Vec<KnownFolder>, String> {
    let mut folders = load(store)?;
    folders.sort_by(|a, b| {
        b.last_used_at
            .as_deref()
            .unwrap_or("")
            .cmp(a.last_used_at.as_deref().unwrap_or(""))
    });
    Ok(folders)
}

pub fn path_of(store: &Store, id: &str) -> Result<Option<String>, String> {
    Ok(load(store)?
        .into_iter()
        .find(|f| f.id == id)
        .map(|f| f.path))
}

/// Worker road (folders.ts:178–182): use the folder, then read its origin
/// from local configuration. A missing/unreadable config cannot undo use.
pub fn use_folder(store: &Store, path: &Path, now: &str) -> Result<KnownFolder, String> {
    let entry = use_folder_without_probe(store, path, now)?;
    Ok(learn_remote(store, &entry).ok().flatten().unwrap_or(entry))
}

/// The immediate window path records the folder without reading its git
/// configuration. Its own background receipt can fill the origin later.
pub fn use_folder_without_probe(store: &Store, path: &Path, now: &str) -> Result<KnownFolder, String> {
    let _gate = crate::shared_write::lock(store, FOLDERS_FILE)?;
    let folders = load_locked(store)?;
    use_folder_locked(store, path, now, folders)
}

/// An origin read is not a second folder-choice writer. Keep only a new
/// origin for the exact observed folder/visit, under the registry gate;
/// a moved or more recently saved row wins. No git command or network.
pub fn learn_remote(store: &Store, chosen: &KnownFolder) -> Result<Option<KnownFolder>, String> {
    if chosen.remote.is_some() { return Ok(None); }
    let path = Path::new(&chosen.path);
    let Some(identity) = identity_of(path) else { return Ok(None); };
    let Some(remote) = crate::restored_folders::folder_remote(path) else { return Ok(None); };
    let _gate = crate::shared_write::lock(store, FOLDERS_FILE)?;
    if identity_of(path).as_deref() != Some(identity.as_str()) { return Ok(None); }
    let mut folders = load_locked(store)?;
    let Some(row) = folders.iter_mut().find(|row| row.id == chosen.id && row.path == chosen.path) else { return Ok(None); };
    if row.remote.is_some() { return Ok(Some(row.clone())); }
    if row.last_used_at != chosen.last_used_at || row.previous_path != chosen.previous_path { return Ok(None); }
    row.remote = Some(remote);
    let learned = row.clone();
    save_locked(store, &folders)?;
    Ok(Some(learned))
}

/// Caller already holds the remembered workspace choice; the window cannot
/// wait for another registry writer. Resolve the spelling from the same
/// registry we'll update, after acquiring its immediate gate.
pub(crate) fn try_use_known_folder(store: &Store, path: &Path, now: &str) -> Result<KnownFolder, String> {
    let _gate = crate::shared_write::try_lock(store, FOLDERS_FILE)?;
    let folders = load_locked(store)?;
    let known = same_as_in(&folders, path).ok();
    let path = known.as_deref().map(Path::new).unwrap_or(path);
    use_folder_locked(store, path, now, folders)
}

fn use_folder_locked(store: &Store, path: &Path, now: &str, mut folders: Vec<KnownFolder>) -> Result<KnownFolder, String> {
    let full = absolute_path(path)?.to_string_lossy().into_owned();
    let mut entry = KnownFolder {
        id: workspace_id(Path::new(&full)),
        path: full.clone(),
        name: folder_name(&full),
        previous_path: None,
        remote: None,
        last_used_at: Some(now.to_owned()),
    };
    // No new origin has been read; keep the one already known for this exact folder.
    entry.remote = folders.iter().find(|f| f.id == entry.id && f.path == entry.path).and_then(|f| f.remote.clone());
    folders.retain(|f| f.id != entry.id);
    folders.push(entry.clone());
    save_locked(store, &folders)?;
    Ok(entry)
}

pub fn learn(store: &Store, found: &[(String, String)]) -> Result<(), String> {
    let _gate = crate::shared_write::lock(store, FOLDERS_FILE)?;
    let mut folders = load_locked(store)?;
    let before = folders.len();
    for (id, path) in found {
        if folders.iter().any(|f| f.id == *id) {
            continue;
        }
        folders.push(KnownFolder {
            id: id.clone(),
            path: path.clone(),
            name: folder_name(path),
            previous_path: None,
            remote: None,
            last_used_at: None,
        });
    }
    if folders.len() == before { return Ok(()); }
    save_locked(store, &folders)
}

pub fn move_folder(store: &Store, id: &str, path: &Path) -> Result<(), String> {
    let full = absolute_path(path)?.to_string_lossy().into_owned();
    if identity_of(Path::new(&full)).is_none() {
        return Err(CHOOSE_EXISTING.into());
    }
    let _gate = crate::shared_write::lock(store, FOLDERS_FILE)?;
    let mut folders = load_locked(store)?;
    let Some(old) = folders.iter().find(|f| f.id == id).cloned() else {
        return Err(UNKNOWN_FOLDER.into());
    };
    for entry in &mut folders {
        if entry.id == id {
            entry.previous_path = Some(old.previous_path.clone().unwrap_or(old.path.clone()));
            entry.path = full.clone();
            entry.name = folder_name(&full);
        }
    }
    save_locked(store, &folders)
}

/// A restored-folder plan can repeat its exact result after a lost receipt.
/// It must not move a newer registry row that merely has the same ID.
pub(crate) fn move_folder_reviewed(store: &Store, id: &str, old: &str, new: &str,
    previous: Option<&str>, completed: bool, identity: &str) -> Result<(), String> {
    let _gate = crate::shared_write::lock(store, FOLDERS_FILE)?;
    let mut rows = load_locked(store)?;
    let mut matching = rows.iter_mut().filter(|row| row.id == id);
    let row = matching.next().ok_or(UNKNOWN_FOLDER)?;
    if matching.next().is_some() { return Err(UNKNOWN_FOLDER.into()); }
    if !crate::restored_folders::target_matches(Path::new(new), identity) {
        return Err(crate::restored_folders::FOLDERS_CHANGED.into());
    }
    let after_previous = previous.unwrap_or(old);
    if row.path == new && row.previous_path.as_deref() == Some(after_previous) {
        return Ok(());
    }
    if completed || row.path != old || row.previous_path.as_deref() != previous
        || crate::restored_folders::directory_exists(old) {
        return Err(crate::restored_folders::FOLDERS_CHANGED.into());
    }
    row.path = new.to_owned();
    row.name = folder_name(new);
    row.previous_path = Some(after_previous.to_owned());
    save_locked(store, &rows)
}

/// Same folder however spelled: inode identity, or previousPath match.
pub fn same_as(store: &Store, path: &Path) -> Result<String, String> {
    let folders = load(store)?;
    same_as_in(&folders, path)
}

fn same_as_in(folders: &[KnownFolder], path: &Path) -> Result<String, String> {
    let path_str = path.to_string_lossy();
    if let Some(moved) = folders
        .iter()
        .find(|f| f.previous_path.as_deref() == Some(path_str.as_ref()))
    {
        return Ok(moved.path.clone());
    }
    let full = absolute_path(path)?.to_string_lossy().into_owned();
    if folders.iter().any(|f| f.path == full) {
        return Ok(full);
    }
    let Some(identity) = identity_of(Path::new(&full)) else {
        return Ok(full);
    };
    Ok(folders
        .iter()
        .find(|f| identity_of(Path::new(&f.path)).as_deref() == Some(identity.as_str()))
        .map(|f| f.path.clone())
        .unwrap_or(full))
}

pub fn same_folder_at_start(file: &Path, path: &Path) -> String {
    let full = absolute_path(path)
        .unwrap_or_else(|_| path.to_owned())
        .to_string_lossy()
        .into_owned();
    let Ok(text) = std::fs::read_to_string(file) else {
        return full;
    };
    let Ok(body) = serde_json::from_str::<Value>(&text) else {
        return full;
    };
    let known: Vec<String> = parse_folders(&body).into_iter().map(|f| f.path).collect();
    if known.iter().any(|p| p == &full) {
        return full;
    }
    let Some(identity) = identity_of(Path::new(&full)) else {
        return full;
    };
    known
        .into_iter()
        .find(|entry| identity_of(Path::new(entry)).as_deref() == Some(identity.as_str()))
        .unwrap_or(full)
}

pub fn made_folder_note(path: &str) -> String {
    format!(
        "Teammates will work in {path} — it is new and empty. Point them at your own project instead."
    )
}

/// One conversation row input for `folder_sections_of` (shared/folder-sections.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderRow {
    pub mission_id: String,
    pub folder_id: Option<String>,
    pub last_at: String,
}

/// One sidebar project section returned by `folder_sections_of`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderSection {
    pub id: String,
    pub missions: Vec<FolderRow>,
}

/// Port of `shared/folder-sections.ts::folderSectionsOf`:
/// the window's folder first, then each other folder by its newest conversation.
/// A row with no folder counts as the window's; the window's folder is kept even when empty.
pub fn folder_sections_of(conversations: &[FolderRow], current_folder_id: Option<&str>) -> Vec<FolderSection> {
    let mut order: Vec<String> = Vec::new();
    let mut by_folder: std::collections::HashMap<String, Vec<FolderRow>> = std::collections::HashMap::new();
    let current = current_folder_id.unwrap_or("");
    if let Some(cur) = current_folder_id {
        order.push(cur.to_owned());
        by_folder.insert(cur.to_owned(), Vec::new());
    }
    for row in conversations {
        let id = row.folder_id.as_deref().unwrap_or(current).to_owned();
        if !by_folder.contains_key(&id) {
            order.push(id.clone());
        }
        by_folder.entry(id).or_default().push(row.clone());
    }
    let newest = |list: &[FolderRow]| -> String {
        list.iter()
            .map(|r| r.last_at.as_str())
            .max()
            .unwrap_or("")
            .to_owned()
    };
    let mut sections: Vec<FolderSection> = order
        .into_iter()
        .filter_map(|id| {
            let missions = by_folder.remove(&id)?;
            (id == current || !missions.is_empty()).then_some(FolderSection { id, missions })
        })
        .collect();
    sections.sort_by(|a, b| {
        if a.id == current && b.id != current {
            std::cmp::Ordering::Less
        } else if b.id == current && a.id != current {
            std::cmp::Ordering::Greater
        } else {
            newest(&b.missions).cmp(&newest(&a.missions))
        }
    });
    sections
}

/// Port of `shared/folder-sections.ts::folderLabels`:
/// what each folder is called on screen — its own name, and where two share one (case-insensitively),
/// the folder above it too: `Locust (Documents)`. A path that says nothing more keeps the bare name.
pub fn folder_labels(folders: &[KnownFolder]) -> Vec<KnownFolder> {
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for folder in folders {
        *counts.entry(folder.name.to_lowercase()).or_insert(0) += 1;
    }
    folders
        .iter()
        .map(|folder| {
            if counts.get(&folder.name.to_lowercase()).copied().unwrap_or(0) < 2 {
                return folder.clone();
            }
            let parts: Vec<&str> = folder
                .path
                .split(['\\', '/'])
                .filter(|p| !p.is_empty())
                .collect();
            let above = (parts.len() >= 2).then(|| parts[parts.len() - 2]);
            match above {
                Some(parent) => {
                    let mut out = folder.clone();
                    out.name = format!("{} ({parent})", folder.name);
                    out
                }
                None => folder.clone(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_pair() -> (PathBuf, Store) {
        let root = std::env::temp_dir().join(format!(
            "locust-folders-{}",
            crate::invariants::unique_nanos()
        ));
        let electron = root.join("electron");
        let native = root.join("native");
        std::fs::create_dir_all(&electron).expect("e");
        std::fs::create_dir_all(&native).expect("n");
        let store = Store::new(native, electron).expect("store");
        (root, store)
    }

    #[test]
    fn folder_name_and_words() {
        assert_eq!(folder_name("/Users/colin/work/locust"), "locust");
        assert_eq!(UNKNOWN_FOLDER, "Unknown folder");
        assert_eq!(CHOOSE_EXISTING, "Choose an existing folder");
        assert_eq!(NO_FOLDER_CHOSEN, "No folder chosen");
        assert_eq!(CHOOSE_FOLDER, "Choose folder");
        assert_eq!(MADE_FOLDER, "Locust made a folder to work in");
        assert!(made_folder_note("/tmp/x").contains("/tmp/x"));
    }

    #[test]
    fn recover_finds_path_that_hashes_to_id() {
        let path = "/Users/colin/work/demo-project";
        let id = workspace_id(Path::new(path));
        let text = format!("opened {path}/src/main.rs and also /tmp/other");
        assert_eq!(recover_folder_path(&id, &text).as_deref(), Some(path));
        assert!(recover_folder_path("ws_nope", &text).is_none());
    }

    #[test]
    fn use_list_and_same_as_round_trip() {
        let (root, store) = temp_pair();
        let project = root.join("project");
        std::fs::create_dir_all(&project).expect("project");
        let entry = use_folder(&store, &project, "2026-10-04T01:00:00.000Z").expect("use");
        assert_eq!(entry.name, "project");
        let listed = list(&store).expect("list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, entry.id);
        assert_eq!(
            path_of(&store, &entry.id).expect("path").as_deref(),
            Some(entry.path.as_str())
        );
        assert_eq!(same_as(&store, &project).expect("same"), entry.path);
        assert_eq!(
            move_folder(&store, "missing", &project).unwrap_err(),
            UNKNOWN_FOLDER
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn each_folder_mutation_waits_for_the_latest_registry() {
        use std::sync::mpsc;
        use std::time::Duration;
        for kind in ["use", "learn", "move"] {
            let (root, store) = temp_pair();
            let old = root.join("old");
            let new = root.join("new");
            std::fs::create_dir_all(&old).unwrap();
            std::fs::create_dir_all(&new).unwrap();
            let entry = use_folder(&store, &old, "first").unwrap();
            let gate = crate::shared_write::lock(&store, FOLDERS_FILE).unwrap();
            let mut first = load(&store).unwrap();
            first.push(KnownFolder {
                id: "ws_concurrent".into(), path: root.join("concurrent").display().to_string(),
                name: "concurrent".into(), previous_path: None, remote: None, last_used_at: None,
            });
            let (sent, seen) = mpsc::channel();
            let other = store.clone();
            let moved = entry.id.clone();
            let target = new.clone();
            let worker = std::thread::spawn(move || {
                let waiting = sent.clone();
                crate::shared_write::on_contention_for_test(move || waiting.send("waiting").unwrap());
                let result = match kind {
                    "use" => use_folder(&other, &target, "later").map(|_| ()),
                    "learn" => learn(&other, &[("ws_new".into(), target.display().to_string())]),
                    _ => move_folder(&other, &moved, &target),
                };
                sent.send("finished").unwrap();
                result
            });
            let first_event = seen.recv_timeout(Duration::from_secs(30)).unwrap();
            // Complete the writer whose gate was already held, before admitting the second.
            store.save_json(FOLDERS_FILE, &to_json(&first)).unwrap();
            drop(gate);
            worker.join().unwrap().unwrap();
            let rows = list(&store).unwrap();
            assert_eq!(first_event, "waiting", "{kind} bypassed the registry writer");
            assert!(rows.iter().any(|r| r.id == "ws_concurrent"), "{kind} lost the other entry");
            assert!(rows.iter().any(|r| r.path == new.to_string_lossy()), "{kind} lost its own entry");
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn the_local_switch_never_waits_for_either_held_save_gate() {
        use crate::{native, shared_write};
        for name in [FOLDERS_FILE, "workspace.json"] {
            let (root, store) = temp_pair();
            let old = root.join("old");
            let new = root.join("new");
            std::fs::create_dir_all(&old).unwrap();
            std::fs::create_dir_all(&new).unwrap();
            use_folder(&store, &old, "first").unwrap();
            native::set_open_folder(&store, &old).unwrap();
            let registry = std::fs::read(store.root().join(FOLDERS_FILE)).unwrap();
            let workspace = std::fs::read(store.root().join("workspace.json")).unwrap();
            let receipt = native::open_folder_receipt(&store).unwrap();

            let gate = shared_write::lock(&store, name).unwrap();
            shared_write::on_contention_for_test(move || panic!("the local chooser waited for {name}"));
            let result = native::try_switch_open_folder(&store, &new, "second");
            // The hook is one-shot on wait, and remains armed when refusal
            // correctly does not wait. Disarm it before testing the retry.
            shared_write::on_contention_for_test(|| {});
            assert_eq!(result.unwrap_err(),
                "Another Locust is saving this data. Nothing was changed; please try again.");
            drop(gate);

            assert_eq!(std::fs::read(store.root().join(FOLDERS_FILE)).unwrap(), registry);
            assert_eq!(std::fs::read(store.root().join("workspace.json")).unwrap(), workspace);
            assert!(native::open_folder_receipt(&store).unwrap() == receipt);
            let chosen = native::try_switch_open_folder(&store, &new, "second").unwrap();
            assert_eq!(chosen.path, new.to_string_lossy());
            assert!(native::open_folder_receipt(&store).unwrap() != receipt);
            assert!(list(&store).unwrap().iter().any(|row| row.path == chosen.path));
            assert!(list(&store).unwrap().iter().any(|row| row.path == old.to_string_lossy()));
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn learning_known_folders_leaves_the_saved_bytes_alone() {
        let (root, store) = temp_pair();
        let path = root.join("project").display().to_string();
        learn(&store, &[("ws_known".into(), path.clone())]).unwrap();
        let value = store.seeded_json(FOLDERS_FILE, json!({})).unwrap();
        let compact = serde_json::to_vec_pretty(&value).unwrap();
        let file = store.root().join(FOLDERS_FILE);
        std::fs::write(&file, &compact).unwrap();
        learn(&store, &[("ws_known".into(), path)]).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), compact);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn readers_do_not_reseed_an_empty_registry_under_a_writer() {
        let (root, store) = temp_pair();
        let file = store.root().join(FOLDERS_FILE);
        std::fs::write(&file, []).unwrap();
        let gate = crate::shared_write::lock(&store, FOLDERS_FILE).unwrap();
        assert!(list(&store).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"");
        drop(gate);
        use_folder(&store, &root, "now").unwrap();
        assert_eq!(list(&store).unwrap().len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reusing_a_known_folder_keeps_its_saved_remote_for_a_later_restore() {
        let (root, store) = temp_pair();
        let project = root.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let remote = "https://example.invalid/team/project.git";
        let mut known = use_folder(&store, &project, "2026-10-04T01:00:00.000Z").unwrap();
        known.remote = Some(remote.into());
        save(&store, &[known.clone()]).unwrap();

        let used = use_folder(&store, &project, "2026-10-05T01:00:00.000Z").unwrap();
        assert_eq!(used.id, known.id);
        assert_eq!(used.remote.as_deref(), Some(remote));
        let home = root.join("other-computer");
        let replacement = home.join("work").join("renamed-project");
        std::fs::create_dir_all(replacement.join(".git")).unwrap();
        std::fs::write(replacement.join(".git/config"), format!("[remote \"origin\"]\nurl = {remote}\n")).unwrap();
        std::fs::remove_dir_all(project).unwrap();
        let matches = crate::restored_folders::find_restored_folders(&list(&store).unwrap(), &home);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].candidate.as_deref(), replacement.to_str());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn job256_f1708_worker_learns_new_remote_and_preserves_the_saved_origin() {
        let (root, store) = temp_pair();
        let project = root.join("project");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        let remote = "https://example.invalid/team/sample.git";
        std::fs::write(project.join(".git/config"), format!("[remote \"origin\"]\nurl = {remote}\n")).unwrap();
        let chosen = try_use_known_folder(&store, &project, "first").unwrap();
        assert!(chosen.remote.is_none(), "the fast chooser does not read config");
        let learned = use_folder(&store, &project, "second").unwrap();
        assert_eq!(learned.remote.as_deref(), Some(remote));
        assert_eq!(list(&store).unwrap().remove(0), learned);
        std::fs::write(project.join(".git/config"), "[remote \"origin\"]\nurl = https://example.invalid/team/changed.git\n").unwrap();
        let reused = use_folder(&store, &project, "third").unwrap();
        assert_eq!(reused.remote.as_deref(), Some(remote), "a saved origin is never replaced");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn job256_f1708_stale_folder_lookup_does_not_replace_a_new_visit_or_moved_row() {
        let (root, store) = temp_pair();
        let project = root.join("project");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        std::fs::write(project.join(".git/config"), "[remote \"origin\"]\nurl = https://example.invalid/team/sample.git\n").unwrap();
        let old = try_use_known_folder(&store, &project, "old").unwrap();
        let newer = try_use_known_folder(&store, &project, "newer").unwrap();
        assert_eq!(learn_remote(&store, &old).unwrap(), None);
        assert_eq!(list(&store).unwrap().remove(0), newer);
        let moved = root.join("moved");
        std::fs::create_dir(&moved).unwrap();
        move_folder(&store, &old.id, &moved).unwrap();
        assert_eq!(learn_remote(&store, &newer).unwrap(), None);
        let row = list(&store).unwrap().remove(0);
        assert_eq!(row.path, moved.to_string_lossy());
        assert!(row.remote.is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn same_folder_at_start_reads_file() {
        let (root, store) = temp_pair();
        let project = root.join("alpha");
        std::fs::create_dir_all(&project).expect("p");
        let entry = use_folder(&store, &project, "2026-10-04T01:00:00.000Z").expect("use");
        let file = store.root().join(FOLDERS_FILE);
        assert_eq!(same_folder_at_start(&file, &project), entry.path);
        learn(
            &store,
            &[("ws_extra".into(), root.join("beta").display().to_string())],
        )
        .expect("learn");
        assert!(list(&store).expect("list").len() >= 2);
        let _ = std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;

    #[test]
    fn registry_operations_leave_electron_bytes_unchanged_and_keep_link_spelling() {
        let root = { static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0); let root = std::env::temp_dir().join(format!("home-registry-review-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))); let _ = std::fs::remove_dir_all(&root); root };
        let electron = root.join("electron");
        std::fs::create_dir_all(&electron).unwrap();
        let seed = br#"{"schemaVersion":1,"folders":[]}"#;
        std::fs::write(electron.join(FOLDERS_FILE), seed).unwrap();
        let store = Store::new(root.join("native"), electron.clone()).unwrap();
        let project = root.join("project");
        std::fs::create_dir_all(&project).unwrap();
        #[cfg(unix)]
        let project = {
            let link = root.join("linked");
            std::os::unix::fs::symlink(&project, &link).unwrap();
            link
        };
        let used = use_folder(&store, &project, "2026-11-10T12:00:00Z").unwrap();
        assert_eq!(used.path, project.to_string_lossy());
        let moved = root.join("moved");
        std::fs::create_dir_all(&moved).unwrap();
        move_folder(&store, &used.id, &moved).unwrap();
        assert_eq!(same_as(&store, &project).unwrap(), moved.to_string_lossy());
        learn(
            &store,
            &[("ws_learned".into(), project.to_string_lossy().into_owned())],
        )
        .unwrap();
        assert_eq!(list(&store).unwrap().len(), 2);
        assert_eq!(std::fs::read(electron.join(FOLDERS_FILE)).unwrap(), seed);
        assert_eq!(std::fs::read_dir(&electron).unwrap().count(), 1);
        assert_eq!(folder_name(r"C:\work\demo"), "demo");
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
#[path = "folders_nothing_yet_tests.rs"]
mod folders_nothing_yet_tests;

// Same-folder fixture creates a directory symlink, which requires elevation on Windows.
#[cfg(all(test, unix))]
#[path = "folders_same_folder_tests.rs"]
mod same_folder_tests;

#[cfg(test)]
#[path = "folders_kept_by_path_tests.rs"]
mod kept_by_path_tests;
