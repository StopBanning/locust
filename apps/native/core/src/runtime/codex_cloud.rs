//! A Codex Cloud task as a turn of a conversation: `codex exec --cloud --json` starts it (`exec resume --cloud` goes on
//! with it) and tells what Codex says while it works. The task lives in the cloud: when the line to it drops, or Locust
//! was closed meanwhile, it goes on, and what was said is read back from Codex's own view (`codex_cloud_view`). It is
//! never started a second time from here.

use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

pub(crate) use super::codex_cloud_view::same as same_words;
use super::codex_cloud_view::{self as view, Seen, Standing};
use super::events::{evidence_of, text};
use super::process::Process;
use super::{Event, Runtime, Turn, line_wait};
use crate::cloud_tasks::{CloudExecEvent, cloud_exec_event};

pub(crate) const LINE_DROPPED: &str =
    "The live connection to this cloud task dropped. The task goes on, and Locust keeps reading what it says.";
pub(crate) const WAITS_FOR_YOU: &str =
    "Codex is waiting for your answer in the cloud. Open the task in Codex to give it; Locust keeps reading what it says.";
pub(crate) const STOPPED_FOLLOWING: &str =
    "Locust stopped following this task. It may still be working in Codex Cloud: open it in Codex to stop it there.";
pub(crate) const START_UNCERTAIN: &str =
    "The cloud task may have started. Check your Cloud threads in Codex before you send this again.";
/// The same of a follow-up, once Codex's own view has not shown it either.
pub(crate) const FOLLOW_UP_UNCERTAIN: &str =
    "Codex did not say whether this message arrived, and its task does not show it. Open the task in Codex to check before you send it again.";
pub(crate) const BUSY: &str =
    "Codex is still working on this cloud task, so it did not take the message. Send it again when it has finished.";
pub(crate) const NOT_READ: &str =
    "Locust cannot read this cloud task right now. It may still be working. Open it in Codex to see it; Locust keeps trying.";
pub(crate) const NO_PLACE: &str =
    "Codex shows more of this task than Locust could place here. Open it in Codex to read all of it.";
pub(crate) const ENDED_WITHOUT_WORD: &str =
    "The cloud task ended without saying how. Open it in Codex to see it.";

/// Codex's view of a conversation, as drawn; None when it could not be opened.
pub(crate) type Look = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// How long Codex has to stop its task in the cloud (measured: 2 s) before Locust says it does not know.
const STOP_WAIT: Duration = Duration::from_secs(10);
/// What Codex's view says of a turn somebody stopped, here or in Codex.
const INTERRUPTED: &str = "Conversation interrupted";

const FIRST_LOOK: Duration = Duration::from_secs(2);
/// Between looks, longer each time nothing new was said. The last is how late an ending can be told.
const LOOKS: [Duration; 4] = [Duration::from_secs(20), Duration::from_secs(40), Duration::from_secs(60), Duration::from_secs(90)];

/// The words that start a task, or go on with one. A bare dash is a file to Codex even after `--`. A task that is there
/// keeps the model and the level it began with: Codex refuses a follow-up that names one (0.180.0).
pub(crate) fn exec_args(thread: Option<&str>, model: Option<&str>, effort: Option<&str>, prompt: &str) -> Vec<String> {
    let mut args: Vec<String> = vec!["exec".into()];
    if thread.is_some() {
        args.push("resume".into());
    }
    args.extend(["--cloud".into(), "--json".into()]);
    let (model, effort) = if thread.is_some() { (None, None) } else { (model, effort) };
    if let Some(model) = model.filter(|model| !model.is_empty() && *model != "account-default") {
        args.extend(["--model".into(), model.into()]);
    }
    if let Some(effort) = effort.filter(|effort| !effort.is_empty()) {
        args.extend(["--effort".into(), effort.into()]);
    }
    args.push("--".into());
    args.extend(thread.map(str::to_owned));
    args.push(if prompt == "-" { "-\n".into() } else { prompt.into() });
    args
}

/// Codex's view, opened on this computer, with the account the turn is on.
pub(crate) fn look_with(program: PathBuf, folder: PathBuf, env: Vec<(&'static str, String)>) -> Look {
    Arc::new(move |thread| look_on_this_computer(&program, &folder, &env, thread))
}

#[cfg(unix)]
fn look_on_this_computer(program: &Path, folder: &Path, env: &[(&str, String)], thread: &str) -> Option<String> {
    use crate::claude_cloud::{PseudoTerminalResult, PseudoTerminalRun, run_in_wide_terminal};
    let run = PseudoTerminalRun {
        line: String::new(),
        argv: [&program.to_string_lossy(), "resume", "--cloud", "--no-alt-screen", thread].map(str::to_owned).to_vec(),
        cwd: folder.to_string_lossy().into_owned(),
        env: env.iter().map(|(name, value)| ((*name).to_owned(), value.clone()))
            .chain([("TERM".to_owned(), "xterm-256color".to_owned())]).collect(),
        env_remove: Vec::new(),
        seconds: view::SECONDS,
        stop_when: String::new(),
        stop_when_written: None,
    };
    match run_in_wide_terminal(&run, view::COLUMNS) {
        PseudoTerminalResult::Ok { drawn } => Some(drawn),
        PseudoTerminalResult::Err => None,
    }
}
#[cfg(not(unix))]
fn look_on_this_computer(_: &Path, _: &Path, _: &[(&str, String)], _: &str) -> Option<String> {
    None
}

/// Told the task's id once, as soon as Codex names it.
type OnThread = Box<dyn FnMut(&str) + Send>;

pub struct CodexCloud {
    program: PathBuf,
    env: Vec<(&'static str, String)>,
    on_thread: Option<OnThread>,
    look: Look,
    line: Option<Process>,
    prompt: String,
    thread: Option<String>,
    /// A follow-up: the conversation is there already, so a refusal is about this message only.
    follows: bool,
    /// The message is in the cloud: `turn.started` was heard, or something said to it.
    taken: bool,
    /// How many answered messages before this one asked in the same words.
    earlier: usize,
    said: Vec<String>,
    items: usize,
    thoughts: usize,
    queued: VecDeque<Event>,
    looking: Option<Receiver<Option<Seen>>>,
    next_look: Option<Instant>,
    looks_without_news: usize,
    unread: usize,
    /// Looks in a row that may fail before a message nobody has seen arrive is given up.
    patience: usize,
    /// Looks that showed the conversation without the message.
    absent: usize,
    /// What the last look showed, when that was a conversation at rest without an ending.
    quiet: Option<Vec<String>>,
    told: Vec<&'static str>,
    /// The person pressed Stop: until then Codex may still say that it stopped the task.
    stopping: Option<Instant>,
    ended: bool,
}

impl CodexCloud {
    pub(crate) fn new(program: PathBuf, env: Vec<(&'static str, String)>, look: Look) -> Self {
        Self {
            program, env, on_thread: None, look, line: None, prompt: String::new(), thread: None, follows: false, taken: false, earlier: 0,
            said: Vec::new(), items: 0, thoughts: 0, queued: VecDeque::new(), looking: None, next_look: None,
            looks_without_news: 0, unread: 0, patience: 3, absent: 0, quiet: None, told: Vec::new(), stopping: None, ended: false,
        }
    }

    /// Back to a turn Locust was closed under: its conversation, the message it answers, and what is saved of the answer.
    pub(crate) fn rejoin(program: PathBuf, env: Vec<(&'static str, String)>, look: Look, thread: String, prompt: String,
        said: Vec<String>, told: bool) -> Self {
        let mut again = Self::new(program, env, look);
        again.thread = Some(thread);
        again.prompt = prompt;
        // Never an id the conversation has: a second message under it would take the first one's place.
        again.items = said.len();
        // Closed before Codex answered, the message may never have arrived. The view says; while it cannot be opened (no
        // network yet) that says nothing.
        again.taken = !said.is_empty();
        again.patience = 10;
        again.said = said;
        if told {
            again.told.push(LINE_DROPPED);
        }
        again.next_look = Some(Instant::now());
        again
    }

    pub(crate) fn asked_before(mut self, times: usize) -> Self {
        self.earlier = times;
        self
    }

    pub(crate) fn on_thread(&mut self, told: OnThread) {
        self.on_thread = Some(told);
    }

    fn event(&self, kind: &str, payload: Value) -> Event {
        Event { kind: kind.into(), payload, thread: self.thread.clone() }
    }

    fn message(&mut self, words: String, from: &str) {
        let id = format!("cloud_{}", self.items);
        self.items += 1;
        let event = self.event("message.delta", json!({
            "itemId": id, "operation": "replace", "text": text(&words, 131_072), "final": true, "evidence": evidence_of(from, None),
        }));
        self.said.push(words);
        self.queued.push_back(event);
    }

    /// Said once in a turn, whatever happens again.
    fn note(&mut self, level: &str, code: &str, words: &'static str) {
        if self.told.contains(&words) {
            return;
        }
        self.told.push(words);
        self.queued.push_back(self.event("adapter.diagnostic", json!({
            "level": level, "code": code, "terminal": false, "message": words, "evidence": {"redacted": true},
        })));
    }

    fn process() -> Value {
        json!({"exitCode": null, "signal": null, "stderr": "", "stderrTruncated": false, "inputDeliveryFailed": false})
    }

    fn end(&mut self, kind: &str, mut payload: Value) {
        if self.ended {
            return;
        }
        self.ended = true;
        self.line = None;
        self.next_look = None;
        self.looking = None;
        payload["process"] = Self::process();
        if let Some(thread) = &self.thread {
            payload["runtimeThreadId"] = json!(thread);
        }
        self.queued.push_back(self.event(kind, payload));
    }

    fn fail(&mut self, message: &str) {
        let kind = match crate::codex_failure::failure_kind(Some(message)) {
            "unknown" => "process-failed",
            kind => kind,
        };
        if matches!(kind, "quota-exhausted" | "temporary-rate-limit") {
            self.queued.push_back(self.event("route.limit_detected", json!({
                "kind": kind, "message": text(message, 16_384), "evidence": {"redacted": true},
            })));
        }
        self.end("run.failed", json!({"kind": kind, "message": text(message, 16_384), "runtimeTerminal": "failed"}));
    }

    fn heard(&mut self, line: &str) {
        match cloud_exec_event(line) {
            Some(CloudExecEvent::ThreadStarted(id)) => {
                if self.thread.is_none() || self.follows {
                    self.thread = Some(id.clone());
                    if let Some(told) = &mut self.on_thread {
                        told(&id);
                    }
                    self.queued.push_back(self.event("run.started", json!({
                        "runtimeThreadId": id, "evidence": evidence_of("thread.started", None),
                    })));
                    self.follows = false;
                }
            }
            Some(CloudExecEvent::TurnStarted) => self.taken = true,
            Some(CloudExecEvent::Said(words)) => {
                self.taken = true;
                if !words.trim().is_empty() {
                    self.message(words, "item.completed");
                }
            }
            Some(CloudExecEvent::Thought(words)) => {
                self.taken = true;
                let id = format!("cloud_thought_{}", self.thoughts);
                self.thoughts += 1;
                self.queued.push_back(self.event("step.completed", json!({
                    "stepKind": "item", "itemId": id, "itemType": "reasoning", "message": text(&words, 16_384),
                    "evidence": evidence_of("item.completed", None),
                })));
            }
            Some(CloudExecEvent::Finished) => self.end("run.completed", json!({})),
            Some(CloudExecEvent::Failed(message)) => {
                self.fail(message.as_deref().unwrap_or("The cloud task failed, and Codex did not say why."));
            }
            None => {}
        }
    }

    /// The command ended without the turn's ending.
    fn line_ended(&mut self) {
        let Some(line) = self.line.take() else { return };
        line.stderr_settled(Duration::from_secs(1));
        let stderr = crate::invariants::lock(&line.stderr).clone();
        drop(line);
        let waiting = stderr.contains("is waiting for approval or user input");
        let error = stderr.lines().filter_map(|line| line.trim().strip_prefix("Error: ")).next_back().map(str::to_owned);
        let error = error.as_deref();
        if error.is_some_and(|why| why.contains("already has an active turn")) {
            return self.fail(BUSY);
        }
        // Codex's own refusal of the message: it was never handed over. A line that broke off may have handed it over.
        let unsure = |why: &str| ["stream disconnected", "outcome unknown", "outcome may be unknown", "timed out"].iter().any(|said| why.contains(said));
        if !self.taken && !waiting && let Some(why) = error.filter(|why| !unsure(why)) {
            let why = ["turn/start failed: ", "thread/resume failed: "].iter().find_map(|step| why.strip_prefix(step)).unwrap_or(why);
            return self.fail(why);
        }
        if self.thread.is_none() {
            return self.fail(START_UNCERTAIN);
        }
        if waiting {
            self.note("warning", "codex.cloud_waits_for_you", WAITS_FOR_YOU);
        } else {
            self.note("info", "codex.cloud_line_dropped", LINE_DROPPED);
        }
        self.next_look = Some(Instant::now() + FIRST_LOOK);
    }

    /// Stop was pressed. Codex stops its task in the cloud when its command is interrupted, and then ends by itself: only
    /// that counts as stopped. A command that had to be ended, or none to interrupt, leaves the task to itself.
    fn stopping(&mut self, until: Instant) {
        let mut stopped_there = false;
        if let Some(line) = &mut self.line {
            let told = line.lines.recv_timeout(line_wait());
            if let Ok(told) = told {
                return self.heard_stopping(&told);
            }
            match line.exited() {
                Ok(None) if Instant::now() < until => {
                    if told == Err(RecvTimeoutError::Disconnected) { std::thread::sleep(line_wait()); }
                    return;
                }
                Ok(Some(code)) if code >= 0 => {
                    line.stderr_settled(Duration::from_secs(1));
                    let stderr = crate::invariants::lock(&line.stderr).clone();
                    stopped_there = !stderr.lines().any(|line| line.trim().starts_with("Error: "));
                    // Its last words can come with its end. All of them now: asked again, it no longer says how it ended.
                    let mut last = Vec::new();
                    while last.len() < 1_000 && let Ok(told) = line.lines.recv_timeout(line_wait()) { last.push(told); }
                    last.iter().for_each(|told| self.heard_stopping(told));
                    if self.ended { return; }
                }
                _ => {}
            }
        }
        if self.thread.is_none() {
            self.note("warning", "codex.cloud_not_followed", START_UNCERTAIN);
        } else if !stopped_there {
            self.note("warning", "codex.cloud_not_followed", STOPPED_FOLLOWING);
        }
        self.end("run.cancelled", json!({}));
    }

    /// The interrupted turn's own ending is not a failure.
    fn heard_stopping(&mut self, told: &str) {
        if !matches!(cloud_exec_event(told), Some(CloudExecEvent::Failed(_))) {
            self.heard(told);
        }
    }

    fn start_look(&mut self) {
        let Some(thread) = self.thread.clone() else { return };
        let (tx, rx) = mpsc::channel();
        let (look, prompt) = (self.look.clone(), self.prompt.clone());
        // One known to be there is the newest with its words.
        let earlier = if self.taken { 0 } else { self.earlier };
        self.next_look = None;
        self.looking = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(look(&thread).and_then(|drawn| view::look(&drawn, &prompt, earlier)));
        });
    }

    fn looked(&mut self, seen: Option<Seen>) {
        self.looking = None;
        let mut news = false;
        match seen {
            None | Some(Seen { standing: Standing::NotThere, .. }) => {
                self.absent += usize::from(seen.is_some());
                self.unread += 1;
                // Never taken as far as anyone knows, and not in the task: there is nothing to wait for.
                if !self.taken && (self.absent >= 3 || self.unread >= self.patience) {
                    return self.fail(FOLLOW_UP_UNCERTAIN);
                }
                if self.unread >= 3 {
                    self.note("warning", "codex.cloud_not_read", NOT_READ);
                }
            }
            Some(seen) => {
                self.unread = 0;
                self.taken = true;
                // At rest twice with the same words: this is all there is.
                let at_rest = seen.standing == Standing::Quiet && self.quiet.as_ref() == Some(&seen.messages);
                self.quiet = (seen.standing == Standing::Quiet).then(|| seen.messages.clone());
                // Without an ending it may be drawn in part, so nothing can be placed yet and nothing is wrong.
                let whole = at_rest || matches!(seen.standing, Standing::Done | Standing::Failed(_));
                match view::missing(&self.said, if whole { &seen.messages } else { &[] }) {
                    Some(new) => {
                        news = !new.is_empty();
                        for words in new {
                            self.message(words, "cloud.read_back");
                        }
                    }
                    None => self.note("warning", "codex.cloud_not_placed", NO_PLACE),
                }
                match seen.standing {
                    Standing::Done => return self.end("run.completed", json!({})),
                    Standing::Failed(why) if why.starts_with(INTERRUPTED) => return self.end("run.cancelled", json!({})),
                    Standing::Failed(why) => return self.fail(&why),
                    Standing::Quiet if at_rest => return self.fail(ENDED_WITHOUT_WORD),
                    Standing::JustEnded => {
                        self.next_look = Some(Instant::now() + FIRST_LOOK);
                        return;
                    }
                    Standing::Quiet | Standing::Working | Standing::NotThere => {}
                }
            }
        }
        self.looks_without_news = if news { 0 } else { self.looks_without_news + 1 };
        let wait = LOOKS[self.looks_without_news.saturating_sub(1).min(LOOKS.len() - 1)];
        self.next_look = Some(Instant::now() + wait);
    }
}

impl Runtime for CodexCloud {
    fn start(&mut self, turn: &Turn) -> io::Result<()> {
        self.prompt.clone_from(&turn.prompt);
        self.thread.clone_from(&turn.resume);
        self.follows = turn.resume.is_some();
        let args = exec_args(turn.resume.as_deref(), turn.model.as_deref(), turn.effort.as_deref(), &turn.prompt);
        self.line = Some(Process::spawn(Command::new(&self.program).args(args).envs(self.env.iter().map(|(name, value)| (name, value))).current_dir(&turn.folder))?);
        Ok(())
    }

    fn next_event(&mut self) -> io::Result<Option<Event>> {
        if let Some(event) = self.queued.pop_front() {
            return Ok(Some(event));
        }
        if self.ended {
            return Ok(None);
        }
        if let Some(until) = self.stopping {
            self.stopping(until);
            return Ok(self.queued.pop_front());
        }
        if let Some(line) = &self.line {
            match line.lines.recv_timeout(line_wait()) {
                Ok(line) => self.heard(&line),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => self.line_ended(),
            }
        } else if let Some(looking) = &self.looking {
            let answer = looking.recv_timeout(line_wait());
            match answer {
                Ok(seen) => self.looked(seen),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => self.looked(None),
            }
        } else if self.next_look.is_some_and(|at| Instant::now() >= at) {
            self.start_look();
        } else {
            std::thread::sleep(line_wait());
        }
        Ok(self.queued.pop_front())
    }

    fn stop(&mut self) -> io::Result<()> {
        // What was already told comes first.
        if let Some(line) = &self.line {
            let mut heard = Vec::new();
            loop {
                match line.lines.try_recv() {
                    Ok(line) => heard.push(line),
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                }
            }
            heard.iter().for_each(|line| self.heard(line));
        }
        if self.ended || self.stopping.is_some() {
            return Ok(());
        }
        let asked = self.line.as_mut().is_some_and(Process::interrupt_once);
        self.stopping = Some(Instant::now() + if asked { STOP_WAIT } else { Duration::ZERO });
        Ok(())
    }
}

#[cfg(test)]
#[path = "codex_cloud_tests.rs"]
mod codex_cloud_tests;
