//! A detached Claude launch can survive the process which asks for it.
//! The account-specific pending name is reserved before crossing the CLI
//! boundary. An exact provider receipt is journaled before writing the normal
//! list; an unclear launch is never correlated by prompt, time or another run.
use super::*;
use crate::shared_write::Locked;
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

fn open_lock(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let locked = options.open(path)?;
    if !locked.metadata()?.is_file() { return Err(io::Error::other("Invalid receipt lock")); }
    Ok(locked)
}

fn lock_file(path: &Path) -> io::Result<Locked> {
    let locked = open_lock(path)?;
    locked.try_lock().map_err(|e| io::Error::other(e.to_string()))?;
    Ok(Locked::new(locked))
}

#[cfg(test)]
thread_local! {
    static ON_LIST_CONTENTION: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
fn tell_list_contention() {
    if let Some(hook) = ON_LIST_CONTENTION.with(|h| h.borrow_mut().take()) { hook(); }
}

pub(super) fn list_lock(file: &Path) -> io::Result<Locked> {
    let parent = file.parent().ok_or_else(|| io::Error::other("No receipt folder"))?;
    fs::create_dir_all(parent)?;
    bounded_lock(&file.with_extension("json.lock"), true)
}

fn bounded_lock(path: &Path, list: bool) -> io::Result<Locked> {
    let locked = open_lock(path)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
    loop {
        match locked.try_lock() {
            Ok(()) => return Ok(Locked::new(locked)),
            Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                #[cfg(test)]
                if list { tell_list_contention(); }
                #[cfg(not(test))]
                let _ = list;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => return Err(io::Error::other(e.to_string())),
        }
    }
}

pub(super) struct Admission {
    dir: PathBuf,
    // Unlike the short journal write lock, this descriptor says the
    // launch/reconciliation is still being attempted in this process.
    // A second window must not ask about absence while that call is running.
    _in_flight: Locked,
}
impl Admission {
    pub(super) fn begin(file: &Path, run: &BackgroundRun, reconcile: impl FnOnce(&BackgroundRun) -> bool) -> Result<Self, String> {
        let refused = |_| UNCLEAR.to_owned();
        let parent = file.parent().ok_or(UNCLEAR)?;
        fs::create_dir_all(parent).map_err(refused)?;
        directory(&root(file)).map_err(refused)?;
        let dir = account_dir(file, run.account.as_deref());
        directory(&dir).map_err(refused)?;
        let in_flight = lock_file(&dir.join("admission.lock")).map_err(refused)?;
        let pending_path = dir.join("pending.json");
        let mut locked = lock_file(&dir.join("launch.lock")).map_err(refused)?;
        match read_value(&pending_path) {
            Ok(earlier) => {
                let wanted = BackgroundRun::from_json(&earlier["run"]).filter(|old| {
                    earlier["idKnown"] == false && old.id == "000000"
                        && old.account == run.account && Path::new(&old.folder).is_absolute()
                        && DateTime::parse_from_rfc3339(&old.started_at).is_ok()
                }).ok_or(UNCLEAR)?;
                // Do not hold the journal mutation lock during Claude's list.
                // The admission descriptor excludes a new launch on this account.
                drop(locked);
                if !reconcile(&wanted) { return Err(UNCLEAR.into()); }
                locked = lock_file(&dir.join("launch.lock")).map_err(refused)?;
                // Do not remove a changed or damaged receipt.
                if read_value(&pending_path).map_err(refused)? != earlier { return Err(UNCLEAR.into()); }
                fs::remove_file(&pending_path).map_err(refused)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(UNCLEAR.into()),
        }
        // A replacement reservation is durable before the next detached send.
        write_new(&pending_path, &entry(run, false)).map_err(refused)?;
        drop(locked);
        Ok(Self { dir, _in_flight: in_flight })
    }
    fn pending(&self) -> PathBuf { self.dir.join("pending.json") }
    /// A definite pre-launch trust refusal has no detached process.
    pub(super) fn definitely_refused(&self) -> io::Result<()> {
        let _locked = bounded_lock(&self.dir.join("launch.lock"), false)?;
        match fs::remove_file(self.pending()) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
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
            if path.file_name() == "launch.lock" || path.file_name() == "admission.lock" { continue; }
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

/// A valid provider listing of the same account or deliberate dismissal of
/// a missing default-account folder can retire its exact known receipt.
/// Unknown-ID pending records cannot be resolved by guessing.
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
        match kind {
            "background" => {
                let id = row["id"].as_str().filter(|id| is_valid_session_id(id))?;
                if !ids.insert(id) { return None; }
            }
            // The measured interactive record has a PID/sessionId, not a
            // background ID (claude-background-is-watched-not-run.test.ts:22).
            "interactive" => {}
            _ => return None,
        }
    }
    parse_background_agents(text)
}

/// How long after a launch was asked for Claude's list may still not hold it.
const LISTED_BY: chrono::Duration = chrono::Duration::seconds(30);
/// How far before our own reservation Claude may say the same launch began.
const START_SLACK: chrono::Duration = chrono::Duration::seconds(60);

/// A once-only check of the exact reserved account. Known IDs on that same
/// account are already receipted; every other background row must actually
/// establish that it cannot be this earlier launch. An ended but unrecognised
/// new agent is still a candidate and is never guessed into our receipt.
///
/// `now` is when the new press was made. A run that was only just asked for may not be listed yet, so its absence says
/// nothing until `LISTED_BY` has passed; and Claude's start time may be rounded or read a little earlier than ours, so a
/// row up to `START_SLACK` before the reservation is still a candidate. Both only ever refuse a send.
pub(super) fn proves_no_unidentified_launch(file: &Path, pending: &BackgroundRun, now: &str, answer: &ClaudeCliOutput) -> bool {
    if answer.code != 0 { return false; }
    let Some(agents) = complete_listing(&answer.stdout) else { return false };
    let Ok(saved) = strict_list(file) else { return false };
    let (known, _) = known_runs(file);
    let Ok(folder) = fs::canonicalize(&pending.folder) else { return false };
    let Ok(when) = DateTime::parse_from_rfc3339(&pending.started_at) else { return false };
    if DateTime::parse_from_rfc3339(now).map_or(true, |now| now - when < LISTED_BY) { return false; }
    let earliest = when - START_SLACK;
    for agent in agents {
        let known_receipt = saved.iter().chain(&known).any(|run| {
            if run.account != pending.account || run.id != agent.id { return false; }
            // Short IDs may be reused. If the receipt was for a run before
            // the pending launch but Claude's row started after it, these
            // cannot be the same known observation.
            let prior = DateTime::parse_from_rfc3339(&run.started_at).ok();
            let actual = agent.started_at.as_deref().and_then(|at| DateTime::parse_from_rfc3339(at).ok());
            !matches!((prior, actual), (Some(prior), Some(actual)) if prior < earliest && actual >= earliest)
        });
        if known_receipt { continue; }
        let Some(agent_when) = agent.started_at.as_deref().and_then(|at| DateTime::parse_from_rfc3339(at).ok()) else {
            return false;
        };
        // A run older than even the allowed start-time slack cannot be
        // this launch, including when its old folder is no longer there.
        if agent_when < earliest { continue; }
        let Some(agent_folder) = agent.cwd.as_deref().filter(|cwd| Path::new(cwd).is_absolute())
            .and_then(|cwd| fs::canonicalize(cwd).ok()) else { return false };
        if agent_folder == folder { return false; }
    }
    true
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
            if entries.into_iter().any(|e| e.map_or(true, |e| e.file_name() != "launch.lock" && e.file_name() != "admission.lock")) { return true; }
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
    // As a program being started holds it for a moment: the gate is free all the same.
    let _copy = gate.try_clone().unwrap();
    drop(gate);
    release.send(()).unwrap();
    let result = worker.join().unwrap();
    assert!(result.is_ok(), "a transient OS lock should not lose the ordinary receipt");
    drop(result);
    fs::remove_dir_all(dir).unwrap();
}
