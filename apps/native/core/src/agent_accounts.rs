//! Named Codex and Claude Code accounts (Electron `main/agent-accounts.ts` and `shared/agent-accounts.ts`). Each added
//! account is a name, an opaque id and a home folder of its own under Locust's data. Its sign-in is the agent's own
//! (`claude auth login`, `codex login`) run with that home, and a run on that account gets only that home in its
//! environment. Only names and ids live here: credential files belong to the agent's CLI, and nothing here reads,
//! copies or prints one.

use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const FOLDER: &str = "agent-accounts";
const LIST: &str = "accounts.json";

// Admission and a named account's credential changes share the engine's authority.
pub(crate) static ADMISSION: Mutex<()> = Mutex::new(());

/// Waits for `ADMISSION`. The gate holds no data, only a turn's place in line: a panic under it (an agent's sign-in)
/// leaves nothing half changed, and refusing the gate for good would stop every later turn until a restart.
pub(crate) fn admission() -> std::sync::MutexGuard<'static, ()> {
    ADMISSION.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
thread_local! {
    static BEFORE_REMOVE_SAVE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}
pub const UNSUPPORTED: &str = "This Locust engine cannot manage added accounts. Restart Locust before changing them.";

pub const UNREADABLE: &str = "The saved account list could not be read. No account was changed.";
pub const NAME_IT: &str = "Give the account a name of up to 80 characters.";
pub const NOT_SUPPORTED: &str = "This agent does not support another account.";
pub const CHOOSE_ONE: &str = "Choose an account from Settings. Nothing was started.";
pub const REMOVED: &str = "That account was removed. Choose another account in Settings. Nothing was started.";
pub const MOVED: &str = "The account folder has moved. Nothing was removed or started.";
pub const MOVED_ADD: &str = "The account folder has moved. Nothing was added.";
pub const BUSY_REMOVE: &str = "This agent is busy. Stop its runs and sign-in before removing the account.";
pub const BUSY_LOGIN: &str = "This agent is busy. Finish its runs before signing in again.";
const CLOSING: &str = "Locust is closing. No sign-in was started.";
pub const NO_SIGN_IN: &str = "The agent could not open its sign-in. Your other accounts are unchanged.";
pub const OTHER_AGENT: &str = "That account belongs to another agent. Nothing was started.";
pub const OTHER_AGENT_FOR_NEW: &str = "That account belongs to another agent. New conversations are unchanged.";
pub const IN_PROGRESS: &str = "This account is being removed or signed in. Finish that first. Nothing was started.";

/// An account held for a run or a change. Letting go unlocks it, rather than leaving that to the file closing: a program
/// Locust is starting at that moment holds a copy of every open file until it is running, and the account would look
/// busy for as long ("This agent is busy…" on a sign-in with nothing running).
#[derive(Debug)]
pub struct Lease(std::fs::File);

impl Drop for Lease {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Agent {
    Claude,
    Codex,
}

impl Agent {
    pub fn parse(runtime: &str) -> Option<Self> {
        match runtime {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }
    /// The agent's own documented sign-in.
    pub fn login_args(self) -> &'static [&'static str] {
        match self {
            Self::Claude => &["auth", "login"],
            Self::Codex => &["login"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountState {
    New,
    Waiting,
    Ready,
    Failed,
}

impl AccountState {
    fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Waiting => "waiting",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "new" => Self::New,
            "waiting" => Self::Waiting,
            "ready" => Self::Ready,
            "failed" => Self::Failed,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub agent: Agent,
    pub name: String,
    pub state: AccountState,
}

pub fn is_account_id(id: &str) -> bool {
    id.len() == 40 && id.starts_with("account_") && id[8..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The usage and limits key: each account's are its own.
pub fn usage_key(runtime: &str, account: Option<&str>) -> String {
    account.map_or_else(|| runtime.to_owned(), |a| format!("{runtime}:{a}"))
}

/// The account a route names (`...-account:account_<32 hex>`), if any.
pub fn account_from_route(route: &str) -> Option<&str> {
    let (_, id) = route.rsplit_once("-account:")?;
    is_account_id(id).then_some(id)
}

/// What a run or sign-in on this account gets: its home, and none of the person's own keys.
pub fn env_for(agent: Agent, home: &Path) -> Vec<(&'static str, String)> {
    let home = home.to_string_lossy().into_owned();
    match agent {
        Agent::Claude => vec![("CLAUDE_CONFIG_DIR", home), ("ANTHROPIC_API_KEY", String::new()), ("ANTHROPIC_AUTH_TOKEN", String::new()), ("CLAUDE_CODE_OAUTH_TOKEN", String::new())],
        Agent::Codex => vec![
            ("CODEX_HOME", home.clone()),
            ("CODEX_SQLITE_HOME", home),
            ("OPENAI_API_KEY", String::new()),
            ("CODEX_API_KEY", String::new()),
            ("OPENAI_ACCESS_TOKEN", String::new()),
            ("CODEX_ACCESS_TOKEN", String::new()),
        ],
    }
}

/// Written readable by this user alone (Electron writes the list with mode 0600).
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(bytes)
}

fn name_of(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 80 || value.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f) {
        return Err(NAME_IT.into());
    }
    Ok(trimmed.to_owned())
}

/// A sign-in in progress: how to stop it.
pub type Cancel = Box<dyn FnOnce() + Send>;
/// Starts the agent's sign-in with this home and environment; `done` is told once whether it worked.
pub type Login = dyn Fn(Agent, &Path, &[(&'static str, String)], Box<dyn FnOnce(bool) + Send>) -> Result<Cancel, String> + Send + Sync;

#[derive(Default)]
struct Live {
    /// Sign-ins under way, by account, each with its own number so a stale answer changes nothing.
    pending: HashMap<String, (u64, Option<Cancel>)>,
    closed: bool,
    next: u64,
    removing: HashSet<String>,
}

pub struct Accounts {
    root: PathBuf,
    login: Arc<Login>,
    refusal: Box<dyn Fn() -> Option<String> + Send + Sync>,
    in_use: Box<dyn Fn(Agent, &str) -> bool + Send + Sync>,
    live: Arc<Mutex<Live>>,
    /// One change at a time (Electron's serial queue).
    serial: Arc<Mutex<()>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Record {
    account: Account,
    for_new: bool,
}

impl Accounts {
    pub fn new(
        data: &Path,
        login: Arc<Login>,
        refusal: Box<dyn Fn() -> Option<String> + Send + Sync>,
        in_use: Box<dyn Fn(Agent, &str) -> bool + Send + Sync>,
    ) -> Self {
        Self { root: data.join(FOLDER), login, refusal, in_use, live: Arc::default(), serial: Arc::default() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn home_for(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    fn load_records_from(root: &Path, live: &Live) -> Result<Vec<Record>, String> {
        Self::read_records_from(root, Some(live))
    }

    fn read_records_from(root: &Path, live: Option<&Live>) -> Result<Vec<Record>, String> {
        let text = match std::fs::read_to_string(root.join(LIST)) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(_) => return Err(UNREADABLE.into()),
        };
        let value: Value = serde_json::from_str(&text).map_err(|_| UNREADABLE.to_owned())?;
        let list = value.as_array().ok_or(UNREADABLE)?;
        list.iter()
            .map(|a| {
                let id = a["id"].as_str().filter(|id| is_account_id(id)).ok_or(UNREADABLE)?;
                let agent = a["runtime"].as_str().and_then(Agent::parse).ok_or(UNREADABLE)?;
                let name = a["name"].as_str().ok_or(UNREADABLE)?;
                let mut state = a["state"].as_str().and_then(AccountState::parse).ok_or(UNREADABLE)?;
                let for_new = match &a["forNew"] {
                    Value::Null => false,
                    Value::Bool(true) => true,
                    _ => return Err(UNREADABLE.into()),
                };
                // A sign-in this process is not running was interrupted.
                if state == AccountState::Waiting && live.is_some_and(|live| !live.pending.contains_key(id)) {
                    state = AccountState::Failed;
                }
                Ok(Record {
                    account: Account { id: id.to_owned(), agent, name: name.to_owned(), state },
                    for_new,
                })
            })
            .collect()
    }

    fn load_records(&self) -> Result<Vec<Record>, String> {
        let live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        Self::load_records_from(&self.root, &live)
    }

    fn load(&self) -> Result<Vec<Account>, String> {
        Ok(self.load_records()?.into_iter().map(|r| r.account).collect())
    }

    fn save_records_to(root: &Path, records: &[Record]) -> Result<(), String> {
        std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let list: Vec<Value> = records
            .iter()
            .map(|r| {
                let mut obj = json!({
                    "id": r.account.id,
                    "runtime": r.account.agent.as_str(),
                    "name": r.account.name,
                    "state": r.account.state.as_str(),
                });
                if r.for_new {
                    obj["forNew"] = json!(true);
                }
                obj
            })
            .collect();
        let temp = root.join(format!("{LIST}.tmp"));
        write_private(&temp, Value::Array(list).to_string().as_bytes()).map_err(|e| e.to_string())?;
        std::fs::rename(&temp, root.join(LIST)).map_err(|e| e.to_string())
    }

    /// The list with new conversations of `agent` on `id` alone, or on none (This Mac's sign-in).
    fn with_for_new(mut records: Vec<Record>, agent: Agent, id: Option<&str>) -> Vec<Record> {
        for r in &mut records {
            if r.account.agent == agent {
                r.for_new = id == Some(r.account.id.as_str());
            }
        }
        records
    }

    fn set_state(root: &Path, live: &Live, id: &str, state: AccountState, only_if: Option<AccountState>) {
        if let Ok(mut records) = Self::load_records_from(root, live) {
            for r in records.iter_mut().filter(|r| r.account.id == id && only_if.is_none_or(|s| r.account.state == s)) {
                r.account.state = state;
            }
            let _ = Self::save_records_to(root, &records);
        }
    }

    /// The account folder, refused when it or the folder holding it is a link or has moved.
    fn owned_home(&self, id: &str) -> Result<PathBuf, String> {
        let home = self.home_for(id);
        let link = |p: &Path| std::fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(true);
        if link(&self.root) || link(&home) {
            return Err(MOVED.into());
        }
        let real_root = std::fs::canonicalize(&self.root).map_err(|_| MOVED.to_owned())?;
        let real_home = std::fs::canonicalize(&home).map_err(|_| MOVED.to_owned())?;
        if real_home.parent() != Some(real_root.as_path()) {
            return Err(MOVED.into());
        }
        Ok(home)
    }

    /// The stable lease file is beside the account home, not inside it: removing
    /// the home must never remove the inode another Locust has locked. The OS
    /// releases a lease even if a process dies. No lease is ever waited on.
    fn lease_file(&self, id: &str) -> Result<std::fs::File, String> {
        if !is_account_id(id) {
            return Err(CHOOSE_ONE.into());
        }
        let name = format!(".use-{id}.lock");
        if std::fs::symlink_metadata(&self.root).map(|m| !m.is_dir() || m.file_type().is_symlink()).unwrap_or(true) {
            return Err(MOVED.into());
        }
        #[cfg(unix)]
        let file = {
            use std::{ffi::CString, os::fd::{AsRawFd, FromRawFd}, os::unix::fs::{OpenOptionsExt, MetadataExt}};
            let folder = std::fs::OpenOptions::new().read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
                .open(&self.root).map_err(|_| MOVED.to_owned())?;
            let name = CString::new(name).map_err(|_| MOVED.to_owned())?;
            // Anchored at the opened account directory; no following a replaced
            // lock file or silently creating a new inode by truncating/removing it.
            let fd = unsafe { libc::openat(folder.as_raw_fd(), name.as_ptr(),
                libc::O_RDWR | libc::O_CREAT | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC, 0o600) };
            if fd < 0 { return Err(MOVED.into()); }
            let file = unsafe { std::fs::File::from_raw_fd(fd) };
            let meta = file.metadata().map_err(|_| MOVED.to_owned())?;
            if !meta.is_file() || meta.nlink() != 1 { return Err(MOVED.into()); }
            let current = std::fs::metadata(&self.root).map_err(|_| MOVED.to_owned())?;
            let opened = folder.metadata().map_err(|_| MOVED.to_owned())?;
            if current.dev() != opened.dev() || current.ino() != opened.ino() { return Err(MOVED.into()); }
            file
        };
        #[cfg(not(unix))]
        let file = {
            let path = self.root.join(name);
            if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink() || !m.is_file()) {
                return Err(MOVED.into());
            }
            let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false)
                .open(path).map_err(|_| MOVED.to_owned())?;
            if !file.metadata().is_ok_and(|m| m.is_file()) { return Err(MOVED.into()); }
            file
        };
        Ok(file)
    }

    /// Shared for a live provider process; exclusive for changes to its account.
    /// The caller must choose the environment only after acquiring this lease.
    pub(crate) fn lease_for_launch(&self, runtime: &str, account: Option<&str>) -> Result<Option<Lease>, String> {
        let Some(id) = account else { return Ok(None); };
        self.allowed()?;
        let found = self.get(id)?;
        if found.agent.as_str() != runtime { return Err(OTHER_AGENT.into()); }
        let file = self.lease_file(id)?;
        file.try_lock_shared().map_err(|_| IN_PROGRESS.to_owned())?;
        let lease = Lease(file);
        // The account could have been removed while this lease was being opened.
        self.launch_env(runtime, Some(id))?;
        Ok(Some(lease))
    }

    fn detached_in_use(&self, account: &Account) -> bool {
        account.agent == Agent::Claude
            && self.root.parent().is_none_or(|data| crate::claude_background::named_account_in_use(data, &account.id))
    }

    fn change_lease(&self, id: &str, busy: &str) -> Result<Lease, String> {
        let file = self.lease_file(id)?;
        file.try_lock().map_err(|_| busy.to_owned())?;
        Ok(Lease(file))
    }

    fn allowed(&self) -> Result<(), String> {
        (self.refusal)().map_or(Ok(()), Err)
    }

    fn get(&self, id: &str) -> Result<Account, String> {
        if !is_account_id(id) {
            return Err(CHOOSE_ONE.into());
        }
        self.load()?.into_iter().find(|a| a.id == id).ok_or_else(|| REMOVED.to_owned())
    }

    pub fn list(&self) -> Result<Vec<Account>, String> {
        let _one = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        self.load()
    }

    pub fn add(&self, runtime: &str, name: &str) -> Result<Account, String> {
        let _one = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        self.allowed()?;
        let agent = Agent::parse(runtime).ok_or(NOT_SUPPORTED)?;
        let mut records = self.load_records()?;
        let id = format!("account_{}", crate::native::uuid_v4().map_err(|e| e.to_string())?.replace('-', ""));
        let account = Account { id, agent, name: name_of(name)?, state: AccountState::New };
        std::fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        if std::fs::symlink_metadata(&self.root).map(|m| m.file_type().is_symlink()).unwrap_or(true) {
            return Err(MOVED_ADD.into());
        }
        let home = self.home_for(&account.id);
        std::fs::create_dir(&home).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        }
        records.push(Record { account: account.clone(), for_new: false });
        Self::save_records_to(&self.root, &records)?;
        Ok(account)
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<(), String> {
        let _one = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        self.allowed()?;
        let account = self.get(id)?;
        // agent-accounts.ts:76–79: changing a label is not a credential operation.
        let next = name_of(name)?;
        // Serialize only the brief record write against the owner's login callback.
        // Read the saved state as-is: a label change cannot normalize a waiting
        // sign-in owned by another process into an interrupted/failed sign-in.
        let _live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        let mut records = Self::read_records_from(&self.root, None)?;
        for r in records.iter_mut().filter(|r| r.account.id == account.id) {
            r.account.name = next.clone();
        }
        Self::save_records_to(&self.root, &records)
    }

    /// Removal is allowed whatever the policy says: it only takes something away.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let _admission = admission();
        let _one = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        let account = self.get(id)?;
        self.live.lock().unwrap_or_else(|e| e.into_inner()).removing.insert(account.id.clone());
        let result = (|| {
            let pending = self.live.lock().unwrap_or_else(|e| e.into_inner()).pending.contains_key(&account.id);
            if pending || (self.in_use)(account.agent, &account.id) {
                return Err(BUSY_REMOVE.to_owned());
            }
            let _lease = self.change_lease(&account.id, BUSY_REMOVE)?;
            if self.detached_in_use(&account) { return Err(BUSY_REMOVE.into()); }
            let home = self.owned_home(&account.id)?;
            #[cfg(test)]
            BEFORE_REMOVE_SAVE.with(|hook| if let Some(hook) = hook.borrow_mut().take() { hook(); });
            // The removal is saved before the folder goes: a failed delete leaves an orphan, never a dangling account.
            let records: Vec<Record> = self.load_records()?.into_iter().filter(|r| r.account.id != account.id).collect();
            Self::save_records_to(&self.root, &records)?;
            let _ = std::fs::remove_dir_all(home);
            Ok(())
        })();
        self.live.lock().unwrap_or_else(|e| e.into_inner()).removing.remove(&account.id);
        result
    }

    pub fn login(&self, id: &str) -> Result<(), String> {
        let _admission = admission();
        let _one = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        self.allowed()?;
        let account = self.get(id)?;
        if self.live.lock().unwrap_or_else(|e| e.into_inner()).pending.contains_key(&account.id) {
            return Ok(());
        }
        if (self.in_use)(account.agent, &account.id) {
            return Err(BUSY_LOGIN.into());
        }
        let lease = Arc::new(self.change_lease(&account.id, BUSY_LOGIN)?);
        if self.detached_in_use(&account) { return Err(BUSY_LOGIN.into()); }
        let home = self.owned_home(&account.id)?;
        let job = {
            let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
            if live.closed {
                return Err(CLOSING.into());
            }
            live.next += 1;
            let job = live.next;
            live.pending.insert(account.id.clone(), (job, None));
            Self::set_state(&self.root, &live, &account.id, AccountState::Waiting, None);
            job
        };
        let (live, root, account_id, agent) = (self.live.clone(), self.root.clone(), account.id.clone(), account.agent);
        // Keep the original through the synchronous launch result as well: a
        // failed spawn may drop the callback before we write the refused state.
        let callback_lease = lease.clone();
        let done: Box<dyn FnOnce(bool) + Send> = Box::new(move |ok| {
            // The child has actually exited, not just received Stop. Even a
            // cancelled or stale completion keeps the lease until this point.
            let _lease = callback_lease;
            let mut live = live.lock().unwrap_or_else(|e| e.into_inner());
            if live.pending.get(&account_id).map(|(j, _)| *j) != Some(job) {
                return;
            }
            live.pending.remove(&account_id);
            if let Ok(mut records) = Self::load_records_from(&root, &live) {
                for r in records.iter_mut().filter(|r| r.account.id == account_id) {
                    r.account.state = if ok { AccountState::Ready } else { AccountState::Failed };
                }
                // Just signed in, and no other account has new conversations: they move to it (Electron 0.876).
                if ok && !records.iter().any(|r| r.account.agent == agent && r.for_new) {
                    records = Self::with_for_new(records, agent, Some(&account_id));
                }
                let _ = Self::save_records_to(&root, &records);
            }
        });
        match (self.login)(account.agent, &home, &env_for(account.agent, &home), done) {
            Ok(cancel) => {
                let stop = {
                    let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
                    if live.closed {
                        // Dispose may have drained the pending job while the CLI's
                        // start was returning the handle. It still owns that process.
                        Some(cancel)
                    } else {
                        if let Some((j, slot)) = live.pending.get_mut(&account.id)
                            && *j == job
                        {
                            *slot = Some(cancel);
                        }
                        None
                    }
                };
                if let Some(cancel) = stop {
                    cancel();
                    return Err(CLOSING.into());
                }
                Ok(())
            }
            Err(_) => {
                let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
                if live.closed {
                    // Do not write a failure to the next owner's saved list after dispose.
                    return Err(CLOSING.into());
                }
                live.pending.remove(&account.id);
                Self::set_state(&self.root, &live, &account.id, AccountState::Failed, None);
                Err(NO_SIGN_IN.into())
            }
        }
    }

    pub fn cancel(&self, id: &str) -> Result<(), String> {
        let _admission = admission();
        let _one = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        let account = self.get(id)?;
        let cancel = {
            let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
            // Only the owner of a login can cancel it. A different process's
            // waiting record is not an interrupted login to write as Failed.
            let Some((_, cancel)) = live.pending.remove(&account.id) else { return Ok(()); };
            Self::set_state(&self.root, &live, &account.id, AccountState::Failed, Some(AccountState::Waiting));
            cancel
        };
        if let Some(cancel) = cancel {
            cancel();
        }
        Ok(())
    }

    /// Puts new conversations of `runtime` on an added, signed-in account, or back on This Mac's sign-in.
    pub fn use_for_new(&self, runtime: &str, id: Option<&str>) -> Result<(), String> {
        let _one = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        self.allowed()?;
        let agent = Agent::parse(runtime).ok_or(NOT_SUPPORTED)?;
        let records = self.load_records()?;
        let next = match id {
            None => Self::with_for_new(records, agent, None),
            Some(id) => {
                if !is_account_id(id) {
                    return Err(CHOOSE_ONE.into());
                }
                let found = records.iter().find(|r| r.account.id == id).ok_or_else(|| REMOVED.to_owned())?;
                if found.account.agent != agent {
                    return Err(OTHER_AGENT_FOR_NEW.into());
                }
                if found.account.state != AccountState::Ready {
                    return Err(format!("Sign in to {} first. New conversations are unchanged.", found.account.name));
                }
                Self::with_for_new(records, agent, Some(id))
            }
        };
        Self::save_records_to(&self.root, &next)
    }

    /// The account new conversations of `runtime` run on: an added one that is signed in, else none (This Mac's sign-in).
    pub fn for_new(&self, runtime: &str) -> Result<Option<String>, String> {
        let _one = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        let Some(agent) = Agent::parse(runtime) else { return Ok(None) };
        Ok(self
            .load_records()?
            .into_iter()
            .find(|r| r.account.agent == agent && r.for_new && r.account.state == AccountState::Ready)
            .map(|r| r.account.id))
    }

    /// The environment a run on `account` adds to its launch: nothing without an account, so the launch stays
    /// exactly as it was.
    pub fn launch_env(&self, runtime: &str, account: Option<&str>) -> Result<Vec<(&'static str, String)>, String> {
        let Some(account) = account else { return Ok(vec![]) };
        self.allowed()?;
        let found = self.get(account)?;
        if found.agent.as_str() != runtime {
            return Err(OTHER_AGENT.into());
        }
        let home = self.owned_home(&found.id)?;
        let live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        if live.removing.contains(&found.id) || live.pending.contains_key(&found.id) {
            return Err(IN_PROGRESS.into());
        }
        Ok(env_for(found.agent, &home))
    }

    /// After disposal, wait only for a caller already returning its child
    /// handle or completing its saved account change. Never declare a clean
    /// owner quit while a launch can still be handed back.
    pub(crate) fn wait_for_closed_changes(&self, limit: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + limit;
        loop {
            match self.serial.try_lock() {
                Ok(_) => return true,
                Err(std::sync::TryLockError::WouldBlock) if std::time::Instant::now() < deadline =>
                    std::thread::sleep(std::time::Duration::from_millis(10)),
                Err(_) => return false,
            }
        }
    }

    /// Locust is quitting: every sign-in under way stops.
    pub fn dispose(&self) {
        let jobs: Vec<Cancel> = {
            let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
            live.closed = true;
            live.pending.drain().filter_map(|(_, (_, c))| c).collect()
        };
        for cancel in jobs {
            cancel();
        }
    }
}

/// The window exchanges only account metadata, never a login environment or credential.
#[derive(Clone, Debug)]
pub enum Change {
    Read,
    Add { runtime: String, name: String },
    Rename { id: String, name: String },
    Login(String),
    Cancel(String),
    Remove(String),
    UseForNew { runtime: String, id: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub accounts: Vec<Account>,
    pub for_new: Vec<String>,
}

impl Accounts {
    pub fn request(&self, change: Change) -> Result<Snapshot, String> {
        match change {
            Change::Read => {}
            Change::Add { runtime, name } => { self.add(&runtime, &name)?; }
            Change::Rename { id, name } => self.rename(&id, &name)?,
            Change::Login(id) => self.login(&id)?,
            Change::Cancel(id) => self.cancel(&id)?,
            Change::Remove(id) => self.remove(&id)?,
            Change::UseForNew { runtime, id } => self.use_for_new(&runtime, id.as_deref())?,
        }
        let _one = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        let records = self.load_records()?;
        let for_new = records.iter().filter(|r| r.for_new && r.account.state == AccountState::Ready)
            .map(|r| r.account.id.clone()).collect();
        Ok(Snapshot { accounts: records.into_iter().map(|r| r.account).collect(), for_new })
    }
}

pub(crate) mod wire {
    use super::*;
    const BAD: &str = "The account request or answer could not be read.";

    pub fn request(change: Change) -> Value {
        match change {
            Change::Read => json!({"op":"agent-accounts","change":"read"}),
            Change::Add { runtime, name } => json!({"op":"agent-accounts","change":"add","runtime":runtime,"name":name}),
            Change::Rename { id, name } => json!({"op":"agent-accounts","change":"rename","id":id,"name":name}),
            Change::Login(id) => json!({"op":"agent-accounts","change":"login","id":id}),
            Change::Cancel(id) => json!({"op":"agent-accounts","change":"cancel","id":id}),
            Change::Remove(id) => json!({"op":"agent-accounts","change":"remove","id":id}),
            Change::UseForNew { runtime, id } => json!({"op":"agent-accounts","change":"use-for-new","runtime":runtime,"id":id}),
        }
    }

    pub fn decode(value: &Value) -> Result<Change, String> {
        let word = |key: &str| value[key].as_str().map(str::to_owned).ok_or_else(|| BAD.to_owned());
        Ok(match value["change"].as_str() {
            Some("read") => Change::Read,
            Some("add") => Change::Add { runtime: word("runtime")?, name: word("name")? },
            Some("rename") => Change::Rename { id: word("id")?, name: word("name")? },
            Some("login") => Change::Login(word("id")?),
            Some("cancel") => Change::Cancel(word("id")?),
            Some("remove") => Change::Remove(word("id")?),
            Some("use-for-new") => Change::UseForNew {
                runtime: word("runtime")?, id: if value.get("id").is_some_and(Value::is_null) { None } else { Some(word("id")?) },
            },
            _ => return Err(BAD.into()),
        })
    }

    pub fn snapshot_json(snapshot: Snapshot) -> Value {
        json!({"accounts": snapshot.accounts.into_iter().map(|a| json!({
            "id": a.id, "runtime": a.agent.as_str(), "name": a.name, "state": a.state.as_str(),
        })).collect::<Vec<_>>(), "forNew":snapshot.for_new})
    }

    pub fn snapshot_from(value: &Value) -> Result<Snapshot, String> {
        let mut accounts = Vec::new();
        for row in value["accounts"].as_array().ok_or(BAD)? {
            accounts.push(Account {
                id: row["id"].as_str().filter(|id| is_account_id(id)).ok_or(BAD)?.to_owned(),
                agent: row["runtime"].as_str().and_then(Agent::parse).ok_or(BAD)?,
                name: row["name"].as_str().ok_or(BAD)?.to_owned(),
                state: row["state"].as_str().and_then(AccountState::parse).ok_or(BAD)?,
            });
        }
        let for_new = value["forNew"].as_array().ok_or(BAD)?.iter()
            .map(|id| id.as_str().filter(|id| accounts.iter().any(|a| a.id == *id && a.state == AccountState::Ready))
                .map(str::to_owned).ok_or_else(|| BAD.to_owned())).collect::<Result<Vec<_>, _>>()?;
        Ok(Snapshot { accounts, for_new })
    }
}

static SHARED: Mutex<Option<HashMap<PathBuf, Arc<Accounts>>>> = Mutex::new(None);

/// Shares one live `Accounts` handle per data folder so runs and Settings see the same pending sign-ins and removals.
pub fn register(accounts: Arc<Accounts>) -> Arc<Accounts> {
    if let Some(data) = accounts.root().parent() {
        let mut guard = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        guard.get_or_insert_with(HashMap::new).insert(data.to_path_buf(), accounts.clone());
    }
    accounts
}

pub fn registered(data: &Path) -> Option<Arc<Accounts>> {
    let guard = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().and_then(|m| m.get(data).cloned())
}

pub fn shared(
    data: &Path,
    login: Arc<Login>,
    refusal: Box<dyn Fn() -> Option<String> + Send + Sync>,
    in_use: Box<dyn Fn(Agent, &str) -> bool + Send + Sync>,
) -> Arc<Accounts> {
    let mut guard = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    map.entry(data.to_path_buf())
        .or_insert_with(|| Arc::new(Accounts::new(data, login, refusal, in_use)))
        .clone()
}

/// The agent's own sign-in, run for real: hidden, with its home, every line of its output discarded, and only whether
/// it worked reported (Electron's `startAccountLogin`).
pub fn start_login(program: &Path, agent: Agent, home: &Path, env: &[(&'static str, String)], done: Box<dyn FnOnce(bool) + Send>) -> Result<Cancel, String> {
    use std::process::{Command, Stdio};
    let mut command = Command::new(program);
    command.args(agent.login_args()).current_dir(home).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    for (key, value) in env {
        command.env(key, value);
    }
    crate::runtime::process::own_group(&mut command);
    // Electron agent-account-login.ts:9–12: the agent owns sign-in; never open a Windows console for it.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = crate::runtime::process::spawn_when_free(&mut command).map_err(|_| NO_SIGN_IN.to_owned())?;
    let pid = child.id();
    let waiting = Arc::new(());
    let still = Arc::downgrade(&waiting);
    std::thread::spawn(move || {
        let ok = child.wait().map(|s| s.success()).unwrap_or(false);
        drop(waiting);
        done(ok);
    });
    // agent-account-login.ts:24: a page closed without finishing leaves the agent waiting for good.
    let limit = login_limit();
    std::thread::spawn(move || {
        let end = std::time::Instant::now() + limit;
        while still.strong_count() > 0 {
            let left = end.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() { return crate::runtime::process::kill_process(pid); }
            std::thread::sleep(left.min(std::time::Duration::from_millis(500)));
        }
    });
    Ok(Box::new(move || crate::runtime::process::kill_process(pid)))
}

/// How long an agent's own sign-in may wait for the person (agent-account-login.ts:24).
pub const LOGIN_LIMIT: std::time::Duration = std::time::Duration::from_secs(10 * 60);

#[cfg(test)]
thread_local! {
    static LOGIN_LIMIT_HERE: std::cell::Cell<Option<std::time::Duration>> = const { std::cell::Cell::new(None) };
}
fn login_limit() -> std::time::Duration {
    #[cfg(test)]
    if let Some(limit) = LOGIN_LIMIT_HERE.with(|c| c.get()) { return limit; }
    LOGIN_LIMIT
}

#[cfg(test)]
#[path = "agent_accounts_tests.rs"]
mod tests;
