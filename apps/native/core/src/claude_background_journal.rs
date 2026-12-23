//! A detached Claude launch can survive the process which asks for it.
//! The account-specific pending name is reserved before crossing the CLI
//! boundary. An exact provider receipt is journaled before writing the normal
//! list; an unclear launch is never correlated by prompt, time or another run.
use super::*;
use sha2::{Digest, Sha256};
use std::{fs::{File, OpenOptions}, io::{self, Write}};

pub(super) const UNCLEAR: &str = "Claude Code may still be running an earlier background send. Locust could not confirm its receipt. It will not send another on this account.";

fn root(file: &Path) -> PathBuf { file.with_extension("launches") }
fn account_dir(file: &Path, account: Option<&str>) -> PathBuf {
    root(file).join(format!("{:x}", Sha256::digest(account.unwrap_or("").as_bytes())))
}
fn directory(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists
            && fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) => Ok(()),
        Err(e) => Err(e),
    }
}
fn read_value(path: &Path) -> io::Result<Value> {
    if !fs::symlink_metadata(path)?.is_file() { return Err(io::Error::other("Invalid launch receipt")); }
    serde_json::from_slice(&fs::read(path)?).map_err(io::Error::other)
}
fn write_new(path: &Path, body: &Value) -> io::Result<()> {
    let mut flags = OpenOptions::new();
    flags.write(true).create_new(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        flags.mode(0o600);
    }
    let mut file = flags.open(path)?;
    file.write_all(body.to_string().as_bytes())?;
    file.sync_all()
}
fn entry(run: &BackgroundRun, known: bool) -> Value {
    json!({"run":run.to_json(),"idKnown":known})
}

fn lock_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let locked = options.open(path)?;
    if !locked.metadata()?.is_file() { return Err(io::Error::other("Invalid receipt lock")); }
    locked.try_lock().map_err(|e| io::Error::other(e.to_string()))?;
    Ok(locked)
}

#[cfg(test)]
thread_local! {
    static ON_LIST_CONTENTION: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
fn tell_list_contention() {
    if let Some(hook) = ON_LIST_CONTENTION.with(|h| h.borrow_mut().take()) { hook(); }
}

pub(super) fn list_lock(file: &Path) -> io::Result<File> {
    let parent = file.parent().ok_or_else(|| io::Error::other("No receipt folder"))?;
    fs::create_dir_all(parent)?;
    let result = lock_file(&file.with_extension("json.lock"));
    #[cfg(test)]
    if result.is_err() { tell_list_contention(); }
    result
}

pub(super) struct Admission { dir: PathBuf }
impl Admission {
    pub(super) fn begin(file: &Path, run: &BackgroundRun) -> Result<Self, String> {
        let refused = |_| UNCLEAR.to_owned();
        let parent = file.parent().ok_or(UNCLEAR)?;
        fs::create_dir_all(parent).map_err(refused)?;
        directory(&root(file)).map_err(refused)?;
        let dir = account_dir(file, run.account.as_deref());
        directory(&dir).map_err(refused)?;
        let _locked = lock_file(&dir.join("launch.lock")).map_err(refused)?;
        // create_new is the persistent admission guard, not a lock held
        // across the provider call. An empty/torn record is a refusal.
        write_new(&dir.join("pending.json"), &entry(run, false)).map_err(refused)?;
        Ok(Self { dir })
    }
    fn pending(&self) -> PathBuf { self.dir.join("pending.json") }
    /// A definite pre-launch trust refusal has no detached process.
    pub(super) fn definitely_refused(&self) {
        if let Ok(_locked) = lock_file(&self.dir.join("launch.lock")) {
            let _ = fs::remove_file(self.pending());
        }
    }
    pub(super) fn known(&self, run: &BackgroundRun) -> io::Result<()> {
        let _locked = lock_file(&self.dir.join("launch.lock"))?;
        // First durably replace the pending record with the known ID, before
        // creating another entry or exposing the normal receipt to callers.
        let tmp = self.dir.join(format!("known-{}.tmp", crate::invariants::unique_nanos()));
        write_new(&tmp, &entry(run, true))?;
        fs::rename(&tmp, self.pending())?;
        let active = self.dir.join(format!("run-{}.json", run.id));
        fs::hard_link(self.pending(), &active)?;
        fs::remove_file(self.pending())
    }
}

/// Known records can restore the ordinary list after a lost or failed save.
/// A pending record with no authoritative ID is never invented into a row.
pub(super) fn known_runs(file: &Path) -> (Vec<BackgroundRun>, bool) {
    let mut known = Vec::new();
    let mut unclear = false;
    match fs::symlink_metadata(root(file)) {
        Ok(m) if !m.is_dir() || m.file_type().is_symlink() => return (known, true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (known, false),
        Err(_) => return (known, true),
        _ => {}
    }
    let dirs = match fs::read_dir(root(file)) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (known, false),
        Err(_) => return (known, true),
    };
    for dir in dirs {
        let Ok(dir) = dir else { unclear = true; continue };
        if !dir.file_type().is_ok_and(|ty| ty.is_dir()) { unclear = true; continue; }
        let Ok(entries) = fs::read_dir(dir.path()) else { unclear = true; continue };
        for path in entries {
            let Ok(path) = path else { unclear = true; continue };
            if path.file_name() == "launch.lock" { continue; }
            let Ok(value) = read_value(&path.path()) else { unclear = true; continue; };
            let Some(run) = BackgroundRun::from_json(&value["run"]) else { unclear = true; continue; };
            if value["idKnown"] != true || account_dir(file, run.account.as_deref()) != dir.path() {
                unclear = true;
                continue;
            }
            let name = path.file_name();
            if name != "pending.json" && name != format!("run-{}.json", run.id).as_str() {
                unclear = true;
                continue;
            }
            if !known.iter().any(|old: &BackgroundRun| old.id == run.id && old.account == run.account) { known.push(run); }
        }
    }
    (known, unclear)
}

/// Only a valid provider listing of the same account can retire a known
/// receipt. Unknown-ID pending records cannot be resolved by guessing.
pub(super) fn retire(file: &Path, run: &BackgroundRun) {
    let dir = account_dir(file, run.account.as_deref());
    if !dir.is_dir() { return; }
    let Ok(_lock) = lock_file(&dir.join("launch.lock")) else { return };
    for path in [dir.join(format!("run-{}.json", run.id)), dir.join("pending.json")] {
        let Ok(value) = read_value(&path) else { continue };
        if value["idKnown"] == true && value["run"]["id"].as_str() == Some(&run.id)
            && value["run"]["account"].as_str() == run.account.as_deref()
            && value["run"]["startedAt"].as_str() == Some(run.started_at.as_str())
        {
            let _ = fs::remove_file(path);
        }
    }
}

/// The renderer can ignore a malformed row for display, but it is not a
/// complete provider listing capable of proving another run absent.
pub(super) fn complete_listing(text: &str) -> Option<Vec<BackgroundAgent>> {
    let value: Value = serde_json::from_str(text).ok()?;
    let mut ids = HashSet::new();
    for row in value.as_array()? {
        let kind = row["kind"].as_str()?;
        if kind == "background" {
            let id = row["id"].as_str().filter(|id| is_valid_session_id(id))?;
            if !ids.insert(id) { return None; }
        }
    }
    parse_background_agents(text)
}

/// A malformed ordinary list cannot be interpreted as no active run when a
/// credential is about to be removed. Missing is the only empty fallback.
pub(super) fn strict_list(file: &Path) -> io::Result<Vec<BackgroundRun>> {
    let data = match read_value(file) {
        Ok(value) => value,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let rows = data.as_array().ok_or_else(|| io::Error::other("Unreadable background list"))?;
    let mut seen = HashSet::new();
    rows.iter().map(|row| {
        if row.get("account").is_some_and(|a| !a.is_null() && a.as_str().is_none_or(str::is_empty)) {
            return Err(io::Error::other("Unreadable background account"));
        }
        let run = BackgroundRun::from_json(row).ok_or_else(|| io::Error::other("Unreadable background run"))?;
        if !seen.insert((run.id.clone(), run.account.clone())) {
            return Err(io::Error::other("Ambiguous background receipt"));
        }
        Ok(run)
    }).collect()
}

pub(super) fn account_protected(file: &Path, account: &str) -> bool {
    let dir = account_dir(file, Some(account));
    for ancestor in [root(file), dir.clone()] {
        match fs::symlink_metadata(ancestor) {
            Ok(m) if !m.is_dir() || m.file_type().is_symlink() => return true,
            Err(e) if e.kind() != io::ErrorKind::NotFound => return true,
            _ => {}
        }
    }
    match fs::read_dir(&dir) {
        Ok(entries) => {
            // Any unreadable or unfinished entry is conservative. Ignore only
            // the permanent lock name, not an unrecognised record.
            if entries.into_iter().any(|e| e.map_or(true, |e| e.file_name() != "launch.lock")) { return true; }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return true,
    }
    strict_list(file).map_or(true, |runs| runs.iter().any(|r| {
        r.account.as_deref() == Some(account)
            && (background_is_live(r.state) || r.not_brought_in.as_deref() == Some(FOLDER_GONE))
    }))
}

#[cfg(test)]
#[test]
fn a_briefly_held_list_gate_retries_the_receipt_write_without_a_second_launch() {
    use std::sync::mpsc;
    let dir = std::env::temp_dir().join(format!("locust-journal-lock-{}", crate::invariants::unique_nanos()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("claude-background.json");
    let gate = list_lock(&file).unwrap();
    let (attempted, reached) = mpsc::channel();
    let (release, continue_after) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        ON_LIST_CONTENTION.with(|hook| *hook.borrow_mut() = Some(Box::new(move || {
            attempted.send(()).unwrap();
            continue_after.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
        })));
        list_lock(&file)
    });
    reached.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
    drop(gate);
    release.send(()).unwrap();
    let result = worker.join().unwrap();
    assert!(result.is_ok(), "a transient OS lock should not lose the ordinary receipt");
    drop(result);
    fs::remove_dir_all(dir).unwrap();
}
