//! Version-split OpenCode runtime: V2 ACP; V1 authenticated loopback HTTP/SSE.
use super::{
    Event, Runtime, Turn,
    acp::{Acp, Profile},
    acp_events::AcpNormalizer,
    process::copy_command,
};
use crate::{approval::Mode, store::Store};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
fn err(s: impl ToString) -> io::Error {
    io::Error::other(s.to_string())
}
/// discovery.ts:openCodeUsesAcp — only major 2 uses ACP; V1 keeps serve; any other major is refused.
pub fn version_major(version: &str) -> Option<u32> {
    let s = version.trim();
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let major: String = s[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    major.parse().ok()
}
pub fn version_uses_acp(version: &str) -> bool {
    version_major(version) == Some(2)
}

/// Whether the installed `opencode` binary on this computer is OpenCode 2 (ACP).
pub fn is_installed_v2() -> bool {
    super::discovery::find_named("opencode")
        .ok()
        .and_then(|path| super::version::probe(&path, "OpenCode").ok())
        .is_some_and(|v| version_uses_acp(&v))
}

pub fn command(folder: &std::path::Path, mode: Mode, store: &Store) -> io::Result<Command> {
    command_with_seal(folder, mode, store, false)
}

pub fn command_with_seal(
    folder: &std::path::Path,
    mode: Mode,
    store: &Store,
    sealed: bool,
) -> io::Result<Command> {
    let path = super::discovery::find_named("opencode")?;
    let output = super::version::probe(&path, "OpenCode")?;
    command_for_version(path, output.trim(), folder, mode, store, sealed)
}

pub fn command_for_version(
    path: std::path::PathBuf,
    version: &str,
    folder: &std::path::Path,
    mode: Mode,
    store: &Store,
    sealed: bool,
) -> io::Result<Command> {
    let version = version.trim();
    let major =
        version_major(version).ok_or_else(|| err("OpenCode's version could not be identified"))?;
    let v2 = match major {
        1 => false,
        2 => true,
        _ => {
            return Err(err(format!(
                "OpenCode {version} is not supported. Locust runs OpenCode 1 through its local server and OpenCode 2 through ACP."
            )));
        }
    };
    let mut c = Command::new(path);
    if v2 {
        c.arg("acp");
    } else {
        c.args(["serve", "--port", "0", "--hostname", "127.0.0.1"]);
    }
    c.current_dir(folder);
    super::opencode_config::configure_with_seal(&mut c, mode, store, v2, sealed)?;
    c.env(
        "LOCUST_NATIVE_OPENCODE_PROTOCOL",
        if v2 { "acp" } else { "serve" },
    );
    let parsed_version = super::version::parse(version)
        .map(|v| v.version)
        .unwrap_or_else(|| version.to_owned());
    c.env("LOCUST_NATIVE_OPENCODE_VERSION", parsed_version);
    Ok(c)
}
enum Driver {
    Acp(Box<Acp>),
    Serve(Box<super::opencode_serve::Serve>),
}
pub struct OpenCode {
    command: Command,
    driver: Option<Driver>,
    queued: VecDeque<Event>,
    cancel: Arc<AtomicBool>,
    v2: bool,
    started: bool,
    fork: bool,
    /// One of OpenCode's own commands the person typed: sent by name to its server (0.427).
    slash: Option<String>,
    /// A Plan turn's brief told to plan (round 32, Colin's ask 50): OpenCode 2 runs Locust's own agent over ACP, not
    /// OpenCode's plan agent, so it is still told.
    plan_fallback: Option<String>,
    /// Messages for the next prompt that came before one was admitted (opencode-acp-run.ts:282-284, `queued`).
    steering: Vec<String>,
    #[cfg(test)]
    begin_check: Option<Duration>,
    #[cfg(test)]
    cancel_grace: Option<Duration>,
    #[cfg(test)]
    startup_budget: Option<Duration>,
    #[cfg(test)]
    recovery_budget: Option<Duration>,
}
/// Whether this OpenCode command runs OpenCode 2 over ACP (its `acp` argument, or the tests' protocol switch).
pub fn uses_acp(c: &Command) -> bool {
    c.get_envs()
        .find(|(k, _)| *k == "LOCUST_NATIVE_OPENCODE_PROTOCOL")
        .and_then(|(_, v)| v)
        .map(|s| s == "acp")
        .unwrap_or_else(|| c.get_args().any(|a| a == "acp"))
}

impl OpenCode {
    pub fn spawn(c: &mut Command) -> io::Result<Self> {
        let v2 = uses_acp(c);
        c.env_remove("LOCUST_NATIVE_OPENCODE_PROTOCOL");
        c.env_remove("LOCUST_NATIVE_OPENCODE_VERSION");
        // V2's config is written last, from everything the run added to it in V1's shape (opencode-2-launch.ts).
        if v2 {
            super::opencode_config::finish_v2(c);
        } else {
            super::opencode_config::rewrite_config(c, super::opencode_config::plan_agent_as_run);
        }
        Ok(Self {
            command: copy_command(c),
            driver: None,
            queued: VecDeque::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            v2,
            started: false,
            fork: false,
            slash: None,
            plan_fallback: None,
            steering: Vec::new(),
            #[cfg(test)]
            begin_check: None,
            #[cfg(test)]
            cancel_grace: None,
            #[cfg(test)]
            startup_budget: None,
            #[cfg(test)]
            recovery_budget: None,
        })
    }
    pub fn with_fork(mut self, fork: bool) -> Self {
        self.fork = fork;
        self
    }
    pub fn with_command(mut self, name: Option<String>) -> Self {
        self.slash = name;
        self
    }
    /// What a Plan turn is told when it runs over OpenCode 2's ACP, which has no plan agent of OpenCode's to run it.
    pub fn with_plan_fallback(mut self, told: Option<String>) -> Self {
        self.plan_fallback = told;
        self
    }
    pub fn with_cancel(mut self, cancel: Arc<AtomicBool>) -> Self {
        self.cancel = cancel;
        self
    }
    #[cfg(test)]
    pub fn with_begin_check(mut self, d: Duration) -> Self {
        self.begin_check = Some(d);
        self
    }
    #[cfg(test)]
    pub fn with_cancel_grace(mut self, d: Duration) -> Self {
        self.cancel_grace = Some(d);
        self
    }
    /// OpenCode 2's whole ACP startup budget, 60 s in the app (opencode-acp-run.ts `startupBudget`).
    #[cfg(test)]
    pub fn with_startup_budget(mut self, d: Duration) -> Self {
        self.startup_budget = Some(d);
        self
    }
    /// OpenCode 1's budget for a closed stream's session, 300 s in the app (opencode-serve-run.ts `streamCloseTimeoutMs`).
    #[cfg(test)]
    pub fn with_recovery_budget(mut self, d: Duration) -> Self {
        self.recovery_budget = Some(d);
        self
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || crate::run_cli::interrupted()
    }
    fn failure(&mut self, message: &str, code: &str, attempts: usize, stage: &str) {
        let mut normal = AcpNormalizer::default();
        normal.started_at = crate::ledger_write::now();
        // A run the person stopped is cancelled, not failed: Electron settles no failure for it
        // (opencode-acp-run.ts `finish`: `code === undefined || cancelled ? undefined`).
        if !self.cancelled() {
            self.queued.push_back(normal.event("adapter.diagnostic",json!({"level":"error","code":format!("opencode.{code}"),"message":super::events::text(message,16384),"terminal":false,"stage":stage,"attempts":attempts})));
        }
        self.queued
            .extend(normal.finish("", Value::Null, self.cancelled(), Some(message), false));
        if code=="termination-unconfirmed" && let Some(end)=self.queued.back_mut(){
            end.payload["process"]["terminationUnconfirmed"]=json!(true);
        }
        // opencode-acp-run.ts:139: a run that overflowed says so in its completion, whatever its words.
        if code == "output-limit"
            && let Some(last) = self.queued.back_mut()
            && last.kind == "run.failed"
        {
            last.payload["process"]["outputLimitExceeded"] = json!(true);
        }
    }
}
/// opencode-acp-run.ts:259, the `output-limit` failure's words with `who` as OpenCode.
const OUTPUT_LIMIT: &str = "OpenCode sent output faster than Locust could record it. The run was stopped and was not retried.";
impl Runtime for OpenCode {
    /// Over ACP a message goes as the turn's next prompt (codex-mission.ts:3263, `steer = acp.steer`); `serve` takes none.
    fn can_steer(&self) -> bool {
        self.v2
    }
    /// opencode-acp-run.ts:281-285: refused once the run settled, was stopped or for empty words; passed to the ACP run
    /// once its prompt is admitted, and kept until then.
    fn steer(&mut self, text: &str) -> bool {
        if !self.v2 || self.cancelled() || text.trim().is_empty() {
            return false;
        }
        match self.driver.as_mut() {
            Some(Driver::Acp(rt)) => rt.steer(text),
            Some(Driver::Serve(_)) => false,
            // A start that ended without admitting a prompt settled the run.
            None if self.started => false,
            None => {
                self.steering.push(text.to_owned());
                true
            }
        }
    }
    fn start(&mut self, t: &Turn) -> io::Result<()> {
        if self.started {
            return Err(err("OpenCode turn already started"));
        }
        self.started = true;
        // OpenCode 2 over ACP has no command call: the words go as typed, `/name` first.
        let typed;
        let t = match (&self.slash, self.v2) {
            (Some(name), true) => {
                typed = Turn {
                    prompt: format!("/{name} {}", t.prompt).trim().to_owned(),
                    folder: t.folder.clone(),
                    model: t.model.clone(),
                    effort: t.effort.clone(),
                    resume: t.resume.clone(),
                    mode: t.mode,
                    approvals: t.approvals.clone(),
                    mission_id: t.mission_id.clone(),
                    run_id: t.run_id.clone(),
                };
                &typed
            }
            (None, true) if t.mode == Mode::Plan && self.plan_fallback.is_some() => {
                typed = Turn {
                    prompt: self.plan_fallback.clone().unwrap_or_default(),
                    folder: t.folder.clone(),
                    model: t.model.clone(),
                    effort: t.effort.clone(),
                    resume: t.resume.clone(),
                    mode: t.mode,
                    approvals: t.approvals.clone(),
                    mission_id: t.mission_id.clone(),
                    run_id: t.run_id.clone(),
                };
                &typed
            }
            _ => t,
        };
        if self.cancelled() {
            self.failure(
                "OpenCode was stopped before startup.",
                "cancelled",
                0,
                "startup",
            );
            return Ok(());
        }
        if !self.v2 {
            let mut serve =
                super::opencode_serve::Serve::new(copy_command(&self.command), self.cancel.clone())
                    .with_fork(self.fork)
                    .with_command(self.slash.clone());
            #[cfg(test)]
            if let Some(d) = self.begin_check {
                serve = serve.with_begin_check(d);
            }
            #[cfg(test)]
            if let Some(d) = self.recovery_budget {
                serve = serve.with_recovery_budget(d);
            }
            serve.start(t)?;
            self.driver = Some(Driver::Serve(Box::new(serve)));
            return Ok(());
        }
        let budget = Duration::from_secs(60);
        #[cfg(test)]
        let budget = self.startup_budget.unwrap_or(budget);
        let deadline = Instant::now() + budget;
        let mut attempts = 0;
        loop {
            if self.cancelled() {
                self.failure(
                    "OpenCode was stopped during startup.",
                    "cancelled",
                    attempts,
                    "startup",
                );
                break;
            }
            attempts += 1;
            let mut rt = match Acp::spawn(&mut copy_command(&self.command)) {
                Ok(rt) => {
                    let rt = rt.with_cancel(self.cancel.clone());
                    #[cfg(test)]
                    let rt = match self.cancel_grace {
                        Some(grace) => rt.with_cancel_grace(grace),
                        None => rt,
                    };
                    rt
                }
                Err(error) => {
                    self.failure("OpenCode's ACP process could not start. Check its installed command; no prompt was sent.","process-start-failed",attempts,"startup");
                    if super::process::startup_exit_unconfirmed(&error)
                        && let Some(end)=self.queued.back_mut(){end.payload["process"]["terminationUnconfirmed"]=json!(true);}
                    break;
                }
            };
            let mut required = vec![("mode".into(), "locust".into())];
            if let Some(model) = t.model.as_ref().filter(|m| m.as_str() != "account-default") {
                required.push(("model".into(), model.clone()));
            }
            if let Some(e) = &t.effort {
                required.push(("effort".into(), e.clone()));
            }
            rt.set_profile(Profile {
                runtime: "opencode".into(),
                required,
                strict: true,
                deadline: Some(deadline),
                named: true,
                host_permissions: true,
                ..Default::default()
            });
            match rt.startup(t) {
                Ok(()) => {
                    // The prompt is admitted: what was queued before it goes as the next prompt (opencode-acp-run.ts:192-195,
                    // `flushSteering`).
                    for text in std::mem::take(&mut self.steering) {
                        rt.steer(&text);
                    }
                    self.driver = Some(Driver::Acp(Box::new(rt)));
                    break;
                }
                Err(e) => {
                    let admitted = rt.admitted();
                    let transport = matches!(
                        e.kind(),
                        io::ErrorKind::ConnectionAborted | io::ErrorKind::BrokenPipe
                    );
                    let confirmed = rt.confirm_exit(Duration::from_secs(1));
                    if !confirmed {
                        self.failure("OpenCode's ACP process did not confirm that it exited after being stopped. No replacement process was started.","termination-unconfirmed",attempts,if admitted{"prompt"}else{"startup"});
                        break;
                    }
                    if !admitted
                        && transport
                        && attempts <= 2
                        && !self.cancelled()
                        && Instant::now() < deadline
                    {
                        let until = (Instant::now()
                            + Duration::from_millis(250 * 2u64.pow(attempts as u32 - 1)))
                        .min(deadline);
                        while Instant::now() < until && !self.cancelled() {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        if Instant::now() < deadline {
                            continue;
                        }
                    }
                    if e.to_string() == super::acp::OVERFLOW_MESSAGE {
                        // Its stage outrun before the prompt: not retried, in OpenCode's words (opencode-acp-run.ts:259).
                        self.failure(OUTPUT_LIMIT, "output-limit", attempts, if admitted { "prompt" } else { "startup" });
                        break;
                    }
                    let code = if Instant::now() >= deadline {
                        "startup-timeout"
                    } else if e.to_string().contains("overflow")
                        || e.to_string().contains("exceeds 8 MiB")
                    {
                        "output-limit"
                    } else if transport {
                        "transport-closed"
                    } else {
                        "agent-error"
                    };
                    self.failure(
                        &e.to_string(),
                        code,
                        attempts,
                        if admitted { "prompt" } else { "startup" },
                    );
                    break;
                }
            }
        }
        Ok(())
    }
    fn next_event(&mut self) -> io::Result<Option<Event>> {
        if let Some(e) = self.queued.pop_front() {
            return Ok(Some(e));
        }
        match self.driver.as_mut() {
            Some(Driver::Acp(rt)) => {
                let mut e = rt.next_event()?;
                if e.as_ref().is_some_and(|e| {
                    matches!(
                        e.kind.as_str(),
                        "run.completed" | "run.failed" | "run.cancelled"
                    )
                }) && let Some(e) = &mut e
                {
                    if rt.confirm_exit(Duration::from_secs(1)){
                        e.payload["process"]["terminationUnconfirmed"]=json!(false);
                    } else {
                        e.kind = "run.failed".into();
                        e.payload["kind"] = json!("process-failed");
                        e.payload["message"] = json!(
                            "OpenCode's ACP process did not confirm its exit. No prompt was resent."
                        );
                        e.payload["runtimeTerminal"] = json!("missing");
                        e.payload["process"]["terminationUnconfirmed"] = json!(true);
                    }
                }
                // A run its own output outran is not retried, said in OpenCode's words (opencode-acp-run.ts:259).
                if let Some(e) = &mut e
                    && e.kind == "run.failed"
                    && e.payload["process"]["outputLimitExceeded"] == true
                {
                    e.payload["message"] = json!(OUTPUT_LIMIT);
                }
                Ok(e)
            }
            Some(Driver::Serve(rt)) => rt.next_event(),
            None => Ok(None),
        }
    }
    fn stop(&mut self) -> io::Result<()> {
        self.cancel.store(true, Ordering::Relaxed);
        match self.driver.as_mut() {
            Some(Driver::Acp(rt)) => rt.stop(),
            Some(Driver::Serve(rt)) => rt.stop(),
            None => Ok(()),
        }
    }
}
#[cfg(test)]
#[path = "opencode_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "opencode_2_acp_tests.rs"]
mod opencode_2_acp_tests;

#[cfg(test)]
#[path = "opencode_busy_storage_tests.rs"]
mod opencode_busy_storage_tests;

#[cfg(test)]
#[path = "opencode_acp_profile_tests.rs"]
mod opencode_acp_profile_tests;

#[cfg(test)]
#[path = "opencode_stream_closed_tests.rs"]
mod opencode_stream_closed_tests;

// Spawns executable #!/usr/bin/env python3 stand-in scripts and checks /proc.
#[cfg(all(test, unix))]
#[path = "opencode_serve_run_case_tests.rs"]
mod opencode_serve_run_case_tests;
