//! GitHub Copilot CLI json driver. Ports createCopilotPromptCommand + process-runner stdin:none.
use super::process::Control;
use super::{Event, Runtime, Turn, copilot_events::CopilotNormalizer};
use crate::approval::Mode;
use std::{
    collections::VecDeque,
    io::{self, BufReader},
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

const MAX_LINE: u64 = 8 * 1024 * 1024;
/// The reader's words when a line or the queue is more than Locust takes in: the run was stopped by Locust, which the
/// run's end says.
const LINE_TOO_LONG: &str = "Copilot stream-json line exceeds 8 MiB";
const OVERFLOW: &str = "Copilot notification queue overflow (2048 records); terminating run";
pub const EXCLUDED_TOOLS: &str = "--excluded-tools=session_store_sql";

pub struct PrintCopilot {
    child: super::process::OwnedChild,
    control: Arc<Control>,
    /// Each line the CLI printed, as text: the normalizer reads it, and says so when it cannot (copilot-events.ts).
    lines: Receiver<io::Result<String>>,
    stderr_buf: Arc<Mutex<String>>,
    /// Disconnects once stderr has been read to its end.
    stderr_read: Receiver<()>,
    normal: CopilotNormalizer,
    queued: VecDeque<Event>,
    stopping: Option<Instant>,
    cancel: Option<Arc<AtomicBool>>,
    exited: bool,
    exit_code: Option<i32>,
}

fn err(message: impl ToString) -> io::Error {
    io::Error::other(message.to_string())
}

pub fn sandbox_for(mode: Mode) -> &'static str {
    match mode {
        Mode::Auto => "full-access",
        Mode::AcceptEdits | Mode::ApproveEach => "workspace-write",
        Mode::Ask | Mode::Plan => "read-only",
    }
}

/// The MCP servers in the person's own Copilot settings (`~/.copilot/mcp-config.json`), by name, in the file's order
/// (runtime-setup.ts `copilotMcpServerNames`). None when the file is absent or does not read as settings.
pub fn mcp_server_names(home: &Path) -> Vec<String> {
    std::fs::read_to_string(home.join(".copilot").join("mcp-config.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|v| v.get("mcpServers").and_then(|s| s.as_object()).map(|o| o.keys().cloned().collect()))
        .unwrap_or_default()
}

/// NONE OF THE PERSON'S OWN MCP SERVERS in Ask and Plan (commands.ts, 0.824): `--allow-all-tools` allows every tool
/// the deny does not name, an MCP server's among them, so each server in the person's Copilot settings is left off
/// with Copilot's own `--disable-mcp-server`. Nothing in Edit or Auto.
pub fn mcp_off_args(mode: Mode, servers: &[String]) -> Vec<String> {
    if sandbox_for(mode) != "read-only" {
        return Vec::new();
    }
    servers.iter().filter(|s| !s.trim().is_empty()).flat_map(|s| ["--disable-mcp-server".to_string(), s.clone()]).collect()
}

/// createCopilotPromptCommand argv after the executable.
pub fn prompt_args(
    prompt: &str,
    mode: Mode,
    model: Option<&str>,
    effort: Option<&str>,
    resume: Option<&str>,
    session_id: Option<&str>,
    references: &[&str],
    skills: Option<&str>,
) -> Vec<String> {
    let sandbox = sandbox_for(mode);
    let mut args = vec![
        "-p".into(),
        prompt.into(),
        "--output-format".into(),
        "json".into(),
        "--allow-all-tools".into(),
        "--no-color".into(),
        EXCLUDED_TOOLS.into(),
    ];
    if sandbox == "read-only" {
        args.push("--deny-tool=write,shell".into());
        // Reference folders, read only: an extra root would also be writable outside Ask (commands.ts).
        for folder in references {
            args.extend(["--add-dir".into(), (*folder).into()]);
        }
    }
    if sandbox == "full-access" {
        args.push("--allow-all-paths".into());
    }
    if let Some(model) = model.map(str::trim).filter(|m| !m.is_empty()) {
        args.push("--model".into());
        args.push(model.into());
    }
    if let Some(effort) = effort.map(str::trim).filter(|e| !e.is_empty()) {
        args.push("--effort".into());
        args.push(effort.into());
    }
    if let Some(resume) = resume.map(str::trim).filter(|s| !s.is_empty()) {
        args.push(format!("--resume={resume}"));
    } else if let Some(session) = session_id.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--session-id".into());
        args.push(session.into());
    }
    // The run's skills, as a plugin folder (run-skills.ts `.plugin`), before the guard's.
    if let Some(dir) = skills {
        args.extend(["--plugin-dir".into(), dir.into()]);
    }
    args
}

/// Copilot over ACP, to ask (createCopilotAcpCommand): `--acp` and nothing that stops it asking -- no
/// `--allow-all-tools`, no prompt and no session on the argv; the model and effort chosen ride along.
pub fn acp_args(model: Option<&str>, effort: Option<&str>, skills: Option<&str>) -> Vec<String> {
    let mut args = vec!["--acp".to_owned(), EXCLUDED_TOOLS.to_owned()];
    if let Some(m) = model {
        args.extend(["--model".into(), m.into()]);
    }
    if let Some(e) = effort {
        args.extend(["--effort".into(), e.into()]);
    }
    if let Some(dir) = skills {
        args.extend(["--plugin-dir".into(), dir.into()]);
    }
    args
}

/// Where `command` finds the CLI. A test hands in a fake path on its own thread, so the command the engine builds can be
/// read without touching PATH, which every other test reads.
fn launcher() -> io::Result<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(fake) = FAKE_LAUNCHER.with(|f| f.borrow().clone()) {
        return Ok(fake);
    }
    super::discovery::find_named("copilot")
}

#[cfg(test)]
thread_local! {
    pub(crate) static FAKE_LAUNCHER: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
    /// Only the worker building this fixture command sees its synthetic HOME.
    pub(crate) static FAKE_MCP_HOME: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn mcp_home() -> Option<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(home) = FAKE_MCP_HOME.with(|f| f.borrow().clone()) {
        return Some(home);
    }
    crate::home_folder::path()
}

pub fn command(
    folder: &Path,
    prompt: &str,
    mode: Mode,
    model: Option<&str>,
    effort: Option<&str>,
    resume: Option<&str>,
    session_id: Option<&str>,
    references: &[&str],
    skills: Option<&str>,
) -> io::Result<Command> {
    let mut c = Command::new(launcher()?);
    if mode == Mode::ApproveEach {
        let args = acp_args(model, effort, skills);
        super::safety::assert_safe_runtime_command("copilot", &args, Some(sandbox_for(mode))).map_err(err)?;
        c.args(args);
    } else {
        if prompt.trim().is_empty() {
            return Err(err("Prompt must be nonempty"));
        }
        let args = prompt_args(prompt, mode, model, effort, resume, session_id, references, skills);
        super::safety::assert_safe_runtime_command("copilot", &args, Some(sandbox_for(mode))).map_err(err)?;
        c.args(args);
        // The person's settings are read only for a run that leaves their servers off (codex-mission.ts:2530-2532).
        if sandbox_for(mode) == "read-only" && let Some(home) = mcp_home() {
            c.args(mcp_off_args(mode, &mcp_server_names(&home)));
        }
    }
    c.current_dir(folder);
    Ok(c)
}

impl PrintCopilot {
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        let mut child = super::process::spawn_runtime(command, Stdio::null(), Stdio::piped())?;
        let control = Arc::new(Control::default());
        control.watch(&child);
        // Capture stderr for policy/model refusals.
        // Successful spawn configured stderr and no previous take occurs.
        let (stderr_buf, stderr_read) =
            super::process::stderr_prefix(child.stderr.take().expect("configured stderr pipe"));
        let output = child
            .stdout
            .take()
            // Invariant: spawn configured this pipe and it has not been taken.
            .expect("spawn configured this pipe and it has not been taken");
        let (tx, lines) = mpsc::sync_channel(super::records::MAX_QUEUED_RECORDS);
        let reader_control = control.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                let result = super::process::read_line(&mut reader, &mut line);
                match result {
                    Ok(0) => break,
                    Ok(_) if line.len() as u64 > MAX_LINE => {
                        let _ = tx.try_send(Err(err(LINE_TOO_LONG)));
                        break;
                    }
                    Ok(_) => {
                        let trimmed = if line.last() == Some(&b'\n') {
                            &line[..line.len() - 1]
                        } else {
                            &line[..]
                        };
                        let trimmed = if trimmed.last() == Some(&b'\r') {
                            &trimmed[..trimmed.len() - 1]
                        } else {
                            trimmed
                        };
                        if trimmed.is_empty() {
                            continue;
                        }
                        // A line that is not a record is the normalizer's to report; the run goes on.
                        match tx.try_send(Ok(String::from_utf8_lossy(trimmed).into_owned())) {
                            Ok(()) => {}
                            Err(mpsc::TrySendError::Full(_)) => {
                                reader_control.fail(OVERFLOW);
                                break;
                            }
                            Err(mpsc::TrySendError::Disconnected(_)) => break,
                        }
                    }
                    Err(e) => {
                        let _ = tx.try_send(Err(e));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            child,
            control,
            lines,
            stderr_buf,
            stderr_read,
            normal: CopilotNormalizer::default(),
            queued: VecDeque::new(),
            stopping: None,
            cancel: None,
            exited: false,
            exit_code: None,
        })
    }

    pub fn with_cancel(mut self, flag: Arc<AtomicBool>) -> Self {
        self.cancel = Some(flag);
        self
    }
    fn cancelled(&self) -> bool {
        crate::run_cli::interrupted()
            || self
                .cancel
                .as_ref()
                .is_some_and(|f| f.load(Ordering::Relaxed))
    }
    fn receive(&self) -> io::Result<Option<String>> {
        if let Some(message) = self.control.failure() {
            return Err(err(message));
        }
        match self.lines.recv_timeout(super::line_wait()) {
            Ok(v) => v.map(Some),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(_) => Err(err("Copilot transport disconnected")),
        }
    }
    /// What it said before the connection failed, then why, then the run's end.
    fn transport_failure(&mut self, message: &str) -> Option<Event> {
        while let Ok(Ok(line)) = self.lines.try_recv() {
            self.queued.extend(self.normal.accept_line(&line));
        }
        self.await_exit(super::process::TERMINAL_CONFIRM_BUDGET);
        self.keep_stderr();
        if message == OVERFLOW {
            self.normal.note_output_limit_exceeded();
        }
        let why = self.normal.diagnostic("error", "native.transport", message);
        self.queued.push_back(why);
        let cancelled = self.stopping.is_some() || self.cancelled();
        let terminal = self.normal.finish(cancelled, self.exit_code);
        self.queued.push_back(terminal);
        self.queued.pop_front()
    }
    /// Its last words on stderr say why it stopped (a policy, a model it cannot use): read them all first.
    fn keep_stderr(&mut self) {
        let _ = self.stderr_read.recv_timeout(Duration::from_millis(500));
        let stderr = crate::invariants::lock(&self.stderr_buf).clone();
        self.normal.set_stderr(&stderr);
    }
    fn poll_exit(&mut self) {
        if self.exited {
            return;
        }
        if let Ok(Some(status)) = self.control.try_wait(&mut self.child) {
            self.exited = true;
            self.exit_code = status.code();
        }
    }
    #[cfg(test)]
    pub(super) fn terminal_road_for_test(&mut self, road:&str) {
        match road {
            "force" => {
                self.stop().unwrap();
                self.stopping=Some(Instant::now()-Duration::from_secs(5));
            }
            "transport" => self.control.fail("fixture transport failed"),
            _ => {}
        }
    }
    fn await_exit(&mut self, budget: Duration) {
        let result=self.control.await_tree(&mut self.child,budget);
        if let Some(status)=result.root {
            self.exited=true;
            self.exit_code=status.code();
        }
        self.normal.termination_unconfirmed=!result.confirmed;
    }
}

impl Runtime for PrintCopilot {
    fn start(&mut self, turn: &Turn) -> io::Result<()> {
        if turn.prompt.trim().is_empty() {
            return Err(err("Prompt must be nonempty"));
        }
        // Prompt already in argv; stdin is null. Seed host session so run.started
        // never carries an empty runtimeThreadId (ledger rejects nonempty-required).
        let host = turn
            .resume
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| Some(turn.mission_id.clone()).filter(|s| !s.trim().is_empty()));
        self.normal = CopilotNormalizer::default().with_session(host);
        let _ = turn;
        Ok(())
    }
    fn next_event(&mut self) -> io::Result<Option<Event>> {
        if self.normal.ended {
            return Ok(self.queued.pop_front());
        }
        if let Some(message) = self.control.failure() {
            return Ok(self.transport_failure(&message));
        }
        if self
            .stopping
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(5))
        {
            self.queued.clear();
            self.control.force(&self.child);
            self.await_exit(super::process::TERMINAL_CONFIRM_BUDGET);
            return Ok(Some(self.normal.finish(true, self.exit_code)));
        }
        if let Some(e) = self.queued.pop_front() {
            return Ok(Some(e));
        }
        self.poll_exit();
        match self.receive() {
            Ok(Some(line)) => {
                self.queued.extend(self.normal.accept_line(&line));
                Ok(self.queued.pop_front())
            }
            Ok(None) => Ok(None),
            Err(e) => {
                let why = e.to_string();
                if why == LINE_TOO_LONG || why == OVERFLOW {
                    self.normal.note_output_limit_exceeded();
                }
                while let Ok(Ok(line)) = self.lines.try_recv() {
                    self.queued.extend(self.normal.accept_line(&line));
                }
                if let Some(e) = self.queued.pop_front() {
                    return Ok(Some(e));
                }
                self.await_exit(Duration::from_millis(500));
                self.keep_stderr();
                let cancelled = self.stopping.is_some() || self.cancelled();
                Ok(Some(self.normal.finish(cancelled, self.exit_code)))
            }
        }
    }
    fn stop(&mut self) -> io::Result<()> {
        if self.stopping.is_some() {
            return Ok(());
        }
        let now = Instant::now();
        self.stopping = Some(now);
        self.control.cancel_at(now + Duration::from_secs(5));
        self.control.interrupt(&self.child);
        Ok(())
    }
}

impl Drop for PrintCopilot {
    fn drop(&mut self) {
        self.control.close_and_reap(&mut self.child);
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    #[test]
    fn read_only_denies_write_and_shell() {
        let args = prompt_args("hi", Mode::Ask, None, None, None, Some("sess"), &[], None);
        assert!(args.iter().any(|a| a == "--deny-tool=write,shell"));
        assert!(args.windows(2).any(|w| w == ["--session-id", "sess"]));
        assert!(!args.iter().any(|a| a == "--allow-all-paths"));
        assert!(args.contains(&EXCLUDED_TOOLS.into()));
    }
    #[test]
    fn auto_allows_all_paths_and_model_effort() {
        let args = prompt_args(
            "hi",
            Mode::Auto,
            Some("gpt"),
            Some("high"),
            Some("old"),
            None,
            &[],
            None,
        );
        assert!(args.contains(&"--allow-all-paths".into()));
        assert!(args.windows(2).any(|w| w == ["--model", "gpt"]));
        assert!(args.windows(2).any(|w| w == ["--effort", "high"]));
        assert!(args.iter().any(|a| a == "--resume=old"));
    }
}

fn uses_acp(command: &Command) -> bool {
    command.get_args().any(|arg| arg == "--acp")
}

/// Check the actual final print command (including the guard and browser
/// flags), before the engine writes its admission. ACP sends the prompt
/// through its input protocol and is exempt.
pub(crate) fn command_length_refusal(command:&Command)->Option<String>{
    super::command_length::windows_for_check().then(||
        super::command_length::command_too_long(command,uses_acp(command))
    ).flatten()
}

/// ACP receives the browser through the session request. Print receives its config path on argv.
pub(crate) fn add_browser_config(command: &mut Command, config: &Path) {
    if !uses_acp(command) {
        command
            .arg("--additional-mcp-config")
            .arg(format!("@{}", config.display()));
    }
}

/// Approve-each uses ACP; print's allow-all-tools can never implement a card.
pub enum Copilot {
    Print(Box<PrintCopilot>),
    Acp(Box<super::acp::Acp>),
}
impl Copilot {
    pub fn spawn(c: &mut Command) -> io::Result<Self> {
        if uses_acp(c) {
            let mut a = super::acp::Acp::spawn(c)?;
            a.set_profile(super::acp::Profile {
                runtime: "copilot".into(),
                required: vec![("allow_all".into(), "off".into())],
                strict: false,
                named: true,
                ..Default::default()
            });
            Ok(Self::Acp(Box::new(a)))
        } else {
            Ok(Self::Print(Box::new(PrintCopilot::spawn(c)?)))
        }
    }
    pub fn with_cancel(self, c: Arc<AtomicBool>) -> Self {
        match self {
            Self::Print(p) => Self::Print(Box::new(p.with_cancel(c))),
            Self::Acp(a) => Self::Acp(Box::new(a.with_cancel(c))),
        }
    }
}
impl Runtime for Copilot {
    /// Over ACP (Approve each) a message reaches it as its next prompt (codex-mission.ts `steer = acp.steer`): a
    /// denial's reason, or a message to the busy teammate. Print mode takes none.
    fn can_steer(&self) -> bool {
        matches!(self, Self::Acp(_))
    }
    fn steer(&mut self, text: &str) -> bool {
        match self {
            Self::Print(_) => false,
            Self::Acp(a) => a.steer(text),
        }
    }
    fn start(&mut self, t: &Turn) -> io::Result<()> {
        match self {
            Self::Print(p) => p.start(t),
            Self::Acp(a) => a.start(t),
        }
    }
    fn next_event(&mut self) -> io::Result<Option<Event>> {
        match self {
            Self::Print(p) => p.next_event(),
            Self::Acp(a) => a.next_event(),
        }
    }
    fn stop(&mut self) -> io::Result<()> {
        match self {
            Self::Print(p) => p.stop(),
            Self::Acp(a) => a.stop(),
        }
    }
}

#[cfg(test)]
#[path = "copilot_events_case_tests.rs"]
mod copilot_events_case_tests;
