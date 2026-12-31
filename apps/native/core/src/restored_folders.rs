//! Folders restored from another computer's backup, found again on this one — port of `main/restored-folders.ts`.
//!
//! A backup made on Windows names `C:\work\demo`; on this Mac the same project is `~/work/demo`. The scan looks in the
//! places people keep projects, matches a missing folder by its git remote when one was saved and by its name when not,
//! and offers a candidate only when exactly one fits: ambiguity is left to the picker.

use crate::folders::{KnownFolder, folder_name};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoredFolderMatch {
    pub id: String,
    pub path: String,
    pub candidate: Option<String>,
}

/// Where the scan starts, under the person's home folder.
pub const SCAN_ROOTS: [&str; 6] = ["work", "Documents", "Projects", "code", "src", "Developer"];
/// How many folders one scan may look in.
const SCAN_LIMIT: usize = 2000;
/// How far below a start folder it goes.
const SCAN_DEPTH: usize = 3;
const SKIPPED: [&str; 3] = ["node_modules", "vendor", "Library"];

pub fn directory_exists(path: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_dir())
}

/// The origin remote, read from the configuration only: never run git or follow repository hooks during discovery.
pub fn folder_remote(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path.join(".git").join("config")).unwrap_or_default();
    let re = regex::Regex::new(r#"\[remote "origin"\][^\[]*?\burl\s*=\s*([^\r\n]+)"#).ok()?;
    Some(re.captures(&text)?.get(1)?.as_str().trim().to_owned())
}

/// One spelling for one repository: `git@host:team/x.git`, `ssh://git@host/team/x` and `https://host/team/x/` agree.
pub fn remote_key(remote: &str) -> String {
    let key = remote.trim();
    let key = regex::Regex::new(r"^git@([^:]+):").expect("scp remote").replace(key, "https://$1/");
    let key = key.strip_prefix("ssh://git@").map_or(key.to_string(), |rest| format!("https://{rest}"));
    let key = regex::Regex::new(r"\.git/?$").expect("git suffix").replace(&key, "").into_owned();
    key.strip_suffix('/').unwrap_or(&key).to_lowercase()
}

fn same_name(a: &str, b: &str) -> bool {
    folder_name(a).to_lowercase() == folder_name(b).to_lowercase()
}

struct Candidate {
    path: String,
    remote: Option<String>,
}

/// A small, bounded scan. Links and hidden directories are never traversed.
pub fn find_restored_folders(folders: &[KnownFolder], home: &Path) -> Vec<RestoredFolderMatch> {
    let missing: Vec<&KnownFolder> = folders.iter().filter(|f| !directory_exists(&f.path)).collect();
    if missing.is_empty() {
        return Vec::new();
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut queue: std::collections::VecDeque<(PathBuf, usize)> =
        SCAN_ROOTS.iter().map(|name| (home.join(name), 0)).collect();
    let mut visited = 0;
    while visited < SCAN_LIMIT {
        let Some((next, depth)) = queue.pop_front() else { break };
        visited += 1;
        let entries: Vec<std::fs::DirEntry> =
            std::fs::read_dir(&next).map(|read| read.filter_map(Result::ok).collect()).unwrap_or_default();
        let next_str = next.to_string_lossy().into_owned();
        if missing.iter().any(|f| same_name(&f.path, &next_str)) || entries.iter().any(|e| e.file_name() == ".git") {
            candidates.push(Candidate { remote: folder_remote(&next), path: next_str });
        }
        if depth >= SCAN_DEPTH {
            continue;
        }
        for entry in &entries {
            if queue.len() + visited >= SCAN_LIMIT {
                break;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            // The entry's own kind: a link to a folder is a link, and is not followed.
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            if is_dir && !name.starts_with('.') && !SKIPPED.contains(&name.as_str()) {
                queue.push_back((next.join(&name), depth + 1));
            }
        }
    }
    missing
        .into_iter()
        .map(|folder| {
            let matches: Vec<&Candidate> = match &folder.remote {
                Some(remote) => {
                    let key = remote_key(remote);
                    candidates.iter().filter(|c| c.remote.as_deref().is_some_and(|r| remote_key(r) == key)).collect()
                }
                None => candidates.iter().filter(|c| same_name(&c.path, &folder.path)).collect(),
            };
            RestoredFolderMatch {
                id: folder.id.clone(),
                path: folder.path.clone(),
                candidate: (matches.len() == 1).then(|| matches[0].path.clone()),
            }
        })
        .collect()
}

/// What the restore card says when its list no longer holds (index.ts `FOLDER_RESTORE_APPLY_CHANNEL`).
pub const FOLDERS_CHANGED: &str = "The folders changed. Open the folder list again.";
pub const WAIT_FOR_RUNS: &str = "Wait for the running conversations to finish, then apply these folders.";
pub const NOT_SAVED: &str = "Some folders could not be saved. Open the folder list to review what remains.";
/// The move is finished; only a conversation that has changed or cannot be read got no note of it.
pub const ONE_UNTOLD: &str = "The folders were moved. Some conversations had changed or could not be read, so they were left as they were.";

/// The scan the restore card is filled from (index.ts `FOLDER_RESTORE_LIST_CHANNEL`): teammates' own folders are
/// learned first, so a teammate set to work in a folder from the other computer is looked for too.
pub fn check(store: &crate::store::Store, home: &Path) -> Vec<RestoredFolderMatch> {
    let _ = learn_teammate_folders(store);
    crate::folders::list(store).map(|known| find_restored_folders(&known, home)).unwrap_or_default()
}

/// Presentation reads need a positive answer before replacing the last
/// shown list. An unreadable roster or folder index is not an empty list.
pub fn check_known(store: &crate::store::Store, home: &Path) -> Result<Vec<RestoredFolderMatch>, String> {
    learn_teammate_folders(store)?;
    crate::folders::list(store).map(|known| find_restored_folders(&known, home))
}

fn learn_teammate_folders(store: &crate::store::Store) -> Result<(), String> {
    let found: Vec<(String, String)> = crate::native::roster_in(store)?
        .into_iter()
        .filter_map(|t| t.folder)
        .map(|folder| (crate::people::workspace_id(Path::new(&folder)), folder))
        .collect();
    crate::folders::learn(store, &found)
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolderMove {
    pub id: String,
    pub path: String,
    pub old_path: String,
}

/// Every chosen folder checked before any is moved: each was offered for its row (found, or picked by the person),
/// the old one is still missing, the new one is there and is not a folder a teammate should work in.
pub fn moves_for(
    store: &crate::store::Store,
    chosen: &[(String, String)],
    offered: &std::collections::HashMap<String, std::collections::HashSet<String>>,
    home: Option<&str>,
) -> Result<Vec<FolderMove>, Option<&'static str>> {
    if chosen.len() > SCAN_LIMIT {
        return Err(None);
    }
    let known = crate::folders::load(store).map_err(|_| None)?;
    let mut moves = Vec::new();
    for (id, path) in chosen {
        if !offered.get(id).is_some_and(|paths| paths.contains(path)) {
            return Err(None);
        }
        let Some(old) = known.iter().find(|f| f.id == *id) else { return Err(Some(FOLDERS_CHANGED)) };
        if directory_exists(&old.path)
            || !directory_exists(path)
            || crate::thread_view::folder_caution(path, home, cfg!(windows), None).is_some()
        {
            return Err(Some(FOLDERS_CHANGED));
        }
        moves.push(FolderMove { id: id.clone(), path: path.clone(), old_path: old.path.clone() });
    }
    Ok(moves)
}

/// One move, everywhere the old folder was named: the registry (the conversations keep their id), the folder's check
/// command and fix count, the teammates set to work there, and each of the folder's conversations, which say so in
/// their own record so the next turn starts a fresh agent session rather than resuming one from the other computer.
#[cfg(test)]
fn apply_move(store: &crate::store::Store, ledgers: &[PathBuf], one: &FolderMove) -> Result<(), String> {
    // The existing direct core witness uses the same durable worker as the card.
    if ledgers != [store.ledger_dir().map_err(|_| NOT_SAVED)?] { return Err(NOT_SAVED.into()); }
    apply_plan(store, std::slice::from_ref(one), None).1
}

#[path = "restored_folder_plan.rs"]
mod plan;
pub use plan::{WAITING, UNREADABLE};
pub fn pending_plan(store: &crate::store::Store) -> Result<Option<(String, Vec<FolderMove>)>, String> {
    plan::pending(store)
}
/// Put a plan that cannot be read, or cannot be finished, out of the way (see [`plan`]): what it did stays done.
pub fn set_plan_aside(store: &crate::store::Store, shown: Option<&str>) -> Result<(), String> {
    plan::set_aside(store, shown)
}
pub(crate) fn target_matches(path: &Path, identity: &str) -> bool {
    plan::directory_identity(path).is_ok_and(|actual| actual == identity)
}
pub(crate) fn hold_run_folders(store: &crate::store::Store, folders: &[&Path]) -> Result<Vec<crate::shared_write::Locked>, String> {
    plan::run_lease(store, folders)
}
pub fn apply_plan(store: &crate::store::Store, reviewed: &[FolderMove], id: Option<&str>) -> (Vec<FolderMove>, Result<(), String>) {
    plan::apply(store, reviewed, id)
}

#[cfg(test)]
#[path = "restored_folders_tests.rs"]
mod restored_folders_tests;
