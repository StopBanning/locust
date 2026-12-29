//! Window-independent owner for the repository's cloud computer. Electron's
//! main/index.ts:2975–2978,6173–6289 splits turn admission from an explicit paid
//! setup press. Turning this service off does not start, inspect, or create anything.
//!
//! On quit Electron bounds its shutdown flush (main/index.ts:11514–11544),
//! does not delete or stop a Codespace, and reconciles working turns at the next
//! start (6179). Here close cancels sign-in and not-yet-admitted dispatch,
//! skips waiting requests, and detaches admitted runtimes without a Stop;
//! an admitted mutation already on the wire can finish and save its local receipt,
//! not be reissued. The caller can poll active() without blocking. Wait for local
//! ledger/receipt writes within the app's bounded quit budget, not a long remote
//! call. An interrupted create leaves the pre-create pending receipt; a working
//! turn remains for the startup sweep. No closing path sends stop or remove.
//! A bounded gh/git call already running is not interrupted by close itself;
//! if the application process exits before its runner returns, it cannot promise
//! that the child exited with it. Normal runner cleanup applies while Locust lives.

#[cfg(not(unix))]
use crate::cloud_computer::SignInEvent;
#[cfg(unix)]
use crate::cloud_computer::runner::{LocalSignIn, run_gh, run_git};
use crate::cloud_computer::{CloudComputerHost, CommandAnswer, GhRequest, GitRequest, SignInIo};
use crate::cloud_tasks::Ran;
use crate::cloud_turn_dispatch::{
    CloudDispatchError, CloudDispatchInput, CloudPrepareRequest, CloudSpawnCall, CloudTarget,
    CloudTurnHooks, dispatch_cloud_turn,
};
use crate::cloud_turns::{
    CloudAgent, CloudComputerError, CloudComputerListing, CloudComputerSetupInput, CloudFolder,
    CloudPrepared, CloudPullRequestAction, CloudSetupStep, CloudSignInHooks, CloudSignInInput,
    CloudSignInStep, CloudStartPhase, CloudTurnAction, CloudTurnMemory, CloudTurns, PrepareInput,
    PublicCloudTurn,
};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::sync::{
    Arc, Condvar, Mutex, OnceLock, Weak,
    atomic::{AtomicBool, Ordering},
};

pub const OFF_REASON: &str = "Cloud computers are not on in this version of Locust.";
pub(crate) const CLOSED: &str = "Locust is closing. That cloud request was not started.";
/// The same refusal where it was a Stop, or a newer request in its place, and Locust is staying open.
pub(crate) const STOPPED: &str = "Stopped. That cloud request was not started.";
const CONSENT: &str = "Confirm Set up before Locust starts a cloud computer that may cost money.";
const COPY_BUSY: &str =
    "This cloud copy is busy with another request. Wait for it to finish, then try again.";
const COMPUTER_BUSY: &str =
    "Another operation is using this cloud computer. Stop the sign-in or wait, then try again.";
const NOT_WAITING: &str = "That change is not waiting on your cloud computer any more.";
const INTERACTIVE_WAIT: Duration = Duration::from_secs(5);
const MISSING_GH: &str =
    "GitHub CLI (gh) is not installed. Install it before using a cloud computer.";

pub struct CloudServicePaths {
    pub receipt_file: PathBuf,
    pub electron_turns: PathBuf,
    pub native_turns: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SetupConsent {
    NotGranted,
    Confirmed,
}

/// A projected view of the admitted turn: it contains no credentials.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Dispatch {
    pub mission_id: String,
    pub folder: PathBuf,
    pub runtime: String,
    pub version: Option<String>,
    pub model: Option<String>,
    pub prompt: String,
    /// The message's own files, already in `folder`, for the copy there.
    #[serde(default)]
    pub files: Vec<String>,
    pub follows: Option<String>,
    pub side: bool,
}

/// Distinguish a person's explicit Stop from the window closing. A prepared
/// worker may be refused before launch for either signal, but an admitted
/// runtime must NEVER send remote Stop just because Locust is closing.
pub struct CloudRunControl<'a> {
    stop_requested: &'a dyn Fn() -> bool,
    closing: &'a dyn Fn() -> bool,
}

impl CloudRunControl<'_> {
    pub fn stop_requested(&self) -> bool { (self.stop_requested)() }
    pub fn closing(&self) -> bool { (self.closing)() }
}

/// Admission/ledger lives in the caller. The spawn callbacks run the remote
/// turn to confirmed completion with the existing guarded provider, including
/// explicit Stop, and then return true. On close they must detach rather than
/// send Stop. Return false for an unknown ending; startup will reconcile it.
/// The runtime must inspect both signals before its first launch.
pub trait DispatchRuntime: Send + Sync {
    /// Required before any provider work. The eventual engine owner must
    /// apply native admission, including policy and spending, to this exact
    /// request and its original conversation/route. No permissive default.
    fn preflight(&self, input: &Dispatch) -> Result<(), CloudDispatchError>;
    /// The exact prepared mission must be durably admitted before a runtime
    /// is allowed to receive the person's prompt.
    fn record_mission(&self, mission_id: &str, target: &CloudTarget, prompt: &str, warning: Option<&str>) -> Result<(), String>;
    fn brief_hint(&self, own_folder: Option<&str>);
    fn claude(
        &self,
        host: &CloudComputerHost<'_>,
        target: &CloudTarget,
        call: CloudSpawnCall,
        control: &CloudRunControl<'_>,
    ) -> bool;
    fn codex(
        &self,
        host: &CloudComputerHost<'_>,
        target: &CloudTarget,
        bin: &str,
        args: &[String],
        control: &CloudRunControl<'_>,
    ) -> bool;
    /// Native admission has a separate explicit Stop flag. Closing the
    /// engine does not set it; preparation nevertheless sees both signals.
    fn requested_stop(&self) -> bool { false }
    /// Local acknowledgement that scopes now represent settlement, not a live agent.
    fn settlement_started(&self) {}
    /// The engine uses exactly the executable the service resolved for the
    /// owned computer, not a second discovery or a provider-supplied path.
    fn codex_with_gh(
        &self, host: &CloudComputerHost<'_>, target: &CloudTarget,
        bin: &str, args: &[String], _gh: &Path, control: &CloudRunControl<'_>,
    ) -> bool { self.codex(host, target, bin, args, control) }
    fn claude_with_gh(
        &self, host: &CloudComputerHost<'_>, target: &CloudTarget,
        call: CloudSpawnCall, _gh: &Path, control: &CloudRunControl<'_>,
    ) -> bool { self.claude(host, target, call, control) }
    fn opencode_with_gh(
        &self, host: &CloudComputerHost<'_>, target: &CloudTarget,
        args: &[String], _gh: &Path, control: &CloudRunControl<'_>,
    ) -> bool { self.opencode(host, target, args, control) }
    fn opencode(
        &self,
        host: &CloudComputerHost<'_>,
        target: &CloudTarget,
        args: &[String],
        control: &CloudRunControl<'_>,
    ) -> bool;
}

#[derive(Default)]
pub struct CloudServiceHooks {
    pub changed: Option<Arc<dyn Fn(&PublicCloudTurn) + Send + Sync>>,
    pub open_sign_in: Option<Arc<dyn Fn(&str) -> Result<(), ()> + Send + Sync>>,
    pub dispatch: Option<Arc<dyn DispatchRuntime>>,
}

/// The paired browser's narrower read authority. Kept distinct from
/// legacy desktop lookups so a missing/damaged receipt can be refused and
/// Patch uses the same checked source folder as its exact remote target.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DeskRead {
    Computers,
    Folder(PathBuf),
    Turns{folder:PathBuf,ids:Vec<String>},
    Patch{folder:PathBuf,id:String},
}

#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Request {
    DeskRead(DeskRead),
    Startup,
    Computers,
    ForFolder(PathBuf),
    Of(String),
    Turns(Vec<String>),
    Patch(String),
    Apply(String),
    Discard(String),
    PullRequest {
        mission_id: String,
        message: String,
    },
    Stop(String),
    Remove(String),
    Allow { folder: PathBuf },
    Terminal { name: String, folder: PathBuf },
    Prepare(CloudPrepareRequest),
    Carry {
        mission_id: String,
        folder: PathBuf,
        files: Vec<String>,
    },
    Settled(String),
    Dispatch(Dispatch),
    Setup {
        folder: PathBuf,
        reviewed_repo: String,
        version: Option<String>,
        agent: Option<CloudAgent>,
        consent: SetupConsent,
    },
    SignIn {
        name: String,
        version: Option<String>,
        agent: CloudAgent,
    },
    SignOut {
        name: String,
        agent: CloudAgent,
    },
}

impl Request {
    /// Raw preparation, carrying and completion are private to admission.
    /// The same boundary holds in an in-process engine and on its wire.
    pub(crate) fn window_request(&self) -> bool {
        !matches!(self, Self::Startup | Self::Prepare(_) | Self::Carry { .. }
            | Self::Settled(_) | Self::Dispatch(_))
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Reply {
    Done,
    Of(Option<(String, String)>),
    Turns(Vec<PublicCloudTurn>),
    Patch(Option<String>),
    TurnAction(CloudTurnAction),
    PullRequest(CloudPullRequestAction),
    Computers(CloudComputerListing),
    Folder(CloudFolder),
    Prepared(CloudPrepared),
    Dispatch(Result<(), CloudDispatchError>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Progress {
    Prepare(CloudStartPhase),
    Setup(CloudSetupStep, bool),
    SignIn(CloudSignInStep),
}

trait Ports: Send + Sync {
    fn gh_path(&self) -> Option<PathBuf>;
    fn gh(&self, exe: &Path, req: GhRequest<'_>) -> CommandAnswer;
    fn git(&self, req: GitRequest<'_>) -> CommandAnswer;
    fn sign_in(&self, exe: &Path) -> Box<dyn SignInIo>;
    // The person's own terminal, never the agent's transport. The default
    // refuses so an older/test port cannot launch a real program.
    fn terminal(&self, _paths: &CloudServicePaths, _exe: &Path, _args: &[String], _folder: &Path) -> Result<(), String> {
        Err("That terminal could not be opened.".into())
    }
}

struct Local;
#[cfg(unix)]
impl Ports for Local {
    fn gh_path(&self) -> Option<PathBuf> {
        let preferred = PathBuf::from(crate::github_account::real_gh_command());
        if preferred.is_absolute() {
            return preferred.is_file().then_some(preferred);
        }
        let name = if cfg!(windows) { "gh.exe" } else { "gh" };
        std::env::var_os("PATH")
            .into_iter()
            .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
            .filter(|p| !p.as_os_str().is_empty())
            .map(|dir| dir.join(name))
            .find(|path| path.is_file())
            // The terminal script changes to the workspace before exec. Use
            // exactly the discovered executable, even for a relative PATH entry.
            .and_then(|path| std::path::absolute(path).ok())
    }
    fn gh(&self, exe: &Path, req: GhRequest<'_>) -> CommandAnswer {
        run_gh(exe, req)
    }
    fn git(&self, req: GitRequest<'_>) -> CommandAnswer {
        run_git(Path::new("git"), req)
    }
    fn sign_in(&self, exe: &Path) -> Box<dyn SignInIo> {
        Box::new(LocalSignIn::new(exe.to_path_buf()))
    }
    fn terminal(&self, paths: &CloudServicePaths, exe: &Path, args: &[String], folder: &Path) -> Result<(), String> {
        // Use the same checked, self-deleting Terminal script as opening an
        // ordinary conversation in its own terminal. Never capture its output:
        // GitHub may show a one-time code directly to the person there.
        if !cfg!(target_os = "macos") {
            return Err("That terminal could not be opened.".into());
        }
        let store = crate::store::Store::new(
            paths.receipt_file.parent().ok_or("That terminal could not be opened.")?.to_owned(),
            paths.electron_turns.parent().ok_or("That terminal could not be opened.")?.to_owned(),
        ).map_err(|_| "That terminal could not be opened.")?;
        let directory = store.attachments_dir().map_err(|_| "That terminal could not be opened.")?;
        let script = directory.join(format!("cloud-terminal-{}.command", crate::native::uuid_v4().map_err(|_| "That terminal could not be opened.")?));
        crate::runtime_terminal::open(exe, args, folder, &script, &store)
            .map_err(|_| "That terminal could not be opened.".into())
    }
}

#[cfg(not(unix))]
struct UnavailableSignIn;
#[cfg(not(unix))]
impl SignInIo for UnavailableSignIn {
    fn start(&mut self, _argv: &[String]) -> Result<u64, ()> { Err(()) }
    fn next_event(&mut self, _max_wait: Duration) -> SignInEvent { SignInEvent::TimedOut }
    fn port_free(&mut self, _port: u16) -> bool { false }
    fn reaches(&mut self, _relay: u64, _forward: u64, _port: u16, _max_wait: Duration) -> bool { false }
    fn stop(&mut self, _process: u64) {}
}

#[cfg(not(unix))]
impl Ports for Local {
    fn gh_path(&self) -> Option<PathBuf> { None }
    fn gh(&self, _exe: &Path, _req: GhRequest<'_>) -> CommandAnswer {
        CommandAnswer { code: 127, stdout: Vec::new(), stderr: b"Cloud computers are unavailable on this platform.".to_vec() }
    }
    fn git(&self, _req: GitRequest<'_>) -> CommandAnswer {
        CommandAnswer { code: 127, stdout: Vec::new(), stderr: b"Cloud computers are unavailable on this platform.".to_vec() }
    }
    fn sign_in(&self, _exe: &Path) -> Box<dyn SignInIo> {
        Box::new(UnavailableSignIn)
    }
}

/// A request's completion/progress observer. The worker calls it after releasing
/// the job lock; no observer thread or repeating look is needed.
pub type AnswerWaker = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct JobState {
    progress: Option<Progress>,
    wakers: Vec<AnswerWaker>,
    cancel_waker: Option<AnswerWaker>,
}

struct Job {
    // A published completion is immutable. Polling after its one wake must
    // never mistake contention on observer/progress bookkeeping for no reply.
    answer: OnceLock<Result<Reply, CloudComputerError>>,
    state: Mutex<JobState>,
    cancelled: AtomicBool,
}

impl Job {
    fn progress(&self, progress: Progress) {
        let wakers = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.progress == Some(progress) || self.answer.get().is_some() {
                return;
            }
            state.progress = Some(progress);
            state.wakers.clone()
        };
        for wake in wakers { wake(); }
    }

    fn finish(&self, answer: Result<Reply, CloudComputerError>) {
        let wakers = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if self.answer.set(answer).is_err() {
                return;
            }
            state.cancel_waker.take();
            std::mem::take(&mut state.wakers)
        };
        for wake in wakers { wake(); }
    }
}

/// Shared completion: polling either joined ticket sees the same answer.
/// Cancel is shared too, like Electron's one sign-in Stop controller.
#[derive(Clone)]
pub struct Ticket(Arc<Job>);
impl Ticket {
    pub fn poll(&self) -> Option<Result<Reply, CloudComputerError>> {
        self.0.answer.get().cloned()
    }

    #[cfg(any(test,feature="test-hooks"))]
    pub fn completed_for_test(result:Result<Reply,CloudComputerError>)->Self{
        let answer=OnceLock::new();let _=answer.set(result);
        Self(Arc::new(Job{answer,state:Mutex::new(JobState::default()),cancelled:AtomicBool::new(false)}))
    }

    pub fn progress(&self) -> Option<Progress> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner()).progress
    }

    /// Wake for each new phase and the final answer, including an answer that
    /// landed before this registration. The callback must not block.
    pub fn on_answer(&self, wake: AnswerWaker) {
        let already = {
            let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
            if self.0.answer.get().is_none() {
                state.wakers.push(wake.clone());
            }
            self.0.answer.get().is_some() || state.progress.is_some()
        };
        if already { wake(); }
    }

    pub fn cancel(&self) {
        if !self.0.cancelled.swap(true, Ordering::AcqRel) {
            let notify = self.0.state.lock().unwrap_or_else(|e| e.into_inner()).cancel_waker.take();
            if let Some(notify) = notify { notify(); }
        }
    }

    /// A proxy for a request on the private engine socket. Only its worker
    /// touches the connection; a cancel callback must only hand off work.
    pub(crate) fn remote(work: impl FnOnce(Ticket) + Send + 'static) -> Result<Self, String> {
        let ticket = Ticket(Arc::new(Job {
            answer: OnceLock::new(), state: Mutex::new(JobState::default()),
            cancelled: AtomicBool::new(false),
        }));
        let worker = ticket.clone();
        std::thread::Builder::new().name("locust-cloud-wire".into()).spawn(move || {
            let answer = worker.clone();
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(worker)));
            answer.complete(Err(other("Locust's engine did not confirm the cloud request.")));
        }).map_err(|_| "Locust could not start the cloud request worker.")?;
        Ok(ticket)
    }

    pub(crate) fn was_cancelled(&self) -> bool { self.0.cancelled.load(Ordering::Acquire) }
    pub(crate) fn publish_progress(&self, progress: Progress) { self.0.progress(progress); }
    pub(crate) fn complete(&self, result: Result<Reply, CloudComputerError>) { self.0.finish(result); }
    pub(crate) fn on_cancel(&self, wake: AnswerWaker) {
        let already = {
            let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
            if self.was_cancelled() { true }
            else { state.cancel_waker = Some(wake.clone()); false }
        };
        if already { wake(); }
    }

    pub fn joins(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Scope {
    Repository(String),
    Computer(String),
    Task(String),
    Mission(String),
    SignIn,
}

#[derive(Default)]
struct Scopes {
    held: Mutex<BTreeMap<Scope, ScopePhase>>,
    changed: Condvar,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ScopePhase {
    Active,
    Settling,
}

struct Scoped<'a> {
    owner: &'a Scopes,
    key: Scope,
}

impl Scopes {
    fn try_hold(&self, key: Scope, cancelled: &dyn Fn() -> bool) -> Result<Option<Scoped<'_>>, CloudComputerError> {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if cancelled() {
            return Err(other(CLOSED));
        }
        if held.contains_key(&key) {
            return Ok(None);
        }
        held.insert(key.clone(), ScopePhase::Active);
        Ok(Some(Scoped { owner: self, key }))
    }

    fn hold(&self, key: Scope, cancelled: &dyn Fn() -> bool) -> Result<Scoped<'_>, CloudComputerError> {
        self.hold_until(key, cancelled, None, None)
    }

    /// Give already-running work a chance to finish, but never make a click
    /// wait for an entire OAuth attempt or a paid provisioning request.
    fn hold_interactive(
        &self, key: Scope, cancelled: &dyn Fn() -> bool, busy: &'static str,
    ) -> Result<Scoped<'_>, CloudComputerError> {
        self.hold_until(key, cancelled, Some((std::time::Instant::now() + INTERACTIVE_WAIT, busy)), None)
    }

    fn hold_start(
        &self,
        key: Scope,
        cancelled: &dyn Fn() -> bool,
        settling: &dyn Fn(),
    ) -> Result<Scoped<'_>, CloudComputerError> {
        self.hold_until(
            key,
            cancelled,
            Some((std::time::Instant::now() + INTERACTIVE_WAIT, COPY_BUSY)),
            Some(settling),
        )
    }

    fn hold_until(
        &self, key: Scope, cancelled: &dyn Fn() -> bool,
        deadline: Option<(std::time::Instant, &'static str)>,
        settling: Option<&dyn Fn()>,
    ) -> Result<Scoped<'_>, CloudComputerError> {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let mut announced = false;
        loop {
            if cancelled() {
                return Err(other(CLOSED));
            }
            match held.get(&key) {
                None => {
                    held.insert(key.clone(), ScopePhase::Active);
                    return Ok(Scoped { owner: self, key });
                }
                Some(ScopePhase::Settling) if settling.is_some() => {
                    if !announced {
                        settling.expect("settling progress")();
                        announced = true;
                    }
                }
                Some(_) => {
                    if let Some((at, busy)) = deadline
                        && std::time::Instant::now() >= at
                    {
                        return Err(other(busy));
                    }
                }
            }
            held = self.changed.wait_timeout(held, Duration::from_millis(25))
                .unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

impl Scoped<'_> {
    /// Keep the copy held through the durable settlement, but distinguish a
    /// finishing turn from an agent still running on that copy.
    fn settling(&self) {
        let mut held = self.owner.held.lock().unwrap_or_else(|e| e.into_inner());
        held.insert(self.key.clone(), ScopePhase::Settling);
        self.owner.changed.notify_all();
    }
}

impl Drop for Scoped<'_> {
    fn drop(&mut self) {
        self.owner.held.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.key);
        self.owner.changed.notify_all();
    }
}

struct Inner {
    paths: CloudServicePaths,
    hooks: CloudServiceHooks,
    ports: Arc<dyn Ports>,
    jobs: Mutex<Vec<(Request, Weak<Job>)>>,
    closed: AtomicBool,
    // The ledger has its own short write lock. A remote wait only owns its
    // task, computer, or creation repository, not unrelated work.
    memory: Arc<CloudTurnMemory>,
    scopes: Scopes,
    inherited: OnceLock<std::collections::BTreeSet<String>>,
}

pub struct CloudService(Option<Arc<Inner>>);

/// The engine owns the service. Refuse without even resolving Store when off.
pub fn enabled() -> bool {
    cfg!(unix) && std::env::var_os("LOCUST_NATIVE_CLOUD").is_some_and(|value| value == "1")
}

static OWNER: OnceLock<CloudService> = OnceLock::new();
static OWNER_CLOSING: AtomicBool = AtomicBool::new(false);
static OWNER_STARTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn owner() -> Result<&'static CloudService, String> {
    if !enabled() { return Err(OFF_REASON.into()); }
    if OWNER_CLOSING.load(Ordering::Acquire) { return Err(CLOSED.into()); }
    let service = if let Some(owner) = OWNER.get() { owner } else {
        let store = crate::native::store().ok_or("Locust's store is not available.")?;
        OWNER.get_or_init(|| {
        let paths = CloudServicePaths {
            receipt_file: store.root().join("cloud-computers.json"),
            electron_turns: store.electron().join("cloud-turns.json"),
            native_turns: store.root().join("cloud-turns.json"),
        };
        let inherited = crate::cloud_turns::recorded_working_ids(&paths.native_turns);
        let service = CloudService::new(paths, CloudServiceHooks {
            // The sign-in host validates the HTTPS page and proved loopback
            // before invoking this callback. Do not capture or log its URL.
            open_sign_in: Some(Arc::new(open_sign_in_page)),
            ..CloudServiceHooks::default()
        });
        if let Some(inner) = &service.0 { let _ = inner.inherited.set(inherited); }
        service
        })
    };
    if OWNER_CLOSING.load(Ordering::Acquire) {
        service.close();
        return Err(CLOSED.into());
    }
    // Publish the owner before starting recovery: close_owner can now
    // always close it, even if it races this first request.
    if !OWNER_STARTED.swap(true, Ordering::AcqRel) {
        let _ = service.startup();
    }
    Ok(service)
}

/// Presentation-only memory read; never construct the owner or inspect disk.
pub(crate) fn owner_revision() -> Option<u64> {
    enabled().then(|| OWNER.get().and_then(CloudService::revision).unwrap_or_default())
}

pub(crate) fn close_owner() {
    if enabled() { OWNER_CLOSING.store(true, Ordering::Release); }
    if let Some(service) = OWNER.get() { service.close(); }
}

/// Also safe in an in-process window: resolving Store can touch the disk.
pub(crate) fn owner_request(request: Request) -> Result<Ticket, String> {
    if !enabled() { return Err(OFF_REASON.into()); }
    if !request.window_request() { return Err("The engine does not accept unadmitted cloud turns.".into()); }
    Ticket::remote(move |proxy| {
        if proxy.was_cancelled() { proxy.complete(Err(other(CLOSED))); return; }
        let ticket = match owner().and_then(|owner| owner.request(request)) {
            Ok(ticket) => ticket,
            Err(words) => { proxy.complete(Err(other(words))); return; }
        };
        let cancel = ticket.clone();
        proxy.on_cancel(Arc::new(move || cancel.cancel()));
        let (wake, answer) = std::sync::mpsc::channel();
        ticket.on_answer(Arc::new(move || { let _ = wake.send(()); }));
        while answer.recv().is_ok() {
            if let Some(phase) = ticket.progress() { proxy.publish_progress(phase); }
            if let Some(result) = ticket.poll() { proxy.complete(result); return; }
        }
    })
}

fn open_sign_in_page(url: &str) -> Result<(), ()> {
    #[cfg(unix)]
    {
        let opener = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" };
        std::process::Command::new(opener).arg(url)
            .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null()).status()
            .ok().filter(|status| status.success()).map(|_| ()).ok_or(())
    }
    #[cfg(not(unix))]
    { let _ = url; Err(()) }
}

impl CloudService {
    fn revision(&self) -> Option<u64> {
        self.0.as_ref().map(|inner| inner.memory.revision.load(Ordering::Acquire))
    }

    pub fn new(paths: CloudServicePaths, hooks: CloudServiceHooks) -> Self {
        Self::with_ports(
            enabled(),
            paths,
            hooks,
            Arc::new(Local),
        )
    }

    fn with_ports(
        enabled: bool,
        paths: CloudServicePaths,
        hooks: CloudServiceHooks,
        ports: Arc<dyn Ports>,
    ) -> Self {
        Self(enabled.then(|| {
            Arc::new(Inner {
                paths,
                hooks,
                ports,
                jobs: Default::default(),
                closed: AtomicBool::new(false),
                memory: Default::default(),
                scopes: Scopes::default(),
                inherited: OnceLock::new(),
            })
        }))
    }

    /// Schedule Electron's startup reconciliation (main/index.ts:6179).
    /// The window owner calls this once, after constructing the service.
    pub fn startup(&self) -> Result<Ticket, String> {
        self.request(Request::Startup)
    }

    pub fn request(&self, request: Request) -> Result<Ticket, String> {
        self.request_with_dispatch(request, None)
    }

    fn request_with_dispatch(&self, request: Request, native: Option<Arc<dyn DispatchRuntime>>) -> Result<Ticket, String> {
        let inner = self.0.as_ref().ok_or(OFF_REASON)?;
        if matches!(
            request,
            Request::Setup {
                consent: SetupConsent::NotGranted,
                ..
            }
        ) {
            return Err(CONSENT.into());
        }
        let mut jobs = inner.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if inner.closed.load(Ordering::Acquire) {
            return Err(CLOSED.into());
        }
        jobs.retain(|(_, old)| {
            old.upgrade()
                .is_some_and(|j| j.answer.get().is_none())
        });
        for (prior, job) in &*jobs {
            if joins(prior, &request)
                && let Some(job) = job.upgrade()
            {
                // A per-mission native bridge owns its return channels.
                // A second bridge may never take that mission's launch.
                if native.is_some() { return Err(crate::cloud_turns::ALREADY_ADMITTED.into()); }
                return Ok(Ticket(job));
            }
        }
        if jobs.len() >= 32 {
            return Err("Too many cloud requests are already waiting.".into());
        }
        // Electron main/index.ts:6244–6249,6254–6268: both Setup
        // with an agent and Settings Sign in replace the one controller.
        // Identical requests joined above; a different explicit sign-in
        // cancels the earlier one without waiting on its provider.
        if signs_in(&request) {
            for (prior, job) in &*jobs {
                if signs_in(prior) && let Some(job) = job.upgrade() {
                    job.cancelled.store(true, Ordering::Release);
                }
            }
        }
        let job = Arc::new(Job {
            answer: OnceLock::new(),
            state: Mutex::new(JobState::default()),
            cancelled: AtomicBool::new(false),
        });
        let run = Arc::clone(inner);
        let working = Arc::clone(&job);
        jobs.push((request.clone(), Arc::downgrade(&job)));
        std::thread::Builder::new()
            .name("locust-cloud".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run.run(request, &working, native.as_deref())
                }))
                .unwrap_or_else(|_| Err(other("The cloud worker stopped before it finished.")));
                let result = match result {
                    Err(error) if error == other(CLOSED) && !run.closed.load(Ordering::Acquire) => Err(other(STOPPED)),
                    result => result,
                };
                working.finish(result);
            })
            .map_err(|_| "Locust could not start the cloud worker.")?;
        Ok(Ticket(job))
    }

    /// Stop accepting requests and cancel user-interactive work. The owner can
    /// poll active() within the app's normal bounded shutdown budget.
    pub fn close(&self) {
        let Some(inner) = &self.0 else { return };
        let jobs = inner.jobs.lock().unwrap_or_else(|e| e.into_inner());
        inner.closed.store(true, Ordering::Release);
        for (request, job) in &*jobs {
            // Closing still interrupts a dispatch's preparation via
            // inner.closed. Do not manufacture an explicit remote Stop.
            if !matches!(request, Request::Dispatch(_))
                && let Some(job) = job.upgrade()
            {
                job.cancelled.store(true, Ordering::Release);
            }
        }
    }

    pub fn active(&self) -> usize {
        self.0.as_ref().map_or(0, |inner| {
            inner
                .jobs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .filter(|(_, j)| {
                    j.upgrade().is_some_and(|j| {
                        j.answer.get().is_none()
                    })
                })
                .count()
        })
    }
}

impl Drop for CloudService {
    fn drop(&mut self) {
        self.close();
    }
}

fn signs_in(request: &Request) -> bool {
    matches!(request, Request::SignIn { .. } | Request::Setup { agent: Some(_), .. })
}

fn joins(prior: &Request, next: &Request) -> bool {
    match (prior, next) {
        (Request::Prepare(a), Request::Prepare(b)) => a.mission_id == b.mission_id,
        (Request::Dispatch(a), Request::Dispatch(b)) => a.mission_id == b.mission_id,
        (
            Request::SignIn {
                name: a, agent: c, ..
            },
            Request::SignIn {
                name: b, agent: d, ..
            },
        ) => a == b && c == d,
        _ => prior == next,
    }
}

fn other(words: impl Into<String>) -> CloudComputerError {
    CloudComputerError::Other(words.into())
}

impl Inner {
    fn run(&self, request: Request, job: &Job, native: Option<&dyn DispatchRuntime>) -> Result<Reply, CloudComputerError> {
        let dispatch_runtime = native.or(self.hooks.dispatch.as_deref());
        let closing = || self.closed.load(Ordering::Acquire);
        let is_dispatch = matches!(request, Request::Dispatch(_));
        let stop_requested = || job.cancelled.load(Ordering::Acquire)
            || (is_dispatch && dispatch_runtime.is_some_and(DispatchRuntime::requested_stop));
        let cancelled = || closing() || stop_requested();
        if cancelled() {
            return Err(other(CLOSED));
        }
        // The engine checks managed policy too; a window's stale cached
        // note is not permission to create a computer or start sign-in.
        if matches!(request, Request::Setup { .. } | Request::SignIn { .. })
            && let Some(message) = crate::org_policy::feature_refusal(Some(&crate::org_policy::current()), "cloud")
        { return Err(other(message)); }
        if matches!(request, Request::Dispatch(_)) && dispatch_runtime.is_none() {
            return Err(other("Cloud runtime dispatch is not attached."));
        }
        // Startup is an explicit entry for the future app owner. Read the local
        // ledger first without discovering gh just to find there is no recovery.
        if matches!(request, Request::Startup)
            && self.inherited.get().map_or_else(|| !crate::cloud_turns::has_working_turns(&self.paths.native_turns), |ids| ids.is_empty())
        {
            return Ok(Reply::Done);
        }
        // Match Electron main/index.ts:6200–6205 before opening any provider.
        if matches!(&request, Request::PullRequest { message, .. }
            if message.encode_utf16().take(20_001).count() > 20_000)
        {
            return Ok(Reply::PullRequest(CloudPullRequestAction::Err {
                message: "That change could not be sent to a pull request.".into(),
            }));
        }
        // Electron cloud-turns.ts:507–516 returns no patch without a task
        // receipt. Inspecting a missing receipt needs neither gh nor migration.
        if let Request::Patch(id) = &request
            && crate::cloud_turns::recorded_of(&self.paths.native_turns,id).is_none()
        { return Ok(Reply::Patch(None)); }
        if let Request::DeskRead(DeskRead::Patch{folder,id})=&request
            && !crate::cloud_turns::view_has_turn(&self.paths.native_turns,id,folder).map_err(other)?
        {return Ok(Reply::Patch(None));}
        match &request {
            Request::Settled(id)
                if crate::cloud_turns::recorded_state(&self.paths.native_turns, id)
                    != Some(crate::cloud_turns::CloudTurnState::Working) => return Ok(Reply::Done),
            Request::Carry { mission_id, files, .. }
                if !files.iter().any(|file| crate::cloud_turns::carried_path(file))
                    || crate::cloud_turns::recorded_of(&self.paths.native_turns, mission_id).is_none() => return Ok(Reply::Done),
            _ => {}
        }
        let progress = |stage| job.progress(stage);
        // Mission first, then its stable task key: even a request queued
        // before an admission resolves the newly written receipt.
        let mission = match &request {
            Request::Prepare(req) => Some(req.mission_id.as_str()),
            Request::Dispatch(input) => Some(input.mission_id.as_str()),
            Request::Apply(id) | Request::Discard(id)
                | Request::Carry { mission_id: id, .. } | Request::Settled(id)
                | Request::PullRequest { mission_id: id, .. } => Some(id.as_str()),
            _ => None,
        };
        // Electron's cloud-turns.ts:518–615 runs these actions directly,
        // not after a runtime has finished. Native cannot mutate a running
        // shared copy safely; refuse instead of queuing a stale button press.
        let busy = match request {
            Request::Apply(_) | Request::Discard(_) => Some(Reply::TurnAction(CloudTurnAction::Err { message: COPY_BUSY.into() })),
            Request::PullRequest { .. } => Some(Reply::PullRequest(CloudPullRequestAction::Err { message: COPY_BUSY.into() })),
            _ => None,
        };
        let lease = |key| {
            if busy.is_some() {
                self.scopes.try_hold(key, &cancelled)
            } else if matches!(request, Request::Prepare(_) | Request::Dispatch(_)) {
                self.scopes.hold_start(key, &cancelled, &|| {
                    progress(Progress::Prepare(CloudStartPhase::CloudBringing))
                }).map(Some)
            } else {
                self.scopes.hold(key, &cancelled).map(Some)
            }
        };
        let _mission = match mission {
            Some(id) => match lease(Scope::Mission(id.into()))? {
                Some(held) => Some(held),
                None => return Ok(busy.expect("only an interactive mutation refuses a busy scope")),
            },
            None => None,
        };
        if let Request::Dispatch(input) = &request
            && crate::cloud_turns::recorded_admission(&self.paths.native_turns, &input.mission_id)
                .map_err(other)?
        {
            // The prior admission may have run; this is not a typed
            // start refusal that invites returning the draft to Send.
            return Err(other(crate::cloud_turns::ALREADY_ADMITTED));
        }
        if let Request::Dispatch(input) = &request {
            let runtime = dispatch_runtime.ok_or_else(|| other("Cloud runtime dispatch is not attached."))?;
            // Electron codex-mission.ts:1686 onward/2831: the engine's own
            // policy, spending and start admission gates precede prepare.
            if let Err(error) = runtime.preflight(input) {
                return match error {
                    CloudDispatchError::AdmissionUncertain { message } => Err(other(message)),
                    refusal => Ok(Reply::Dispatch(Err(refusal))),
                };
            }
            if cancelled() {
                return Err(other(CLOSED));
            }
        }
        let target = match &request {
            Request::Prepare(req) => req.follows.as_deref().or(mission),
            Request::Dispatch(input) => input.follows.as_deref().or(mission),
            _ => mission,
        };
        let existing = target.and_then(|id| crate::cloud_turns::recorded_of(&self.paths.native_turns, id));
        let _task = match &existing {
            Some((task, _)) => match lease(Scope::Task(task.clone()))? {
                Some(held) => Some(held),
                None => return Ok(busy.expect("only an interactive mutation refuses a busy scope")),
            },
            None => None,
        };
        // Replacing the controller cancels the old attempt; wait briefly
        // for its owned computer to be released, never overlap sign-ins.
        let _computer = match &request {
            Request::SignIn { name, .. } => {
                Some(self.scopes.hold_interactive(Scope::Computer(name.to_ascii_lowercase()), &cancelled, COMPUTER_BUSY)?)
            }
            Request::SignOut { name, .. } | Request::Stop(name) | Request::Remove(name) =>
                Some(self.scopes.hold_interactive(Scope::Computer(name.to_ascii_lowercase()), &cancelled, COMPUTER_BUSY)?),
            _ => None,
        };
        let state = |id| crate::cloud_turns::recorded_state(&self.paths.native_turns, id);
        // These refusals and no-ops depend only on the ledger (Electron
        // cloud-turns.ts:518–615, 452–457), so no transport error masks them.
        match &request {
            Request::Apply(id) | Request::Discard(id) if state(id) != Some(crate::cloud_turns::CloudTurnState::There) =>
                return Ok(Reply::TurnAction(CloudTurnAction::Err { message: NOT_WAITING.into() })),
            Request::PullRequest { mission_id, .. } if state(mission_id) != Some(crate::cloud_turns::CloudTurnState::There) =>
                return Ok(Reply::PullRequest(CloudPullRequestAction::Err { message: NOT_WAITING.into() })),
            Request::Settled(id) if state(id) != Some(crate::cloud_turns::CloudTurnState::Working) =>
                return Ok(Reply::Done),
            Request::Carry { mission_id, files, .. } if !files.iter().any(|file| crate::cloud_turns::carried_path(file)) || state(mission_id).is_none() =>
                return Ok(Reply::Done),
            _ => {}
        }
        let git = |req: GitRequest<'_>| self.ports.git(req);
        let turn_git = |args: &[&str], folder: &Path| {
            let args: Vec<_> = args.iter().map(|a| a.to_string()).collect();
            let result = self.ports.git(GitRequest {
                args: &args,
                folder,
                env: &[],
            });
            // The service's application errors may not echo git's raw output.
            Ok(Ran::new(
                result.code,
                String::from_utf8_lossy(&result.stdout).into_owned(),
                "",
            ))
        };
        let repository = match &request {
            Request::Setup { reviewed_repo, .. } => Some(Scope::Repository(reviewed_repo.to_ascii_lowercase())),
            Request::Prepare(req) => repository_scope(Path::new(&req.folder), &turn_git),
            _ => None,
        };
        let _repo = repository.map(|key| self.scopes.hold(key, &cancelled)).transpose()?;
        if cancelled() {
            return Err(other(CLOSED));
        }
        // GitHub permission is a separate, explicit terminal action, never
        // setup (index.ts:6292–6299). It must work even before a receipt exists.
        if let Request::Allow { folder } = &request {
            if let Some(message) = crate::org_policy::feature_refusal(Some(&crate::org_policy::current()), "cloud") {
                return Err(other(message));
            }
            let exe = self.ports.gh_path().ok_or_else(|| other(MISSING_GH))?;
            if cancelled() { return Err(other(CLOSED)); }
            let args = ["auth", "refresh", "-h", "github.com", "-s", "codespace"].map(str::to_owned);
            return self.ports.terminal(&self.paths, &exe, &args, folder)
                .map(|_| Reply::Done).map_err(other);
        }
        if matches!(request, Request::Terminal { .. })
            && let Some(message) = crate::org_policy::cloud_terminal_refusal(Some(&crate::org_policy::current()))
        {
            return Err(other(message));
        }
        // Reading attribution needs no gh binary and must not import receipts.
        let local = matches!(request, Request::Of(_) | Request::Turns(_) | Request::DeskRead(DeskRead::Turns{..}));
        let gh_exe = if local {
            PathBuf::new()
        } else {
            match self.ports.gh_path() {
                Some(exe) => exe,
                None if matches!(request, Request::Patch(_)) => return Ok(Reply::Patch(None)),
                None => return Err(other(MISSING_GH)),
            }
        };
        let can_purchase = matches!(
            request,
            Request::Setup {
                consent: SetupConsent::Confirmed,
                ..
            }
        );
        let gh = |req: GhRequest<'_>| {
            if local {
                return CommandAnswer {
                    code: 1,
                    stdout: vec![],
                    stderr: vec![],
                };
            }
            if req.args.first().is_some_and(|arg| arg == "codespace")
                && req.args.get(1).is_some_and(|arg| arg == "create")
                && (!can_purchase || cancelled())
            {
                // Never run, so nothing was made.
                return CommandAnswer {
                    code: 126,
                    stdout: vec![],
                    stderr: vec![],
                };
            }
            self.ports.gh(&gh_exe, req)
        };
        let host = if local {
            CloudComputerHost::new(&gh, &git, [])
        } else {
            match CloudComputerHost::open_receipts(
                &gh,
                &git,
                &self.paths.receipt_file,
                &self.paths.electron_turns,
            ) {
                Ok(host) => host.with_receipt_cancellation(&cancelled),
                Err(_) if matches!(request, Request::Patch(_)) => return Ok(Reply::Patch(None)),
                Err(message) => return Err(other(message)),
            }
        };
        let turns = CloudTurns::new(&self.paths.native_turns, &host, &turn_git, &turn_git)
            .with_memory(Arc::clone(&self.memory))
            .with_on_change(|turn| {
                if let Some(changed) = &self.hooks.changed {
                    changed(turn);
                }
            });
        let open_sign_in =
            |host: &CloudComputerHost<'_>, name: &str, agent, hooks: &mut CloudSignInHooks<'_>| {
                let _sign_in = self.scopes.hold_interactive(Scope::SignIn, &cancelled, COMPUTER_BUSY)?;
                let mut io = self.ports.sign_in(&gh_exe);
                host.sign_in(
                    name,
                    agent,
                    &mut *io,
                    hooks.open,
                    hooks.waiting,
                    hooks.cancelled,
                )
            };
        let mut open = |url: &str| {
            if cancelled() {
                return Err(());
            }
            self.hooks.open_sign_in.as_ref().ok_or(())?(url)
        };
        match request {
            Request::Startup => {
                turns.settle_leftover_scoped(&cancelled, |mission, task| {
                    if self.inherited.get().is_some_and(|ids| !ids.contains(mission)) { return None; }
                    let held = self.scopes.hold(Scope::Mission(mission.into()), &cancelled).ok()?;
                    let task = self.scopes.hold(Scope::Task(task.into()), &cancelled).ok()?;
                    held.settling();
                    task.settling();
                    Some((held, task))
                });
                Ok(Reply::Done)
            }
            Request::Computers => turns
                .computers(CloudComputerHost::list)
                .map(Reply::Computers),
            Request::ForFolder(folder) => turns.for_folder(&folder).map(Reply::Folder),
            Request::Of(id) => crate::cloud_turns::checked_recorded_of(
                &self.paths.native_turns, &self.paths.electron_turns, &id,
            ).map(Reply::Of).map_err(other),
            Request::Turns(ids) => Ok(Reply::Turns(turns.turns(&strs(&ids)))),
            Request::Patch(id) => Ok(Reply::Patch(turns.patch(&id))),
            Request::DeskRead(read)=>match read {
                DeskRead::Computers=>turns.computers_readable(CloudComputerHost::list).map(Reply::Computers),
                DeskRead::Folder(folder)=>turns.folder_readable(&folder).map(Reply::Folder),
                DeskRead::Turns{folder,ids}=>turns.turns_readable(&strs(&ids),&folder).map(Reply::Turns).map_err(other),
                DeskRead::Patch{folder,id}=>turns.patch_readable(&id,&folder).map(Reply::Patch).map_err(other),
            },
            Request::Apply(id) => Ok(Reply::TurnAction(turns.apply(&id))),
            Request::Discard(id) => Ok(Reply::TurnAction(turns.discard(&id))),
            Request::PullRequest {
                mission_id,
                message,
            } => Ok(Reply::PullRequest(
                turns.pull_request(&mission_id, &message),
            )),
            // index.ts:6218–6226: a person's interactive shell, with github's
            // sign-in, is not an agent command. Require Locust's own receipt.
            Request::Terminal { name, folder } => {
                host.reload_receipts().map_err(other)?;
                host.require_owned(&name, None).map_err(other)?;
                if cancelled() { return Err(other(CLOSED)); }
                let args = vec!["codespace".into(), "ssh".into(), "-c".into(), name];
                self.ports.terminal(&self.paths, &gh_exe, &args, &folder)
                    .map(|_| Reply::Done).map_err(other)
            }
            Request::Allow { .. } => unreachable!("permission has no receipt dependency"),
            Request::Stop(name) => turns
                .stop_computer(&name, CloudComputerHost::stop)
                .map(|()| Reply::Done),
            Request::Remove(name) => turns
                .remove_computer(&name, CloudComputerHost::remove)
                .map(|()| Reply::Done),
            Request::Prepare(req) => Ok(Reply::Prepared(prepare_without_purchase(
                &turns,
                req,
                &mut |phase| progress(Progress::Prepare(phase)),
                |name| {
                    let guard = self.scopes.hold_interactive(Scope::Computer(name.to_ascii_lowercase()), &cancelled, COMPUTER_BUSY)
                        .map_err(CloudComputerError::words)?;
                    host.reload_receipts()?;
                    Ok(guard)
                },
                |_| if cancelled() { Err(CLOSED.into()) } else { Ok(()) },
            ))),
            Request::Carry {
                mission_id,
                folder,
                files,
            } => {
                turns.carry(&mission_id, &folder, &strs(&files));
                Ok(Reply::Done)
            }
            Request::Settled(id) => {
                for guard in _mission.iter().chain(_task.iter()) {
                    guard.settling();
                }
                if turns.settled(&id) {
                    Ok(Reply::Done)
                } else {
                    Err(other("The cloud turn ended, but Locust could not save its changes. Locust will read them next time."))
                }
            }
            Request::Dispatch(input) => {
                let runtime = dispatch_runtime.ok_or_else(|| other("Cloud runtime dispatch is not attached."))?;
                let adapter = ServiceDispatch {
                    host: &host,
                    turns: &turns,
                    runtime,
                    gh: &gh_exe,
                    cancelled: &cancelled,
                    control: CloudRunControl { stop_requested: &stop_requested, closing: &closing },
                    scopes: &self.scopes,
                    git: &turn_git,
                    held_task: existing.as_ref().map(|(task, _)| task.as_str()),
                    mission_guard: _mission.as_ref(),
                    task_guard: _task.as_ref(),
                    new_task: std::cell::RefCell::new(None),
                    ended: std::cell::Cell::new(false),
                    settled_receipt: std::cell::Cell::new(false),
                };
                let result = dispatch_cloud_turn(
                    CloudDispatchInput {
                        mission_id: &input.mission_id,
                        folder: &input.folder,
                        runtime: &input.runtime,
                        cli_version: input.version.as_deref(),
                        model: input.model.as_deref(),
                        prompt: &input.prompt,
                        files: &input.files,
                        follows: input.follows.as_deref(),
                        side: input.side,
                        set_up: false,
                    },
                    &adapter,
                    &mut |phase| progress(Progress::Prepare(phase)),
                );
                if let Err(CloudDispatchError::AdmissionUncertain { message }) = &result {
                    return Err(other(message.clone()));
                }
                if result.is_ok() && !adapter.ended.get() {
                    return Err(other(
                        "The cloud turn did not finish here. Locust will read its changes next time.",
                    ));
                }
                if result.is_ok() && !adapter.settled_receipt.get() {
                    return Err(other("The cloud turn ended, but Locust could not save its changes. Locust will read them next time."));
                }
                Ok(Reply::Dispatch(result))
            }
            Request::Setup {
                folder,
                reviewed_repo,
                version,
                agent,
                consent: _,
            } => turns
                .set_up_scoped(
                    CloudComputerSetupInput {
                        folder: &folder,
                        reviewed_repo: &reviewed_repo,
                        open_code_version: version.as_deref(),
                        agent: agent.map(|a| (a, version.as_deref())),
                        open: &mut open,
                        step: &mut |step, waiting| progress(Progress::Setup(step, waiting)),
                        cancelled: &cancelled,
                    },
                    open_sign_in,
                    |name| {
                        let guard = self.scopes.hold_interactive(Scope::Computer(name.to_ascii_lowercase()), &cancelled, COMPUTER_BUSY)?;
                        host.reload_receipts().map_err(other)?;
                        Ok(guard)
                    },
                )
                .map(Reply::Folder),
            Request::SignIn {
                name,
                version,
                agent,
            } => turns
                .sign_in_agent(
                    CloudSignInInput {
                        name: &name,
                        agent,
                        version: version.as_deref(),
                        open: &mut open,
                        step: &mut |step| progress(Progress::SignIn(step)),
                        cancelled: &cancelled,
                    },
                    CloudComputerHost::list,
                    open_sign_in,
                )
                .map(|()| Reply::Done),
            Request::SignOut { name, agent } => turns
                .sign_out_agent(&name, agent, CloudComputerHost::sign_out)
                .map(|()| Reply::Done),
        }
    }
}

fn repository_scope(folder: &Path, git: crate::cloud_tasks::Runner<'_>) -> Option<Scope> {
    let output = git(&["remote", "get-url", "origin"], folder).ok()?;
    if output.code != 0 {
        return None;
    }
    crate::cloud_tasks::github_repo_of(&output.stdout).map(|repo| Scope::Repository(repo.to_ascii_lowercase()))
}

fn strs(values: &[String]) -> Vec<&str> {
    values.iter().map(String::as_str).collect()
}

fn prepare_without_purchase<G>(
    turns: &CloudTurns<'_, CloudComputerHost<'_>>,
    req: CloudPrepareRequest,
    say: &mut dyn FnMut(CloudStartPhase),
    hold_computer: impl FnOnce(&str) -> Result<G, String>,
    before_publish: impl FnOnce(&str) -> Result<(), String>,
) -> CloudPrepared {
    turns.prepare_scoped(
        PrepareInput {
            mission_id: &req.mission_id,
            folder: Path::new(&req.folder),
            follows: req.follows.as_deref(),
            open_code_version: req.open_code_version.as_deref(),
            agent: req
                .agent
                .as_ref()
                .map(|(agent, version)| (*agent, version.as_deref())),
            set_up: false,
        },
        say,
        hold_computer,
        before_publish,
    )
}

struct ServiceDispatch<'a, 'host> {
    host: &'a CloudComputerHost<'host>,
    turns: &'a CloudTurns<'a, CloudComputerHost<'host>>,
    runtime: &'a dyn DispatchRuntime,
    gh: &'a Path,
    cancelled: &'a dyn Fn() -> bool,
    control: CloudRunControl<'a>,
    ended: std::cell::Cell<bool>,
    settled_receipt: std::cell::Cell<bool>,
    scopes: &'a Scopes,
    git: crate::cloud_tasks::Runner<'a>,
    held_task: Option<&'a str>,
    mission_guard: Option<&'a Scoped<'a>>,
    task_guard: Option<&'a Scoped<'a>>,
    new_task: std::cell::RefCell<Option<Scoped<'a>>>,
}

impl CloudTurnHooks for ServiceDispatch<'_, '_> {
    fn prepare(
        &self,
        req: CloudPrepareRequest,
        say: &mut dyn FnMut(CloudStartPhase),
    ) -> CloudPrepared {
        let repo = repository_scope(Path::new(&req.folder), self.git);
        let _repo = match repo.map(|key| self.scopes.hold(key, self.cancelled)).transpose() {
            Ok(guard) => guard,
            Err(error) => return CloudPrepared::Err { message: error.words(), setup: None, sign_in: None },
        };
        if (self.cancelled)() {
            return CloudPrepared::Err { message: CLOSED.into(), setup: None, sign_in: None };
        }
        if self.host.reload_receipts().is_err() {
            return CloudPrepared::Err {
                message: "The cloud computer receipts could not be read. No new computer was started.".into(),
                setup: None,
                sign_in: None,
            };
        }
        prepare_without_purchase(self.turns, req, say, |name| {
            let guard = self.scopes.hold_interactive(Scope::Computer(name.to_ascii_lowercase()), self.cancelled, COMPUTER_BUSY)
                .map_err(CloudComputerError::words)?;
            self.host.reload_receipts()?;
            Ok(guard)
        }, |task| {
            if (self.cancelled)() {
                return Err(CLOSED.into());
            }
            // Claim a fresh task before publishing its receipt. An existing
            // follow-up already held its task before the repository scope.
            if self.held_task != Some(task) {
                *self.new_task.borrow_mut() = Some(self.scopes.hold(Scope::Task(task.into()), self.cancelled)
                    .map_err(|_| CLOSED.to_owned())?);
            }
            Ok(())
        })
    }
    fn carry(&self, id: &str, folder: &Path, files: &[String]) -> Vec<crate::cloud_turns::CarryFailure> {
        if !(self.cancelled)() {
            self.turns.carry(id, folder, &strs(files))
        } else { Vec::new() }
    }
    fn settled(&self, id: &str) {
        if self.ended.get() {
            let new_task = self.new_task.borrow();
            for guard in self.mission_guard.into_iter()
                .chain(self.task_guard)
                .chain(new_task.as_ref())
            {
                guard.settling();
            }
            self.runtime.settlement_started();
            self.settled_receipt.set(self.turns.settled(id));
        }
    }
    fn record_mission(&self, mission_id: &str, target: &CloudTarget, prompt: &str, warning: Option<&str>) -> Result<(), String> {
        if (self.cancelled)() {
            return Err(CLOSED.into());
        }
        self.runtime.record_mission(mission_id, target, prompt, warning)
    }
    fn brief_hint(&self, folder: Option<&str>) {
        if !(self.cancelled)() {
            self.runtime.brief_hint(folder)
        }
    }
    fn spawn_cloud_claude(&self, target: &CloudTarget, call: CloudSpawnCall) {
        if (self.cancelled)() {
            return;
        }
        self.ended
            .set(self.runtime.claude_with_gh(self.host, target, call, self.gh, &self.control));
    }
    fn spawn_cloud_codex(&self, target: &CloudTarget, bin: &str, args: &[String]) {
        if (self.cancelled)() {
            return;
        }
        self.ended.set(
            self.runtime
                .codex_with_gh(self.host, target, bin, args, self.gh, &self.control),
        );
    }
    fn spawn_cloud_opencode(&self, target: &CloudTarget, args: &[String]) {
        if (self.cancelled)() {
            return;
        }
        self.ended.set(
            self.runtime
                .opencode_with_gh(self.host, target, args, self.gh, &self.control),
        );
    }
}

#[cfg(test)]
#[path = "cloud_service/live_tests.rs"]
mod live_tests;

#[cfg(test)]
#[path = "cloud_service_tests.rs"]
mod safety_tests;

#[cfg(unix)]
#[path = "cloud_service/native_bridge.rs"]
mod native_bridge;
#[cfg(unix)]
pub(crate) use native_bridge::{PreparedNativeCloud, NativeDriver, begin_native};
#[cfg(all(unix,test))]
pub(crate) use native_bridge::begin_on_native as test_begin_native_driver;
#[cfg(all(unix,test))]
pub(crate) use live_tests::{native_fixture_service, native_fixture_missing_service, native_fixture_claude_service, native_fixture_open_code_service};
#[cfg(all(unix,test))]
pub(crate) use native_bridge::begin_on as test_begin_native_codex;

#[cfg(all(unix, feature = "test-hooks"))]
#[path = "cloud_service/window_fixture.rs"]
pub mod window_fixture;

#[cfg(all(unix, feature = "test-hooks"))]
pub(crate) fn test_fixture_active() -> bool { window_fixture::active() }
