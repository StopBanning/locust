//! Antigravity CLI (agy) driver. Ports createAgyPrintCommand + agy-json stdin.
use super::process::Control;
use super::records::{self, BoundedStderr};
use super::{Event, Runtime, Turn, agy_events::AgyNormalizer};
use crate::approval::Mode;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{self, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc,
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    time::{Duration, Instant},
};

const MAX_LINE: u64 = 8 * 1024 * 1024;
/// The reader's words when a line or the queue is more than Locust takes in: the run was stopped by Locust, which the
/// run's end says.
const LINE_TOO_LONG: &str = "Antigravity stream-json line exceeds 8 MiB";
const OVERFLOW: &str = "Antigravity notification queue overflow";

enum StdinMsg {
    Bytes(Vec<u8>),
    Close,
}

pub struct Antigravity {
    child: super::process::OwnedChild,
    input: SyncSender<StdinMsg>,
    control: Arc<Control>,
    /// Each line agy printed, as text: the normalizer reads it, so one that is not JSON is a warning, not the end.
    lines: Receiver<io::Result<String>>,
    normal: AgyNormalizer,
    queued: VecDeque<Event>,
    stopping: Option<Instant>,
    cancel: Option<Arc<AtomicBool>>,
    stdin_open: bool,
    exited: bool,
    exit_code: Option<i32>,
    /// agy's stderr, drained as it runs (a pipe nobody drains stalls it) and kept, bounded, for the run's end.
    stderr: Arc<Mutex<BoundedStderr>>,
    prompt: String,
}

/// The run's `result` record (agy-events.ts reads it past a leading byte order mark too).
fn is_result(raw: &str) -> bool {
    serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')).is_ok_and(|v| v["event"] == "result")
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

pub fn user_line(prompt: &str) -> Vec<u8> {
    let mut bytes = json!({
        "event": "user",
        "message": {"role":"user","content":[{"type":"text","text": prompt}]}
    })
    .to_string()
    .into_bytes();
    bytes.push(b'\n');
    bytes
}

pub const ANTIGRAVITY_TIER_NAMES: [(&str, &str); 3] = [
    ("flash", "Gemini 3.8 Flash"),
    ("pro", "Gemini Pro"),
    ("flash_lite", "Gemini Flash Lite"),
];

pub fn antigravity_tier_name(tier: &str) -> Option<&'static str> {
    ANTIGRAVITY_TIER_NAMES
        .iter()
        .find(|(id, _)| *id == tier)
        .map(|(_, name)| *name)
}

/// Maps an app tier (`flash`, `pro`, `flash_lite`) or a model id with an optional
/// `-(low|medium|high|max)` suffix to `(model, effort)` for `agy`.
/// A chosen effort wins; a bare `gemini-*` id defaults to `medium`, except Orchestrator.
pub fn agy_route(model: Option<&str>, effort: Option<&str>) -> (Option<String>, Option<String>) {
    let model = model.map(str::trim).filter(|m| !m.is_empty());
    let effort = effort.map(str::trim).filter(|e| !e.is_empty());
    let Some(model) = model else {
        return (None, effort.map(str::to_owned));
    };
    // agy 1.5 rejects any --effort for Orchestrator. Its own settings choose the planner and executor efforts.
    if model.starts_with("gemini-pro-orchestrator-") {
        return (Some(model.to_owned()), None);
    }
    let (base, named) = match model {
        "flash" => ("gemini-3.8-flash", Some("medium")),
        "pro" => ("gemini-3.1-pro", Some("high")),
        "flash_lite" => ("gemini-3.8-flash", Some("low")),
        _ => {
            let split = ["low", "medium", "high", "max"]
                .into_iter()
                .find_map(|suffix| {
                    model
                        .strip_suffix(&format!("-{suffix}"))
                        .map(|b| (b, Some(suffix)))
                });
            split.unwrap_or((model, None))
        }
    };
    let chosen = effort
        .or(named)
        .or_else(|| base.starts_with("gemini-").then_some("medium"));
    (Some(base.to_owned()), chosen.map(str::to_owned))
}

pub fn print_args(
    mode: Mode,
    model: Option<&str>,
    effort: Option<&str>,
    resume: Option<&str>,
    references: &[&str],
    skills: Option<&str>,
) -> Vec<String> {
    let sandbox = sandbox_for(mode);
    let mut args = vec![
        "--output-format".into(),
        "stream-json".into(),
        "--input-format".into(),
        "stream-json".into(),
    ];
    // The run's skills, as a workspace folder agy reads `.agents/skills` from (run-skills.ts), in every mode.
    if let Some(dir) = skills {
        args.extend(["--add-dir".into(), dir.into()]);
    }
    if sandbox == "workspace-write" {
        args.push("--mode".into());
        args.push("accept-edits".into());
    }
    // Plan sends no `--mode plan` and is told PLAN FIRST instead (briefing::plan_section_for), as in Electron
    // (commands.ts:1326): on agy 1.5.25 its own plan mode answered in print mode with one sentence and no plan, 2 of 2
    // runs, where the paragraph gave a full plan (the Locust chat, 7 Dec). Back to agy's plan mode once a live turn
    // shows it plans in print mode. Plan stays read-only below, as Ask does.
    if sandbox == "full-access" {
        args.push("--dangerously-skip-permissions".into());
    }
    // Reference folders, read only (createAgyPrintCommand): elsewhere an extra root would also be writable.
    if sandbox == "read-only" {
        for folder in references {
            args.extend(["--add-dir".into(), (*folder).into()]);
        }
    }
    let (resolved_model, resolved_effort) = agy_route(model, effort);
    if let Some(model) = resolved_model {
        args.push("--model".into());
        args.push(model);
    }
    if let Some(effort) = resolved_effort {
        args.push("--effort".into());
        args.push(effort);
    }
    if let Some(resume) = resume.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--conversation".into());
        args.push(resume.into());
    }
    args.push("-p=".into());
    args
}

pub fn command(
    folder: &Path,
    mode: Mode,
    model: Option<&str>,
    effort: Option<&str>,
    resume: Option<&str>,
    references: &[&str],
    skills: Option<&str>,
) -> io::Result<Command> {
    if mode == Mode::ApproveEach {
        return Err(err(
            "Antigravity does not support Approve-each in the native driver.",
        ));
    }
    // agy reads `--add-dir` against its own folder; the run's skills are elsewhere, so only an absolute one will do.
    if let Some(dir) = skills
        && !Path::new(dir).is_absolute()
    {
        return Err(err(format!("Skills folder must be an absolute path: {dir}")));
    }
    command_at(&super::discovery::find_named("agy")?, folder, mode, model, effort, resume, references, skills)
}

/// The run's command for the agy found at `program`: exactly the arguments `print_args` builds for its route, in its
/// folder. Split from `command` so the arguments a run is sent can be checked without agy installed (28 Nov lane check of
/// job 35: an effort forced in here broke no test).
#[allow(clippy::too_many_arguments)]
pub(crate) fn command_at(
    program: &Path,
    folder: &Path,
    mode: Mode,
    model: Option<&str>,
    effort: Option<&str>,
    resume: Option<&str>,
    references: &[&str],
    skills: Option<&str>,
) -> io::Result<Command> {
    let mut c = Command::new(program);
    c.args(print_args(mode, model, effort, resume, references, skills))
        .current_dir(folder);
    Ok(c)
}

impl Antigravity {
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        let mut child = super::process::spawn_runtime(command, Stdio::piped(), Stdio::piped())?;
        let stderr = records::capture_stderr(
            child
                .stderr
                .take()
                // Invariant: spawn configured this pipe and it has not been taken.
                .expect("spawn configured this pipe and it has not been taken"),
            records::MAX_STDERR_BYTES,
        );
        // spawn configured a piped stdin; no prior take occurs.
        let mut stdin = child
            .stdin
            .take()
            // Invariant: spawn configured this pipe and it has not been taken.
            .expect("spawn configured this pipe and it has not been taken");
        let control = Arc::new(Control::default());
        control.watch(&child);
        let (input, writes) = mpsc::sync_channel::<StdinMsg>(256);
        let writer_control = control.clone();
        std::thread::spawn(move || {
            for msg in writes {
                match msg {
                    StdinMsg::Bytes(bytes) => {
                        if let Err(e) = stdin.write_all(&bytes).and_then(|_| stdin.flush()) {
                            writer_control.fail(format!("Antigravity stdin write failed: {e}"));
                            break;
                        }
                    }
                    StdinMsg::Close => break,
                }
            }
        });
        // spawn configured a piped stdout; no prior take occurs.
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
                match super::process::read_line(&mut reader, &mut line) {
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
            input,
            control,
            lines,
            normal: AgyNormalizer::default(),
            queued: VecDeque::new(),
            stopping: None,
            cancel: None,
            stdin_open: true,
            exited: false,
            exit_code: None,
            stderr,
            prompt: String::new(),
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
    fn send(&mut self, bytes: Vec<u8>) -> io::Result<()> {
        if !self.stdin_open {
            return Err(err("Antigravity stdin is closed"));
        }
        self.input.try_send(StdinMsg::Bytes(bytes)).map_err(|e| {
            let m = format!("Antigravity stdin queue unavailable: {e}");
            self.control.fail(&m);
            err(m)
        })
    }
    fn close_stdin(&mut self) {
        if self.stdin_open {
            self.stdin_open = false;
            let _ = self.input.try_send(StdinMsg::Close);
        }
    }
    fn receive(&self) -> io::Result<Option<String>> {
        if let Some(message) = self.control.failure() {
            return Err(err(message));
        }
        match self.lines.recv_timeout(super::line_wait()) {
            Ok(v) => v.map(Some),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(_) => Err(err("Antigravity transport disconnected")),
        }
    }
    fn poll_exit(&mut self) {
        if self.exited {
            return;
        }
        if let Ok(Some(status)) = self.control.try_wait(&mut self.child) {
            self.exited = true;
            self.exit_code = status.code();
            self.close_stdin();
        }
    }
    /// The run's end, with what agy said on stderr: read to the pipe's end, a moment at most.
    fn finish(&mut self, cancelled: bool) -> Vec<Event> {
        records::wait_for_stderr(&self.stderr, Duration::from_secs(2));
        let (said, truncated) = crate::invariants::lock(&self.stderr).text(&self.prompt);
        self.normal.keep_stderr(said, truncated);
        self.normal.finish(cancelled, self.exit_code)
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
            self.close_stdin();
        }
        self.normal.termination_unconfirmed=!result.confirmed;
    }
}

impl Runtime for Antigravity {
    fn start(&mut self, turn: &Turn) -> io::Result<()> {
        if turn.mode == Mode::ApproveEach {
            return Err(err(
                "Antigravity does not support Approve-each in the native driver.",
            ));
        }
        if turn.prompt.trim().is_empty() {
            return Err(err("Prompt must be nonempty"));
        }
        self.normal = AgyNormalizer::default().with_sandbox(sandbox_for(turn.mode));
        self.prompt = turn.prompt.clone();
        self.send(user_line(&turn.prompt))?;
        self.close_stdin();
        Ok(())
    }
    fn next_event(&mut self) -> io::Result<Option<Event>> {
        if self.normal.ended {
            return Ok(self.queued.pop_front());
        }
        if let Some(message) = self.control.failure() {
            // What it said before this is shown first, then why it ended.
            while let Ok(Ok(raw)) = self.lines.try_recv() {
                self.queued.extend(self.normal.accept_line(&raw));
            }
            self.await_exit(super::process::TERMINAL_CONFIRM_BUDGET);
            if message == OVERFLOW {
                self.normal.note_output_limit_exceeded();
            }
            let why = self.normal.diagnostic("error", "native.transport", &message);
            self.queued.push_back(why);
            let ending = self.finish(self.stopping.is_some() || self.cancelled());
            self.queued.extend(ending);
            return Ok(self.queued.pop_front());
        }
        if self
            .stopping
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(5))
        {
            self.queued.clear();
            self.control.force(&self.child);
            self.await_exit(super::process::TERMINAL_CONFIRM_BUDGET);
            let ending = self.finish(true);
            self.queued.extend(ending);
            return Ok(self.queued.pop_front());
        }
        if let Some(e) = self.queued.pop_front() {
            return Ok(Some(e));
        }
        self.poll_exit();
        match self.receive() {
            Ok(Some(raw)) => {
                if is_result(&raw) {
                    self.close_stdin();
                }
                self.queued.extend(self.normal.accept_line(&raw));
                Ok(self.queued.pop_front())
            }
            Ok(None) => Ok(None),
            Err(e) => {
                let why = e.to_string();
                if why == LINE_TOO_LONG || why == OVERFLOW {
                    self.normal.note_output_limit_exceeded();
                }
                while let Ok(Ok(raw)) = self.lines.try_recv() {
                    self.queued.extend(self.normal.accept_line(&raw));
                }
                if let Some(e) = self.queued.pop_front() {
                    return Ok(Some(e));
                }
                self.await_exit(Duration::from_millis(500));
                let ending = self.finish(self.stopping.is_some() || self.cancelled());
                self.queued.extend(ending);
                Ok(self.queued.pop_front())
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
        self.close_stdin();
        Ok(())
    }
}
impl Drop for Antigravity {
    fn drop(&mut self) {
        self.control.close_and_reap(&mut self.child);
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    #[test]
    fn ask_is_read_only_without_skip() {
        let args = print_args(Mode::Ask, Some("gemini"), None, None, &[], None);
        assert!(!args.iter().any(|a| a == "--dangerously-skip-permissions"));
        assert!(args.windows(2).any(|w| w == ["--model", "gemini"]));
        assert!(args.contains(&"-p=".into()));
    }
    #[test]
    fn auto_skips_permissions() {
        let args = print_args(Mode::Auto, None, Some("low"), Some("c1"), &[], None);
        assert!(args.contains(&"--dangerously-skip-permissions".into()));
        assert!(args.windows(2).any(|w| w == ["--effort", "low"]));
        assert!(args.windows(2).any(|w| w == ["--conversation", "c1"]));
    }
}

#[cfg(test)]
#[path = "agy_events_case_tests.rs"]
mod agy_events_case_tests;

#[cfg(test)]
#[path = "agy_waiting_case_tests.rs"]
mod agy_waiting_case_tests;

#[cfg(test)]
#[path = "antigravity_plan_mode_tests.rs"]
mod antigravity_plan_mode_tests;

#[cfg(test)]
#[path = "antigravity_plan_paragraph_tests.rs"]
mod antigravity_plan_paragraph_tests;
