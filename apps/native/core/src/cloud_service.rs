//! Window-independent owner for the repository's cloud computer. Electron's
//! main/index.ts:2975–2978,6173–6289 splits turn admission from an explicit paid
//! setup press. Turning this service off does not start, inspect, or create anything.
//!
//! On quit Electron bounds its shutdown flush (main/index.ts:11514–11544),
//! does not delete or stop a Codespace, and reconciles working turns at the next
//! start (6179). Here close cancels sign-in/dispatch and skips waiting requests;
//! an admitted mutation already on the wire can finish and save its local receipt,
//! not be reissued. The caller can poll active() without blocking. Wait for local
//! ledger/receipt writes within the app's bounded quit budget, not a long remote
//! call. An interrupted create leaves the pre-create pending receipt; a working
//! turn remains for the startup sweep. No closing path sends stop or remove.
//! A bounded gh/git call already running is not interrupted by close itself;
//! if the application process exits before its runner returns, it cannot promise
//! that the child exited with it. Normal runner cleanup applies while Locust lives.

use crate::cloud_computer::{
    CloudComputerHost, CommandAnswer, GhRequest, GitRequest, SignInIo,
    runner::{LocalSignIn, run_gh, run_git},
};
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

use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, Ordering},
};

pub const OFF_REASON: &str = "Cloud computers are not on in this version of Locust.";
const CLOSED: &str = "Locust is closing. That cloud request was not started.";
const CONSENT: &str = "Confirm Set up before Locust starts a cloud computer that may cost money.";
const MISSING_GH: &str =
    "GitHub CLI (gh) is not installed. Install it before using a cloud computer.";

pub struct CloudServicePaths {
    pub receipt_file: PathBuf,
    pub electron_turns: PathBuf,
    pub native_turns: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupConsent {
    NotGranted,
    Confirmed,
}

/// A projected view of the admitted turn: it contains no credentials.
#[derive(Clone, PartialEq, Eq)]
pub struct Dispatch {
    pub mission_id: String,
    pub folder: PathBuf,
    pub runtime: String,
    pub version: Option<String>,
    pub model: Option<String>,
    pub prompt: String,
    pub follows: Option<String>,
    pub side: bool,
}

/// Admission/ledger lives in the caller. The spawn callbacks run the remote
/// turn to completion with the existing guarded provider, or return false if
/// interrupted; they must close owned transports when cancellation is set.
pub trait DispatchRuntime: Send + Sync {
    fn record_mission(&self, prompt: &str);
    fn brief_hint(&self, own_folder: Option<&str>);
    fn claude(
        &self,
        host: &CloudComputerHost<'_>,
        target: &CloudTarget,
        call: CloudSpawnCall,
        cancelled: &dyn Fn() -> bool,
    ) -> bool;
    fn codex(
        &self,
        host: &CloudComputerHost<'_>,
        target: &CloudTarget,
        bin: &str,
        args: &[String],
        cancelled: &dyn Fn() -> bool,
    ) -> bool;
    fn opencode(
        &self,
        host: &CloudComputerHost<'_>,
        target: &CloudTarget,
        args: &[String],
        cancelled: &dyn Fn() -> bool,
    ) -> bool;
}

#[derive(Default)]
pub struct CloudServiceHooks {
    pub changed: Option<Arc<dyn Fn(&PublicCloudTurn) + Send + Sync>>,
    pub open_sign_in: Option<Arc<dyn Fn(&str) -> Result<(), ()> + Send + Sync>>,
    pub dispatch: Option<Arc<dyn DispatchRuntime>>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Request {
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

#[derive(Clone)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
}

struct Local;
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
}

struct Job {
    answer: Mutex<Option<Result<Reply, CloudComputerError>>>,
    progress: Mutex<Option<Progress>>,
    cancelled: AtomicBool,
}

/// Shared completion: polling either joined ticket sees the same answer.
/// Cancel is shared too, like Electron's one sign-in Stop controller.
#[derive(Clone)]
pub struct Ticket(Arc<Job>);
impl Ticket {
    pub fn poll(&self) -> Option<Result<Reply, CloudComputerError>> {
        self.0.answer.try_lock().ok()?.clone()
    }

    pub fn progress(&self) -> Option<Progress> {
        *self.0.progress.try_lock().ok()?
    }

    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Release);
    }

    pub fn joins(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

struct Inner {
    paths: CloudServicePaths,
    hooks: CloudServiceHooks,
    ports: Arc<dyn Ports>,
    jobs: Mutex<Vec<(Request, Weak<Job>)>>,
    closed: AtomicBool,
    // Workers share one readiness cache and a single store writer; serialize
    // side-effecting operations so different requests cannot race on one task.
    memory: Arc<CloudTurnMemory>,
    mutation: Mutex<()>,
}

pub struct CloudService(Option<Arc<Inner>>);

impl CloudService {
    pub fn new(paths: CloudServicePaths, hooks: CloudServiceHooks) -> Self {
        Self::with_ports(
            std::env::var_os("LOCUST_NATIVE_CLOUD").is_some_and(|value| value == "1"),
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
                mutation: Mutex::new(()),
            })
        }))
    }

    /// Schedule Electron's startup reconciliation (main/index.ts:6179).
    /// The window owner calls this once, after constructing the service.
    pub fn startup(&self) -> Result<Ticket, String> {
        self.request(Request::Startup)
    }

    pub fn request(&self, request: Request) -> Result<Ticket, String> {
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
                .is_some_and(|j| j.answer.lock().unwrap_or_else(|e| e.into_inner()).is_none())
        });
        for (prior, job) in &*jobs {
            if joins(prior, &request)
                && let Some(job) = job.upgrade()
            {
                return Ok(Ticket(job));
            }
        }
        if jobs.len() >= 32 {
            return Err("Too many cloud requests are already waiting.".into());
        }
        let job = Arc::new(Job {
            answer: Mutex::new(None),
            progress: Mutex::new(None),
            cancelled: AtomicBool::new(false),
        });
        let run = Arc::clone(inner);
        let working = Arc::clone(&job);
        jobs.push((request.clone(), Arc::downgrade(&job)));
        std::thread::Builder::new()
            .name("locust-cloud".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run.run(request, &working)
                }))
                .unwrap_or_else(|_| Err(other("The cloud worker stopped before it finished.")));
                *working.answer.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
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
        for (_, job) in &*jobs {
            if let Some(job) = job.upgrade() {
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
                        j.answer.lock().unwrap_or_else(|e| e.into_inner()).is_none()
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
    fn run(&self, request: Request, job: &Job) -> Result<Reply, CloudComputerError> {
        let cancelled =
            || self.closed.load(Ordering::Acquire) || job.cancelled.load(Ordering::Acquire);
        if cancelled() {
            return Err(other(CLOSED));
        }
        if matches!(request, Request::Dispatch(_)) && self.hooks.dispatch.is_none() {
            return Err(other("Cloud runtime dispatch is not attached."));
        }
        // Startup is an explicit entry for the future app owner. Read the local
        // ledger first without discovering gh just to find there is no recovery.
        if matches!(request, Request::Startup)
            && !crate::cloud_turns::has_working_turns(&self.paths.native_turns)
        {
            return Ok(Reply::Done);
        }
        let progress =
            |stage| *job.progress.lock().unwrap_or_else(|e| e.into_inner()) = Some(stage);
        let _mutation = (!matches!(
            request,
            Request::Of(_)
                | Request::Dispatch(_)
                | Request::Turns(_)
                | Request::ForFolder(_)
                | Request::Computers
                | Request::Patch(_)
        ))
        .then(|| self.mutation.lock().unwrap_or_else(|e| e.into_inner()));
        if cancelled() {
            return Err(other(CLOSED));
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
        // Reading attribution needs no gh binary and must not import receipts.
        let local = matches!(request, Request::Of(_) | Request::Turns(_));
        let gh_exe = if local {
            PathBuf::new()
        } else {
            self.ports.gh_path().ok_or_else(|| other(MISSING_GH))?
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
                return CommandAnswer {
                    code: 1,
                    stdout: vec![],
                    stderr: vec![],
                };
            }
            self.ports.gh(&gh_exe, req)
        };
        let host = if local {
            CloudComputerHost::new(&gh, &git, [])
        } else {
            CloudComputerHost::open_receipts(
                &gh,
                &git,
                &self.paths.receipt_file,
                &self.paths.electron_turns,
            )
            .map_err(other)?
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
                turns.settle_leftover_until(&cancelled);
                Ok(Reply::Done)
            }
            Request::Computers => turns
                .computers(CloudComputerHost::list)
                .map(Reply::Computers),
            Request::ForFolder(folder) => turns.for_folder(&folder).map(Reply::Folder),
            Request::Of(id) => Ok(Reply::Of(turns.of(&id))),
            Request::Turns(ids) => Ok(Reply::Turns(turns.turns(&strs(&ids)))),
            Request::Patch(id) => Ok(Reply::Patch(turns.patch(&id))),
            Request::Apply(id) => Ok(Reply::TurnAction(turns.apply(&id))),
            Request::Discard(id) => Ok(Reply::TurnAction(turns.discard(&id))),
            Request::PullRequest {
                mission_id,
                message,
            } => Ok(Reply::PullRequest(
                turns.pull_request(&mission_id, &message),
            )),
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
                turns.settled(&id);
                Ok(Reply::Done)
            }
            Request::Dispatch(input) => {
                let runtime = self
                    .hooks
                    .dispatch
                    .as_ref()
                    .ok_or_else(|| other("Cloud runtime dispatch is not attached."))?;
                let adapter = ServiceDispatch {
                    host: &host,
                    turns: &turns,
                    runtime: runtime.as_ref(),
                    cancelled: &cancelled,
                    mutation: &self.mutation,
                    ended: std::cell::Cell::new(false),
                };
                let result = dispatch_cloud_turn(
                    CloudDispatchInput {
                        mission_id: &input.mission_id,
                        folder: &input.folder,
                        runtime: &input.runtime,
                        cli_version: input.version.as_deref(),
                        model: input.model.as_deref(),
                        prompt: &input.prompt,
                        follows: input.follows.as_deref(),
                        side: input.side,
                        set_up: false,
                    },
                    &adapter,
                    &mut |phase| progress(Progress::Prepare(phase)),
                );
                if result.is_ok() && !adapter.ended.get() {
                    return Err(other(
                        "The cloud turn did not finish here. Locust will read its changes next time.",
                    ));
                }
                Ok(Reply::Dispatch(result))
            }
            Request::Setup {
                folder,
                version,
                agent,
                consent: _,
            } => turns
                .set_up(
                    CloudComputerSetupInput {
                        folder: &folder,
                        open_code_version: version.as_deref(),
                        agent: agent.map(|a| (a, version.as_deref())),
                        open: &mut open,
                        step: &mut |step, waiting| progress(Progress::Setup(step, waiting)),
                        cancelled: &cancelled,
                    },
                    open_sign_in,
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

fn strs(values: &[String]) -> Vec<&str> {
    values.iter().map(String::as_str).collect()
}

fn prepare_without_purchase(
    turns: &CloudTurns<'_, CloudComputerHost<'_>>,
    req: CloudPrepareRequest,
    say: &mut dyn FnMut(CloudStartPhase),
) -> CloudPrepared {
    turns.prepare(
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
    )
}

struct ServiceDispatch<'a, 'host> {
    host: &'a CloudComputerHost<'host>,
    turns: &'a CloudTurns<'a, CloudComputerHost<'host>>,
    runtime: &'a dyn DispatchRuntime,
    cancelled: &'a dyn Fn() -> bool,
    ended: std::cell::Cell<bool>,
    mutation: &'a Mutex<()>,
}

impl CloudTurnHooks for ServiceDispatch<'_, '_> {
    fn prepare(
        &self,
        req: CloudPrepareRequest,
        say: &mut dyn FnMut(CloudStartPhase),
    ) -> CloudPrepared {
        let _step = self.mutation.lock().unwrap_or_else(|e| e.into_inner());
        if (self.cancelled)() {
            return CloudPrepared::Err {
                message: CLOSED.into(),
                setup: None,
                sign_in: None,
            };
        }
        prepare_without_purchase(self.turns, req, say)
    }
    fn carry(&self, id: &str, folder: &Path, files: &[String]) {
        let _step = self.mutation.lock().unwrap_or_else(|e| e.into_inner());
        if !(self.cancelled)() {
            self.turns.carry(id, folder, &strs(files))
        }
    }
    fn settled(&self, id: &str) {
        if self.ended.get() {
            let _step = self.mutation.lock().unwrap_or_else(|e| e.into_inner());
            self.turns.settled(id)
        }
    }
    fn record_mission(&self, prompt: &str) {
        if !(self.cancelled)() {
            self.runtime.record_mission(prompt)
        }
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
            .set(self.runtime.claude(self.host, target, call, self.cancelled));
    }
    fn spawn_cloud_codex(&self, target: &CloudTarget, bin: &str, args: &[String]) {
        if (self.cancelled)() {
            return;
        }
        self.ended.set(
            self.runtime
                .codex(self.host, target, bin, args, self.cancelled),
        );
    }
    fn spawn_cloud_opencode(&self, target: &CloudTarget, args: &[String]) {
        if (self.cancelled)() {
            return;
        }
        self.ended.set(
            self.runtime
                .opencode(self.host, target, args, self.cancelled),
        );
    }
}

#[cfg(test)]
#[path = "cloud_service/live_tests.rs"]
mod live_tests;

#[cfg(test)]
#[path = "cloud_service_tests.rs"]
mod safety_tests;
