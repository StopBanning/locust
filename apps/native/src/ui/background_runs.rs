//! "In the background" side panel (`apps/desktop/src/renderer/src/components/BackgroundRuns.tsx`).
//!
//! Shows Claude Code `--bg` turns started from Locust: Locust watches them, never answers approval
//! prompts for them, and brings finished runs back into their conversation.

use super::*;
#[cfg(test)]
use locust_core::claude_background::ClaudeCliOutput;
use crate::look::{controls::{self, Look, Tone}, icons};
use locust_core::claude_background::{
    BACKGROUND_TRADE, BackgroundRun, BackgroundRuns, BackgroundState,
    StartBackgroundOutcome, StartBackgroundRequest, BackgroundSandbox,
    background_is_live, background_state_words,
};

pub(super) const TITLE: &str = "In the background";
pub(super) const SUBTITLE: &str = "Claude Code";
pub(super) const EMPTY_NOTE: &str =
    "Nothing in the background yet. Pick Background in the chat type menu, then send.";
pub(super) const SETUP_LABEL: &str = "Open Claude Code in this folder";
pub(super) const OPEN_TO_ANSWER_LABEL: &str = "Open it to answer";
pub(super) const OPEN_TERMINAL_LABEL: &str = "Open in a terminal";
pub(super) const STOP_LABEL: &str = "Stop";
pub(super) const SHOW_IN_CONVERSATION_LABEL: &str = "Show in the conversation";
pub(super) const REMOVE_LABEL: &str = "Remove from this list";
const POLL_INTERVAL_SECS: f64 = 5.0;
/// How soon the poll looks again for a `claude agents` answer it handed to its thread (O52): the CLI takes ~100-170 ms.
const AGENTS_ANSWER_CHECK: Duration = Duration::from_millis(50);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BackgroundNote {
    pub text: String,
    pub set_up: bool,
}

#[derive(Default)]
pub(crate) struct Panel {
    pub(super) watcher: Option<BackgroundRuns<native::NativeBackgroundHost>>,
    pub(super) next_poll_at: f64,
    pub(super) open: bool,
    pub(super) composer_on: bool,
    start: Option<BackgroundStart>,
    worker: Option<BackgroundWorker>,
    waiting: std::collections::VecDeque<BackgroundWork>,
    owner_lost: bool,
    closing: bool,
    close_result: Option<Result<(), String>>,
    #[cfg(test)]
    pub(super) start_fixture: Option<StartFixture>,
    pub(super) runs: Vec<BackgroundRun>,
    pub(super) note: Option<BackgroundNote>,
    save_note: Option<String>,
    pub(super) last_opened_id: Option<String>,
    pub(super) last_stopped_id: Option<String>,
    pub(super) last_shown_mission_id: Option<String>,
    pub(super) setup_requested: bool,
    // Earlier O52 tests inject an obsolete split read to exercise cancellation.
    // Real looks now carry the sole manager for the whole operation.
    #[cfg(test)]
    pub(super) agents_answer: Option<std::sync::mpsc::Receiver<Vec<ClaudeCliOutput>>>,
    stopping: std::collections::HashSet<RunIdentity>,
    removing: std::collections::HashSet<RunIdentity>,
    #[cfg(test)]
    terminal_fixture: Option<Vec<TerminalRequest>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct RunIdentity {
    id: String,
    started_at: String,
    folder: String,
    account: Option<String>,
}

impl From<&BackgroundRun> for RunIdentity {
    fn from(run: &BackgroundRun) -> Self {
        Self {
            id: run.id.clone(),
            started_at: run.started_at.clone(),
            folder: run.folder.clone(),
            account: run.account.clone(),
        }
    }
}

impl RunIdentity {
    fn current<'a>(&self, panel: &'a Panel) -> Option<&'a BackgroundRun> {
        self.in_list(&panel.runs)
    }

    fn in_list<'a>(&self, runs: &'a [BackgroundRun]) -> Option<&'a BackgroundRun> {
        runs.iter().find(|run| {
            run.id == self.id && run.started_at == self.started_at
                && run.folder == self.folder && run.account == self.account
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TerminalRequest {
    args: Vec<String>,
    cwd: String,
    account: Option<String>,
}

type NativeWatcher = BackgroundRuns<native::NativeBackgroundHost>;
struct BackgroundStart {
    origin: crate::send_away::Origin,
}

enum BackgroundWork {
    Look,
    Start(StartBackgroundRequest),
    Stop(RunIdentity),
    Remove(RunIdentity),
    #[cfg(test)]
    FinishOldLook(Vec<ClaudeCliOutput>),
}

enum BackgroundOutcome {
    Looked,
    Started(StartBackgroundOutcome),
    Stopped(RunIdentity, Option<bool>),
    Removed(RunIdentity, Option<bool>),
}

struct BackgroundWorker {
    start: bool,
    answer: std::sync::mpsc::Receiver<(NativeWatcher, BackgroundOutcome)>,
}

#[cfg(test)]
type StartFixture = Arc<dyn Fn(StartBackgroundRequest) -> StartBackgroundOutcome + Send + Sync>;

pub(super) const DESCRIPTION: &str =
    "Keeps working on this computer even if you close Locust. Claude Code runs it, and you answer its questions there";
pub(super) const PLACEHOLDER: &str = "Say what Claude should keep working on…";
const NOT_REACHED: &str = "Claude Code could not be reached. Nothing was sent.";

/// Composer.tsx:2430 filters absent callbacks; App.tsx:10980–10993 only provides
/// this one for a local Claude route outside of the active comparison.
pub(super) fn offered(s: &State) -> bool {
    s.data.is_some() && !s.demo && !pages::is(s, pages::Page::Compare)
        && composer_target(s).is_some_and(|target| {
            target.pick(s).and_then(|pick| pick.runtime.as_deref())
                .or(target.teammate.runtime.as_deref())
                .unwrap_or_else(|| default_composer_runtime(s)) == "claude"
        })
}

pub(super) fn chosen(s: &State) -> bool {
    s.background_runs.composer_on && offered(s)
}

pub(super) fn pending(s: &State) -> bool {
    s.background_runs.start.is_some()
}

pub(super) fn choose(s: &mut State, on: bool) {
    s.background_runs.composer_on = on && offered(s);
    if s.background_runs.composer_on {
        s.background_runs.open = true;
    }
}

/// App.tsx:5062–5089 and main/index.ts:6090–6120. Run Claude's local background
/// launcher and return its receipt, not a normal mission flight. The same
/// manager returns to the poll, so no second writer works on its file.
pub(super) fn send(s: &mut State, tx: &mut Tx, typed: &str) -> bool {
    if !chosen(s) {
        return false;
    }
    if pending(s) || s.sending.is_pending() || s.flight.is_some() || crate::send_away::blocks_send(s) {
        return true;
    }
    let prompt = composer::with_attachments(typed, &s.attached);
    if prompt.trim().is_empty() || prompt.encode_utf16().count() > native::MAX_PROMPT_LENGTH {
        s.composer_note = Some("A background turn needs a message.".into());
        return true;
    }
    let Some(folder) = s.home.folder_path.clone().filter(|path| !path.is_empty()) else {
        s.composer_note = Some("Choose a folder first. Nothing was sent.".into());
        return true;
    };
    let Some(target) = composer_target(s) else { return true };
    let mode = locust_core::approval::Mode::parse(&target.mode(s, "claude"));
    use locust_core::approval::Mode;
    let sandbox = match mode {
        Some(Mode::Auto) => BackgroundSandbox::FullAccess,
        Some(Mode::AcceptEdits | Mode::ApproveEach) => BackgroundSandbox::WorkspaceWrite,
        _ => BackgroundSandbox::ReadOnly,
    };
    let pick = target.pick(s);
    let owner = (!target.fresh_home() && target.teammate.id != LEDGER_TARGET)
        .then(|| target.teammate.id.clone());
    let conversation = target.ledger.and_then(|pane| pane.snapshot.turn_metas.last())
        .filter(|meta| meta.runtime == "claude").map(|meta| meta.mission_id.clone());
    let model = pick.map(|pick| pick.model.clone())
        .or_else(|| target.fresh_account_default("claude").map(str::to_owned))
        .or_else(|| target.teammate.model.clone());
    // App.tsx:5066 sends the listed effort only if the chosen model offers it.
    let effort = pick.and_then(|pick| pick.effort.clone()).filter(|effort| {
        s.models.values().flatten().filter(|catalogue| catalogue.runtime == "claude")
            .flat_map(|catalogue| &catalogue.models)
            .any(|entry| model.as_deref() == Some(entry.id.as_str()) && entry.efforts.contains(effort))
    });
    let request = StartBackgroundRequest {
        prompt,
        folder, sandbox, ask_each: mode == Some(Mode::ApproveEach), conversation,
        teammate_id: owner,
        model: model.filter(|model| model != locust_core::models::ACCOUNT_DEFAULT),
        effort,
        account: pick.and_then(|pick| pick.account.clone())
            .unwrap_or_else(|| (!target.fresh_home()).then(|| target.teammate.account.clone()).flatten()),
    };
    let Some(draft_key) = conversation_draft_key(s) else { return true };
    setup(s);
    if s.background_runs.closing || s.background_runs.owner_lost
        || (s.background_runs.watcher.is_none() && s.background_runs.worker.is_none())
    {
        s.composer_note = Some(NOT_REACHED.into());
        return true;
    }
    #[cfg(test)]
    if s.background_runs.agents_answer.take().is_some()
        && let Some(watcher) = s.background_runs.watcher.as_mut()
    {
        watcher.abandon_poll();
    }

    // A look or a card action may own the manager now. The request and its
    // own draft are captured here, not read again from a different box.
    let origin = crate::send_away::Origin {
        draft_key, queue_key: None, words: typed.to_owned(), files: Some(std::mem::take(&mut s.attached)),
        carried: Default::default(),
    };
    s.background_runs.start = Some(BackgroundStart { origin });
    s.background_runs.waiting.push_back(BackgroundWork::Start(request));
    s.background_runs.open = true;
    s.draft.clear();
    s.composer_note = None;
    s.draft_return_note = None;
    start_next(s, tx);
    true
}

/// Creates the watcher once at window startup and resumes any persisted open background runs.
pub(super) fn setup(s: &mut State) {
    let panel = &s.background_runs;
    if panel.watcher.is_some() || panel.worker.is_some() || pending(s) || panel.owner_lost || panel.closing {
        return;
    }
    let Some(store) = s.data.as_ref() else { return };
    let mut watcher = native::background_runs_for(store);
    watcher.resume();
    s.background_runs.runs = watcher.list();
    s.background_runs.save_note = watcher.save_problem().map(str::to_owned);
    s.background_runs.watcher = Some(watcher);
}

/// Give the one manager to the next operation, including disk replacement
/// and catch-up/Stop, not just the CLI read. The worker cannot overwrite a
/// newer list, and failure to spawn leaves the manager in the window.
fn start_next(s: &mut State, tx: &mut Tx) {
    let panel = &mut s.background_runs;
    if panel.worker.is_some() {
        tx.wake_after(AGENTS_ANSWER_CHECK);
        return;
    }
    if panel.closing || panel.owner_lost { return; }
    loop {
        let Some(work) = panel.waiting.pop_front() else { return; };
        let Some(watcher) = panel.watcher.take() else {
            panel.waiting.push_front(work);
            return;
        };
        let is_start = matches!(&work, BackgroundWork::Start(_));
        let (give, take) = std::sync::mpsc::channel::<(NativeWatcher, BackgroundWork)>();
        let (send, answer) = std::sync::mpsc::channel();
        #[cfg(test)]
        let fixture = panel.start_fixture.clone();
        let spawned = std::thread::Builder::new().name("locust-background-work".into()).spawn(move || {
            let Ok((mut watcher, work)) = take.recv() else { return };
            let outcome = match work {
                BackgroundWork::Look => {
                    let _ = watcher.poll_once();
                    BackgroundOutcome::Looked
                }
                BackgroundWork::Start(request) => {
                    #[cfg(test)]
                    let outcome = if let Some(fixture) = fixture { fixture(request) } else { watcher.start(request) };
                    #[cfg(not(test))]
                    let outcome = watcher.start(request);
                    BackgroundOutcome::Started(outcome)
                }
                BackgroundWork::Stop(run) => {
                    let valid = run.in_list(&watcher.list()).is_some_and(|r| background_is_live(r.state));
                    let answer = valid.then(|| watcher.stop(&run.id));
                    BackgroundOutcome::Stopped(run, answer)
                }
                BackgroundWork::Remove(run) => {
                    let valid = run.in_list(&watcher.list()).is_some_and(|r| !background_is_live(r.state));
                    let answer = valid.then(|| watcher.dismiss(&run.id));
                    BackgroundOutcome::Removed(run, answer)
                }
                #[cfg(test)]
                BackgroundWork::FinishOldLook(answers) => {
                    let _ = watcher.finish_poll(&answers);
                    BackgroundOutcome::Looked
                }
            };
            let _ = send.send((watcher, outcome));
        });
        let (watcher, work) = if spawned.is_err() {
            (watcher, work)
        } else {
            match give.send((watcher, work)) {
                Ok(()) => {
                    panel.worker = Some(BackgroundWorker { start: is_start, answer });
                    tx.wake_after(AGENTS_ANSWER_CHECK);
                    return;
                }
                Err(error) => error.0,
            }
        };
        // Nothing entered that worker. Do not silently lose the action or
        // discard/reload its manager; report a definite, unstarted failure.
        panel.watcher = Some(watcher);
        match work {
            BackgroundWork::Start(_) => {
                let origin = panel.start.take().map(|start| start.origin);
                panel.note = Some(BackgroundNote { text: NOT_REACHED.into(), set_up: false });
                if let Some(origin) = origin {
                    crate::send_away::return_draft(s, &origin, NOT_REACHED);
                }
                return;
            }
            BackgroundWork::Stop(run) => {
                panel.stopping.remove(&run);
                panel.note = Some(BackgroundNote { text: STOP_FAILED.into(), set_up: false });
            }
            BackgroundWork::Remove(run) => {
                panel.removing.remove(&run);
                panel.note = Some(BackgroundNote { text: REMOVE_FAILED.into(), set_up: false });
            }
            _ => {}
        }
    }
}

const STOP_FAILED: &str = "That background turn could not be stopped. It may still be working.";
const REMOVE_FAILED: &str = "That background turn could not be removed from the list.";
const LOST_WORKER: &str = "Locust could not confirm the background action. Check Claude Code before trying again.";

fn apply_answer(s: &mut State, mut watcher: NativeWatcher, outcome: BackgroundOutcome) -> bool {
    let panel = &mut s.background_runs;
    let mut changed = false;
    let start = match outcome {
        BackgroundOutcome::Started(outcome) => Some(outcome),
        BackgroundOutcome::Stopped(run, result) => {
            if result == Some(true) {
                panel.last_stopped_id = Some(run.id.clone());
            } else {
                panel.stopping.remove(&run);
                if result == Some(false) {
                    panel.note = Some(BackgroundNote { text: STOP_FAILED.into(), set_up: false });
                }
            }
            changed = true;
            None
        }
        BackgroundOutcome::Removed(run, result) => {
            panel.removing.remove(&run);
            if result == Some(false) {
                panel.note = Some(BackgroundNote { text: REMOVE_FAILED.into(), set_up: false });
            }
            changed = true;
            None
        }
        BackgroundOutcome::Looked => None,
    };
    let latest = watcher.list();
    let save_note = watcher.save_problem().map(str::to_owned);
    changed |= panel.runs != latest || panel.save_note != save_note;
    panel.runs = latest;
    panel.save_note = save_note;
    panel.stopping.retain(|key| {
        panel.runs.iter().any(|run| background_is_live(run.state) && RunIdentity::from(run) == *key)
    });
    panel.watcher = Some(watcher);
    if let Some(outcome) = start {
        let origin = panel.start.take().map(|start| start.origin);
        match outcome {
            StartBackgroundOutcome::Started(run) => {
                // Keep the admitted run at the front of the displayed list,
                // as before. The manager's durable list is unchanged.
                panel.runs.retain(|row| row.id != run.id);
                panel.runs.insert(0, run);
                panel.note = None;
                panel.composer_on = false;
                panel.next_poll_at = 0.0;
            }
            StartBackgroundOutcome::Refused { message, needs_trust } => {
                panel.note = Some(BackgroundNote { text: message.clone(), set_up: needs_trust });
                if let Some(origin) = origin {
                    crate::send_away::return_draft(s, &origin, &message);
                }
            }
        }
        changed = true;
    }
    changed
}

/// The manager's outcome is unknown on a disconnected worker. Never reload
/// a second copy or retry a captured launch whose result was lost.
fn worker_lost(s: &mut State, started: bool) {
    let panel = &mut s.background_runs;
    panel.owner_lost = true;
    panel.waiting.clear();
    panel.stopping.clear();
    panel.removing.clear();
    panel.note = Some(BackgroundNote { text: LOST_WORKER.into(), set_up: false });
    if let Some(start) = panel.start.take() {
        let why = if started { LOST_WORKER } else { NOT_REACHED };
        crate::send_away::return_draft(s, &start.origin, why);
    }
}

/// Polls the worker's reply without waiting; it alone applied the entire
/// look (begin/ask/finish), Start, Stop or Remove and all associated receipts.
pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if s.background_runs.closing { return false; }
    let mut changed = false;
    if let Some(worker) = &s.background_runs.worker {
        use std::sync::mpsc::TryRecvError;
        match worker.answer.try_recv() {
            Ok((watcher, outcome)) => {
                s.background_runs.worker = None;
                changed |= apply_answer(s, watcher, outcome);
            }
            Err(TryRecvError::Empty) => {
                tx.wake_after(AGENTS_ANSWER_CHECK);
                return false;
            }
            Err(TryRecvError::Disconnected) => {
                let started = worker.start;
                s.background_runs.worker = None;
                worker_lost(s, started);
                return true;
            }
        }
    }

    setup(s);
    #[cfg(test)]
    if let Some(answer) = &s.background_runs.agents_answer {
        match answer.try_recv() {
            Ok(answers) => {
                s.background_runs.agents_answer = None;
                s.background_runs.waiting.push_back(BackgroundWork::FinishOldLook(answers));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                tx.wake_after(AGENTS_ANSWER_CHECK);
                return changed;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                s.background_runs.agents_answer = None;
                if let Some(watcher) = s.background_runs.watcher.as_mut() { watcher.abandon_poll(); }
            }
        }
    }
    let panel = &mut s.background_runs;
    if panel.waiting.is_empty() && panel.watcher.as_ref().is_some_and(|watcher| !watcher.watching().is_empty()) {
        if now < panel.next_poll_at {
            tx.wake_after(Duration::from_secs_f64(panel.next_poll_at - now));
        } else {
            panel.next_poll_at = now + POLL_INTERVAL_SECS;
            panel.waiting.push_back(BackgroundWork::Look);
        }
    }
    start_next(s, tx);
    changed
}

/// Wait for at most the remainder of the existing shutdown deadline, for
/// the operation that was already handed to the manager. No queued launch
/// or new look starts on quit. Claude's external sessions keep running.
pub(super) fn flush_for_quit(s: &mut State, deadline: std::time::Instant) -> Result<(), String> {
    if let Some(result) = &s.background_runs.close_result { return result.clone(); }
    let panel = &mut s.background_runs;
    panel.closing = true;
    let waiting = !panel.waiting.is_empty();
    let queued_start = panel.waiting.iter().any(|work| matches!(work, BackgroundWork::Start(_)));
    panel.waiting.clear();
    let unstarted = if queued_start { panel.start.take() } else { None };
    let worker = panel.worker.take();
    let owner_lost = panel.owner_lost;
    if let Some(start) = unstarted {
        crate::send_away::return_draft(s, &start.origin, "That background message did not start before Locust closed.");
    }
    let result = if let Some(worker) = worker {
        match worker.answer.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
            Ok((watcher, outcome)) => {
                apply_answer(s, watcher, outcome);
                Ok(())
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(
                "Shutdown did not finish saving the background run receipt; the turn may still be working.".into()),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(LOST_WORKER.into()),
        }
    } else if owner_lost {
        Err(LOST_WORKER.into())
    } else { Ok(()) };
    let panel = &mut s.background_runs;
    if let Some(watcher) = panel.watcher.as_mut() { watcher.dispose(); }
    let result = result.and_then(|()| panel.save_note.clone().map_or(Ok(()), Err))
        .and_then(|()| if waiting {
            Err("A queued background action did not start before Locust closed.".into())
        } else { Ok(()) });
    panel.close_result = Some(result.clone());
    result
}

/// Number of currently live background runs (for the header badge).
pub(super) fn live_count(runs: &[BackgroundRun]) -> usize {
    runs.iter().filter(|run| background_is_live(run.state)).count()
}

/// Runs ordered newest-first by `started_at` ISO timestamp, matching `BackgroundRuns.tsx`.
pub(super) fn sorted_newest_first(runs: &[BackgroundRun]) -> Vec<BackgroundRun> {
    let mut out = runs.to_vec();
    out.sort_by(|left, right| right.started_at.cmp(&left.started_at));
    out
}

/// A drawn Stop can outlive its run; do not send it to a replacement or send it twice.
fn stop_run(s: &mut State, run: &RunIdentity, tx: &mut Tx) {
    if pending(s) || s.background_runs.closing || !s.background_runs.open
        || !run.current(&s.background_runs).is_some_and(|r| background_is_live(r.state))
        || s.background_runs.stopping.contains(run)
    { return; }
    if s.background_runs.owner_lost
        || (s.background_runs.watcher.is_none() && s.background_runs.worker.is_none())
    {
        s.background_runs.note = Some(BackgroundNote { text: STOP_FAILED.into(), set_up: false });
        return;
    }
    s.background_runs.stopping.insert(run.clone());
    s.background_runs.waiting.push_back(BackgroundWork::Stop(run.clone()));
    start_next(s, tx);
}

fn launch_terminal(s: &mut State, request: TerminalRequest) -> Result<(), String> {
    use locust_core::{org_policy, runtime_terminal};
    use std::path::Path;
    let policy = org_policy::current();
    if let Some(why) = org_policy::unmetered_refusal(
        Some(&policy), "claude", None, "auto", false, request.account.is_some(),
    ) {
        return Err(why);
    }
    #[cfg(test)]
    if let Some(fixture) = &mut s.background_runs.terminal_fixture {
        fixture.push(request);
        return Ok(());
    }
    if s.demo {
        return Err("Claude Code could not be opened. The turn goes on as it was.".into());
    }
    let folder = Path::new(&request.cwd);
    if !folder.is_dir() {
        return Err("Claude Code could not be opened. The turn goes on as it was.".into());
    }
    let claude = crate::runtime::find_executable("claude")
        .map_err(|_| "Claude Code is not installed or not signed in on this computer.")?;
    let store = s.data.as_ref().ok_or("Native data folder is unavailable.")?;
    let env = native::account_launch_env(store, "claude", request.account.as_deref())?;
    let pairs: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let dir = store.attachments_dir().map_err(|e| e.to_string())?;
    let script = dir.join(format!("terminal-{}.command", native::uuid_v4().map_err(|e| e.to_string())?));
    runtime_terminal::open_with_env(&claude, &request.args, folder, &script, store, &pairs)
}

/// Electron's openBackground asks Claude to attach to this exact session, never to start or resume a new one.
fn open_run(s: &mut State, run: &RunIdentity) {
    if !s.background_runs.open
        || !run.current(&s.background_runs).is_some_and(|r| background_is_live(r.state))
        || s.background_runs.stopping.contains(run)
        || !locust_core::claude_background::is_valid_session_id(&run.id)
    {
        return;
    }
    let request = TerminalRequest {
        args: vec!["attach".into(), run.id.clone()],
        cwd: run.folder.clone(),
        account: run.account.clone(),
    };
    match launch_terminal(s, request) {
        Ok(()) => s.background_runs.last_opened_id = Some(run.id.clone()),
        Err(text) => s.background_runs.note = Some(BackgroundNote { text, set_up: false }),
    }
}

fn open_setup(s: &mut State, drawn: &BackgroundNote, folder: Option<&str>) {
    if !s.background_runs.open || s.background_runs.note.as_ref() != Some(drawn)
        || s.home.folder_path.as_deref() != folder
    {
        return;
    }
    let Some(cwd) = folder else { return };
    let request = TerminalRequest { args: Vec::new(), cwd: cwd.into(), account: None };
    let text = match launch_terminal(s, request) {
        Ok(()) => {
            s.background_runs.setup_requested = true;
            "Claude Code is open in a terminal. Answer its question about this folder, then send again.".into()
        }
        Err(text) => text,
    };
    // The request is consumed. In particular, a second press on the old control cannot open another terminal.
    s.background_runs.note = Some(BackgroundNote { text, set_up: false });
}

fn show_run(s: &mut State, run: &RunIdentity, mission: &str, tx: &mut Tx) {
    if !s.background_runs.open
        || !run.current(&s.background_runs).is_some_and(|r| {
            !background_is_live(r.state) && r.brought_in.as_deref() == Some(mission)
        })
    {
        return;
    }
    s.background_runs.last_shown_mission_id = Some(mission.to_owned());
    peer_thread::open_mission_by_id(s, mission.to_owned(), tx);
}

/// Dismisses an ended run from the watcher and panel state (live runs stay in the list).
pub(super) fn dismiss_run(s: &mut State, id: &str, tx: &mut Tx) -> bool {
    if pending(s) || s.background_runs.closing || s.background_runs.owner_lost { return false; }
    if s.background_runs.watcher.is_some() || s.background_runs.worker.is_some() {
        let Some(run) = s.background_runs.runs.iter().find(|run| run.id == id && !background_is_live(run.state)) else { return false; };
        let key = RunIdentity::from(run);
        if !s.background_runs.removing.insert(key.clone()) { return false; }
        s.background_runs.waiting.push_back(BackgroundWork::Remove(key));
        start_next(s, tx);
        return true;
    }
    dismiss_local(&mut s.background_runs, id)
}

/// Dismisses an ended run from the panel state (live runs stay in the list).
pub(super) fn dismiss_local(panel: &mut Panel, id: &str) -> bool {
    let Some(pos) = panel
        .runs
        .iter()
        .position(|run| run.id == id && !background_is_live(run.state))
    else {
        return false;
    };
    panel.runs.remove(pos);
    true
}

/// Header badge shown whenever Locust has background runs (or a background setup note) to inspect.
pub(super) fn header_badge(s: &State, p: &Palette) -> Option<El> {
    let panel = &s.background_runs;
    if panel.runs.is_empty() && panel.note.is_none() {
        return None;
    }
    let l = Look::of(p);
    let live = live_count(&panel.runs);
    let label = if live > 0 {
        format!("{TITLE} · {live} live")
    } else {
        format!("{TITLE} · {}", panel.runs.len())
    };
    Some(
        row()
            .key("background-runs-badge")
            .w_full()
            .px(12.0)
            .py(4.0)
            .gap(8.0)
            .center_y()
            .fill(p.raised)
            .border(1.0, p.hairline)
            .child(
                controls::ghost_button(&l, &label)
                    .key("background-runs-badge-button")
                    .on_press(|s: &mut State| {
                        s.background_runs.open = !s.background_runs.open;
                    }),
            ),
    )
}

/// Renders the background pane on the existing window call path. The true viewport width belongs to main.rs;
/// use the two CSS clamp bounds here rather than compute 44vw against the narrower right column.
pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    let width = if s.layout_compact.get() { 420.0 } else { 520.0 };
    view_at(s, p, width, chrono::Utc::now())
}

fn view_at(s: &State, p: &Palette, width: f32, now: chrono::DateTime<chrono::Utc>) -> Option<El> {
    let panel = &s.background_runs;
    if !panel.open {
        return None;
    }
    let l = Look::of(p);
    let newest_first = sorted_newest_first(&panel.runs);
    let gap = l.t.px("space-3"); // shell.css .lc-viewer__head / .lc-cloudtask: 6px.
    let inset = l.t.px("space-5"); // .lc-cloudtasks__list: 12px padding and gap.

    // The two hover paint channels share the CSS hover curve (shell.css:21183).
    let hover = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
    let header = row()
        .key("background-runs-head")
        .w_full()
        .gap(gap)
        .px(inset)
        .py(l.t.px("space-4"))
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
        .border_layout()
        .child(controls::glyph(&l, &icons::CLOCK, 14.0, Some(l.c("text-muted"))).key("background-runs-clock"))
        .child(
            col().gap(1.0).min_w(0.0)
                .child(text(TITLE).key("background-runs-title")
                    .font(inherited_body(&l)).color(l.c("text-primary")).truncate())
                .child(text(SUBTITLE).key("background-runs-subtitle")
                    .font(l.ty.mono.lh(l.ty.mono.size * crate::look::type_::LEADING))
                    .color(l.c("text-muted")).truncate()),
        )
        .child(el().grow(1.0))
        .child(
            row().key("background-runs-close").padding(3.0).center() // shell.css:21173–21189: 3px around the 13px ×.
                .radius(l.t.px("radius-control")).hover(l.c("bg-control")).hover_motion(hover, hover).hover_group()
                .cursor(rune::Cursor::Pointer).focusable(true).role("button").label("Close").help("Close")
                .child(controls::glyph(&l, &icons::CLOSE, 13.0, Some(l.c("text-muted")))
                    .key("background-runs-close-glyph").group_color(l.c("text-primary")))
                .on_press(|s: &mut State| {
                    s.background_runs.open = false;
                }),
        );

    let mut list = col().key("background-runs-list").w_full().grow(1.0).min_h(0.0)
        .gap(inset).px(inset).py(inset).scroll(rune::ScrollSpec { stick_bottom: false });
    if let Some(ref note) = panel.note {
        let mut note_box = col()
            .key("background-runs-note")
            .gap(l.t.px("space-4")) // shell.css:22979–22984, the notice and its setup action.
            .child(
                text(note.text.clone()).key("background-runs-problem").role("alert")
                    .font(l.ty.body.lh(l.ty.body.size * type_::LEADING)).color(l.c("amber-text")).wrap(),
            );
        if note.set_up {
            let drawn = note.clone();
            let folder = s.home.folder_path.clone();
            note_box = note_box.child(
                controls::button(&l, SETUP_LABEL, Tone::Neutral, false)
                    .self_start().key("background-runs-setup")
                    .on_press(move |s: &mut State| open_setup(s, &drawn, folder.as_deref())),
            );
        }
        list = list.child(note_box);
    }

    if let Some(ref note) = panel.save_note {
        list = list.child(
            text(note.clone()).key("background-runs-save-problem").role("alert")
                .font(l.ty.body.lh(l.ty.body.size * type_::LEADING)).color(l.c("amber-text")).wrap(),
        );
    }
    list = list.child(
        descriptive_note(&l, BACKGROUND_TRADE).key("background-runs-trade"),
    );
    if newest_first.is_empty() && panel.note.is_none() && panel.save_note.is_none() {
        list = list.child(
            descriptive_note(&l, EMPTY_NOTE).key("background-runs-empty"),
        );
    }

    for run in newest_first {
        list = list.child(run_row(s, &l, &run, now));
    }

    Some(
        col().key("background-runs-panel").role("region").label(TITLE)
            .w(width).min_w(width).h_full().min_h(0.0).fill(l.c("bg-chrome"))
            .border_sides([0.0, 0.0, 0.0, 1.0], l.c("border-hairline")).border_layout()
            .child(header).child(list),
    )
}

// .lc-cloudtasks__empty and __note (shell.css:22541–22547).
fn descriptive_note(l: &Look, words: &str) -> El {
    text(words.to_owned()).font(l.ty.body.lh(l.ty.body.size * type_::LEADING)).color(l.c("text-muted")).pretty_lines()
}

// The body and viewer's inherited line-height, shell.css:24–30.
fn inherited_body(l: &Look) -> rune::TextStyle {
    let style = crate::look::type_::BODY_INHERITED;
    style.lh(l.t.px("text-body") * crate::look::type_::LEADING)
}

fn run_row(s: &State, l: &Look, run: &BackgroundRun, now: chrono::DateTime<chrono::Utc>) -> El {
    let key = RunIdentity::from(run);
    let live = background_is_live(run.state);
    let gap = l.t.px("space-3");
    let waiting = s.background_runs.stopping.contains(&key);
    let mut actions = row().key(format!("bg-actions-{}", run.id)).gap(gap).flex_wrap();
    if live {
        let open = if run.state == BackgroundState::Blocked {
            controls::primary_button(l, OPEN_TO_ANSWER_LABEL, waiting)
        } else {
            controls::button(l, OPEN_TERMINAL_LABEL, Tone::Neutral, waiting)
        };
        let open_key = key.clone();
        actions = actions.child(
            open.key(format!("bg-open-{}", run.id))
                .on_press(move |s: &mut State| open_run(s, &open_key)),
        );
        let stop_key = key.clone();
        actions = actions.child(
            controls::button(l, STOP_LABEL, Tone::Neutral, waiting || pending(s)).key(format!("bg-stop-{}", run.id))
                .on_press_tx(move |s: &mut State, tx: &mut Tx| stop_run(s, &stop_key, tx)),
        );
    } else {
        if let Some(ref mission_id) = run.brought_in {
            let target = mission_id.clone();
            let show_key = key.clone();
            actions = actions.child(
                controls::button(l, SHOW_IN_CONVERSATION_LABEL, Tone::Neutral, false)
                    .key(format!("bg-show-{}", run.id))
                    .on_press_tx(move |s: &mut State, tx: &mut Tx| show_run(s, &show_key, &target, tx)),
            );
        }
        actions = actions.child(
            controls::button(l, REMOVE_LABEL, Tone::Neutral, pending(s) || s.background_runs.removing.contains(&key)).key(format!("bg-dismiss-{}", run.id))
                .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                    if s.background_runs.open && key.current(&s.background_runs).is_some_and(|r| !background_is_live(r.state)) {
                        dismiss_run(s, &key.id, tx);
                    }
                }),
        );
    }

    let state_color = l.c(match run.state {
        BackgroundState::Blocked | BackgroundState::Failed => "amber-text",
        _ if live => "text-secondary",
        _ => "lime-text",
    });
    let mut state_line = row().key(format!("bg-status-{}", run.id)).gap(gap).center_y();
    if live {
        let dot = el().key(format!("bg-dot-{}", run.id)).size(7.0, 7.0).radius(crate::look::shape::BACKGROUND_RUNS_RUN_ROW_BG_DOT).fill(l.c("amber"));
        let dot = if s.reduced_motion.get() {
            dot
        } else {
            dot.looping(rune::LoopSpec::opacity(crate::look::motion::BACKGROUND_RUNNING_DOT_BREATH_SECONDS, crate::look::motion::BACKGROUND_RUNNING_DOT_BREATH_DELAY_SECONDS, 0.35, 1.0).max_fps(crate::look::motion::SLOW_LOOP_FPS))
        };
        state_line = state_line.child(dot);
    }
    state_line = state_line.child(
        text(background_state_words(run)).key(format!("bg-state-{}", run.id))
            .font(l.ty.body.lh(l.ty.body.size * type_::LEADING)).color(state_color).min_w(0.0).wrap(),
    );
    if let Some(ago) = locust_core::home_team_state::ago_label(&run.started_at, now) {
        // .lc-mono changes the face, not the state row's 13px description size.
        state_line = state_line.child(
            text(format!("· {ago}")).key(format!("bg-ago-{}", run.id))
                .font(l.ty.body.mono()).color(state_color),
        );
    }

    col().key(format!("bg-card-{}", run.id)).role("region")
        .label(run.name.as_ref().unwrap_or(&run.prompt).clone())
        .w_full().gap(gap).pb(l.t.px("space-5"))
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(
            text(run.prompt.clone()).key(format!("bg-prompt-{}", run.id))
                .font(inherited_body(l)).color(l.c("text-primary")).wrap().max_lines(3),
        )
        .child(state_line)
        .child(actions)
}

#[cfg(test)]
#[path = "background_runs_port_tests.rs"]
mod port_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use locust_core::claude_background::{
        BackgroundSandbox, StartBackgroundOutcome, StartBackgroundRequest,
    };
    use std::path::PathBuf;

    fn sample_run(id: &str, state: BackgroundState, started_at: &str) -> BackgroundRun {
        BackgroundRun {
            account: None,
            id: id.into(),
            session_id: Some(format!("{id}-full")),
            folder: "/tmp/work".into(),
            prompt: format!("Prompt for {id}"),
            started_at: started_at.into(),
            conversation: Some("mission_1".into()),
            teammate_id: None,
            model: Some("haiku".into()),
            state,
            waiting_for: None,
            name: None,
            brought_in: None,
            not_brought_in: None,
        }
    }

    /// Polls through the window's main poll until the look's `claude agents` answer, asked on its own thread (O52),
    /// has been taken. Says whether any poll changed what is shown.
    fn take_agents_answer(s: &mut State) -> bool {
        let mut changed = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            changed |= crate::poll(s, 0.0, &mut Tx::default());
            if s.background_runs.worker.is_none() && s.background_runs.agents_answer.is_none() {
                return changed;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("no claude agents answer in 30 s");
    }

    // case (O52): the window's poll never waits on `claude agents`: it asks on a thread of its own and takes the
    // answer at a later poll. The fake claude holds its answer until a gate file appears; a poll that waited would
    // come back only once the watchdog opened it.
    #[test]
    fn the_poll_never_waits_on_claude_agents() {
        let (_dir, store) = crate::org::tests::temp_store();
        let folder = store.root().join("o52-folder");
        std::fs::create_dir(&folder).unwrap();
        let gate = store.root().join("o52-gate");
        let runs = [serde_json::json!({
            "id": "0b52a1fe", "folder": folder, "prompt": "measure", "startedAt": "2026-12-16T05:00:00Z", "state": "working",
        })];
        std::fs::write(store.root().join("claude-background.json"), serde_json::to_vec(&runs).unwrap()).unwrap();
        let mut watcher = native::background_runs_for_with_program(
            &store,
            "python3",
            vec![fixture_script().to_string_lossy().into_owned()],
            vec![
                ("CLAUDE_BG_AGENTS_JSON".into(), r#"[{"id":"0b52a1fe","kind":"background","state":"done"}]"#.into()),
                ("CLAUDE_BG_AGENTS_GATE".into(), gate.to_string_lossy().into_owned()),
            ],
        );
        assert_eq!(watcher.resume(), vec!["0b52a1fe"]);
        let mut s = State::default();
        s.data = Some(store.clone());
        s.background_runs.runs = watcher.list();
        s.background_runs.watcher = Some(watcher);
        let opener = gate.clone();
        let watchdog = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(8));
            let _ = std::fs::write(opener, "");
        });

        let mut tx = Tx::default();
        poll(&mut s, 0.0, &mut tx);
        assert!(!gate.exists(), "the poll came back before claude could answer");
        assert!(s.background_runs.worker.is_some(), "the look is asked on its own thread");
        assert!(s.background_runs.watcher.is_none(), "the entire manager is on that thread");
        assert!(!poll(&mut s, 0.5, &mut Tx::default()), "nothing answered yet, nothing changed");
        assert!(!gate.exists(), "a poll while the answer is due does not wait for it either");
        assert_eq!(s.background_runs.runs[0].state, BackgroundState::Working);

        std::fs::write(&gate, "").unwrap();
        let mut changed = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            changed |= poll(&mut s, 0.5, &mut Tx::default());
            if s.background_runs.worker.is_none() && s.background_runs.agents_answer.is_none() { break; }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(changed, "the answer, once there, changes what is shown");
        assert_eq!(s.background_runs.runs[0].state, BackgroundState::Done);
        watchdog.join().unwrap();
    }

    // case (O52, dot 139's breaks): a poll while claude's answer is due asks to look again within
    // AGENTS_ANSWER_CHECK, so a window nobody touches takes the answer then, not at some unrelated later wake.
    #[test]
    fn a_poll_while_the_answer_is_due_asks_to_look_again_soon() {
        let (_dir, store) = crate::org::tests::temp_store();
        let mut s = State::default();
        s.data = Some(store.clone());
        s.background_runs.watcher = Some(native::background_runs_for_with_program(
            &store, "python3", vec![fixture_script().to_string_lossy().into_owned()], vec![]));
        let (send, answer) = std::sync::mpsc::channel();
        s.background_runs.agents_answer = Some(answer);
        let mut rt = rune::Runtime::new(s, |_, _| rune::el(), (100.0, 100.0), rune::Env::new(true, 1.0));
        rt.poll = Some(|s, now, tx| poll(s, now, tx));
        rt.frame(1.0);
        assert!(rt.state.background_runs.agents_answer.is_some(), "nothing answered yet");
        let due = rt.wake_deadline().expect("a poll while the answer is due asks for a wake");
        assert!(due <= 1.0 + AGENTS_ANSWER_CHECK.as_secs_f64() + 1e-6,
                "the next look is at {due:.3} s, not within {AGENTS_ANSWER_CHECK:?} of 1.0 s");
        send.send(Vec::new()).unwrap();
        rt.frame(due);
        assert!(rt.state.background_runs.agents_answer.is_none(), "the woken poll takes the answer");
    }

    // case (O52, dot 139's breaks): a thread that dies without answering ends its look at the next poll, marks no
    // run over, and the next look is asked at its usual time.
    #[test]
    fn a_look_whose_thread_died_ends_and_the_next_one_is_asked() {
        let (_dir, store) = crate::org::tests::temp_store();
        let folder = store.root().join("o52-folder");
        std::fs::create_dir(&folder).unwrap();
        let gate = store.root().join("o52-gate");
        let runs = [serde_json::json!({
            "id": "0b52a1fe", "folder": folder, "prompt": "measure", "startedAt": "2026-12-16T05:00:00Z", "state": "working",
        })];
        std::fs::write(store.root().join("claude-background.json"), serde_json::to_vec(&runs).unwrap()).unwrap();
        let mut watcher = native::background_runs_for_with_program(
            &store,
            "python3",
            vec![fixture_script().to_string_lossy().into_owned()],
            vec![
                ("CLAUDE_BG_AGENTS_JSON".into(), r#"[{"id":"0b52a1fe","kind":"background","state":"done"}]"#.into()),
                ("CLAUDE_BG_AGENTS_GATE".into(), gate.to_string_lossy().into_owned()),
            ],
        );
        assert_eq!(watcher.resume(), vec!["0b52a1fe"]);
        let locust_core::claude_background::PollStart::Ask(_) = watcher.begin_poll() else { panic!("something to ask") };
        let mut s = State::default();
        s.data = Some(store.clone());
        s.background_runs.runs = watcher.list();
        s.background_runs.watcher = Some(watcher);
        s.background_runs.next_poll_at = 5.0;
        let (send, answer) = std::sync::mpsc::channel::<Vec<ClaudeCliOutput>>();
        drop(send);
        s.background_runs.agents_answer = Some(answer);
        assert!(s.background_runs.watcher.as_ref().unwrap().looking());

        poll(&mut s, 0.1, &mut Tx::default());
        assert!(s.background_runs.agents_answer.is_none(), "the dead thread's answer is no longer waited for");
        let watcher = s.background_runs.watcher.as_ref().unwrap();
        assert!(!watcher.looking(), "its look is over");
        assert_eq!(watcher.watching(), vec!["0b52a1fe"], "and no run is marked over");
        assert_eq!(s.background_runs.runs[0].state, BackgroundState::Working);

        poll(&mut s, 0.2, &mut Tx::default());
        assert!(s.background_runs.agents_answer.is_none(), "no new look before its time");
        poll(&mut s, 5.0, &mut Tx::default());
        assert!(s.background_runs.worker.is_some(), "the next look is asked at its time");
        assert!(s.background_runs.watcher.is_none(), "the worker owns the look's manager until completion");

        std::fs::write(&gate, "").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            poll(&mut s, 5.1, &mut Tx::default());
            if s.background_runs.worker.is_none() && s.background_runs.agents_answer.is_none() { break; }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(s.background_runs.runs[0].state, BackgroundState::Done, "and its answer lands");
    }

    // claude-background-runs.ts:89–124,137–148,227–233: finish a receipt
    // asynchronously before acting on the next snapshot.
    fn job203_fixture() -> (crate::org::tests::Temp, store::Store, State) {
        let (root, store) = crate::org::tests::temp_store();
        let rows = serde_json::json!([
            {"id":"ad39859a","folder":store.root(),"prompt":"First live","startedAt":"2026-11-28T16:00:00Z","state":"working"},
            {"id":"bc123456","folder":store.root(),"prompt":"Old finished","startedAt":"2026-11-28T15:59:00Z","state":"done","broughtIn":"mission_old"}
        ]);
        std::fs::write(store.root().join("claude-background.json"),rows.to_string()).unwrap();
        let mut watcher = native::background_runs_for_with_program(
            &store, "python3", vec![fixture_script().to_string_lossy().into_owned()],
            vec![
                ("CLAUDE_BG_AGENTS_FILE".into(),store.root().join("agents.json").to_string_lossy().into_owned()),
                ("CLAUDE_BG_CALLS_FILE".into(),store.root().join("calls.jsonl").to_string_lossy().into_owned()),
            ],
        );
        std::fs::write(store.root().join("agents.json"),
            r#"[{"id":"ad39859a","kind":"background","state":"blocked","waitingFor":"fixture"}]"#).unwrap();
        assert_eq!(watcher.resume(),vec!["ad39859a"]);
        let mut s = State::default();
        s.data = Some(store.clone());
        s.background_runs.open = true;
        s.background_runs.runs = watcher.list();
        s.background_runs.watcher = Some(watcher);
        (root,store,s)
    }

    fn job203_mount(s: State) -> rune::Runtime<State> {
        let mut rt = rune::Runtime::new(s, |s,_| {
            view_at(s,&Palette::new(true),420.0,"2026-11-28T16:02:00Z".parse().unwrap()).unwrap()
        }, (800.0,720.0),rune::Env::new(true,1.0));
        rt.frame(0.0);
        rt
    }

    fn job203_press(rt: &mut rune::Runtime<State>, key: &str) {
        let (x,y) = rt.find(key).expect("the background row control");
        rt.pointer_down(x,y);
        rt.pointer_up(x,y);
        rt.frame(0.016);
    }

    fn job203_until(rt: &mut rune::Runtime<State>, now: f64, mut done: impl FnMut(&State) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            rt.update_if(|s,tx| poll(s,now,tx));
            rt.frame(0.016);
            if done(&rt.state) { return; }
            assert!(std::time::Instant::now() < deadline, "background receipt did not arrive");
            std::thread::yield_now();
        }
    }

    #[test]
    fn job203_held_look_receipt_keeps_the_list_and_serializes_stop_then_remove() {
        let (_root,store,mut s) = job203_fixture();
        let ui = std::thread::current().id();
        let (entered, replacing) = std::sync::mpsc::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let wait = std::sync::Mutex::new(wait);
        let calls = std::sync::atomic::AtomicUsize::new(0);
        s.background_runs.watcher.as_mut().unwrap().set_receipt_replacer(Arc::new(move |from,to| {
            let call = calls.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
            let thread = std::thread::current().id();
            entered.send((call,thread)).unwrap();
            // A red implementation invokes the real replacement on the UI;
            // let it return so the witness fails without a deadlock.
            if thread != ui { wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap(); }
            std::fs::rename(from,to)
        }));
        let before = std::fs::read(store.root().join("claude-background.json")).unwrap();
        let mut rt = job203_mount(s);
        let mut observed = None;
        job203_until(&mut rt,0.0, |_| { observed = replacing.try_recv().ok(); observed.is_some() });
        let (call,thread) = observed.unwrap();
        assert_eq!(call,0);
        assert_ne!(thread,ui,"look receipt must not run on the window");
        assert_eq!(rt.state.background_runs.runs[0].state,BackgroundState::Working);
        assert_eq!(std::fs::read(store.root().join("claude-background.json")).unwrap(),before);
        job203_press(&mut rt,"bg-stop-ad39859a");
        job203_press(&mut rt,"bg-dismiss-bc123456");
        assert!(rt.find("bg-card-bc123456").is_some(),"last saved list remains drawn");
        let log = std::fs::read_to_string(store.root().join("calls.jsonl")).unwrap();
        assert_eq!(log.lines().count(),1,"Stop waits for the same manager, not a second owner");

        release.send(()).unwrap();
        let mut second = None;
        job203_until(&mut rt,0.1, |_| { second = replacing.try_recv().ok(); second.is_some() });
        let (call,thread) = second.unwrap();
        assert_eq!(call,1,"Remove is next receipt after the look");
        assert_ne!(thread,ui,"Remove receipt must not run on the window");
        assert!(rt.find("bg-card-bc123456").is_some());
        let calls = std::fs::read_to_string(store.root().join("calls.jsonl")).unwrap();
        let args = calls.lines().map(|line|serde_json::from_str::<Vec<String>>(line).unwrap()).collect::<Vec<_>>();
        assert_eq!(args,vec![vec!["agents".to_owned(),"--json".into(),"--all".into()],vec!["stop".into(),"ad39859a".into()]]);

        release.send(()).unwrap();
        job203_until(&mut rt,0.2,|s|s.background_runs.runs.len()==1);
        assert_eq!(rt.state.background_runs.runs[0].state,BackgroundState::Blocked);
        let rows: serde_json::Value = serde_json::from_slice(&std::fs::read(store.root().join("claude-background.json")).unwrap()).unwrap();
        assert_eq!(rows.as_array().unwrap().len(),1);
        assert_eq!(rows[0]["id"],"ad39859a");
        assert_eq!(rows[0]["state"],"blocked");
    }

    #[test]
    fn job203_transient_receipt_retry_stays_on_the_same_worker() {
        let (_root,store,mut s)=job203_fixture();
        let ui=std::thread::current().id();
        let (entered,replacing)=std::sync::mpsc::channel();
        let (release,wait)=std::sync::mpsc::channel();
        let wait=std::sync::Mutex::new(wait);
        let attempts=std::sync::atomic::AtomicUsize::new(0);
        s.background_runs.watcher.as_mut().unwrap().set_receipt_replacer(Arc::new(move |from,to| {
            let call=attempts.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
            let thread=std::thread::current().id();
            entered.send((call,thread)).unwrap();
            if call==0 { return Err(std::io::ErrorKind::PermissionDenied.into()); }
            if thread!=ui { wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap(); }
            std::fs::rename(from,to)
        }));
        let mut rt=job203_mount(s);
        let mut first=None;
        job203_until(&mut rt,0.0, |_| { first=replacing.try_recv().ok(); first.is_some() });
        let (call,thread)=first.unwrap();
        assert_eq!(call,0);
        assert_ne!(thread,ui);
        let mut second=None;
        job203_until(&mut rt,0.0, |_| { second=replacing.try_recv().ok(); second.is_some() });
        assert_eq!(second.unwrap(),(1,thread),"the transient retry uses the same worker");
        assert_eq!(rt.state.background_runs.runs[0].state,BackgroundState::Working);
        release.send(()).unwrap();
        job203_until(&mut rt,0.1,|s|s.background_runs.runs[0].state==BackgroundState::Blocked);
        let calls=std::fs::read_to_string(store.root().join("calls.jsonl")).unwrap();
        assert_eq!(calls.lines().count(),1,"retrying a receipt never reruns Claude");
    }

    #[test]
    fn job203_failed_receipt_note_is_separate_and_clears_only_on_later_success() {
        let (_root,store,mut s) = job203_fixture();
        let failures = std::sync::atomic::AtomicUsize::new(0);
        s.background_runs.watcher.as_mut().unwrap().set_receipt_replacer(Arc::new(move |from,to| {
            if failures.fetch_add(1,std::sync::atomic::Ordering::SeqCst)==0 {
                return Err(std::io::Error::other("fixture receipt refusal"));
            }
            std::fs::rename(from,to)
        }));
        s.background_runs.note = Some(BackgroundNote{text:"Other notice".into(),set_up:false});
        let mut rt = job203_mount(s);
        const WARNING: &str = "A background run goes on outside Locust, but Locust could not write it down.";
        job203_until(&mut rt,0.0,|s|s.background_runs.runs[0].state==BackgroundState::Blocked);
        assert_eq!(rt.state.background_runs.note.as_ref().unwrap().text,"Other notice");
        assert!(words(&rt).contains(WARNING));
        assert!(words(&rt).contains("Other notice"));
        // An unchanged look does not write anything and cannot clear the warning.
        std::fs::write(store.root().join("agents.json"),
            r#"[{"id":"ad39859a","kind":"background","state":"blocked","waitingFor":"fixture"}]"#).unwrap();
        job203_until(&mut rt,5.0,|s|s.background_runs.worker.is_none());
        assert!(words(&rt).contains(WARNING),"a read without a receipt does not clear a save warning");
        // Take a different, later saved list: the Remove persists the actual blocked run too.
        job203_press(&mut rt,"bg-dismiss-bc123456");
        job203_until(&mut rt,5.1,|s|s.background_runs.runs.len()==1);
        // What goes is still drawn while it fades.
        for _ in 0..40 { rt.frame(0.016); }
        assert!(!words(&rt).contains(WARNING));
        assert_eq!(rt.state.background_runs.note.as_ref().unwrap().text,"Other notice");
        assert!(words(&rt).contains("Other notice"));
        let rows: serde_json::Value = serde_json::from_slice(&std::fs::read(store.root().join("claude-background.json")).unwrap()).unwrap();
        assert_eq!(rows[0]["state"],"blocked");
    }

    #[test]
    fn job203_start_captured_during_a_look_waits_for_that_same_manager() {
        let (_root,store,mut s) = job203_fixture();
        s.engine = Some(Kind::Native);
        s.teammates.push(Teammate {
            id:"tm_wren".into(),name:"Wren".into(),role:"Code".into(),runtime:Some("claude".into()),
            model:Some("haiku".into()),account:None,busy:false,runs_in:"ask".into(),
            folder:Some(store.root().to_string_lossy().into_owned()),
        });
        s.home.folder_path = Some(store.root().to_string_lossy().into_owned());
        s.conversations.insert("tm_wren".into(),Conversation::default());
        s.background_runs.composer_on = true;
        s.draft.replace_text("My captured background message");
        let (started,launches) = std::sync::mpsc::channel();
        s.background_runs.start_fixture = Some(Arc::new(move |request| {
            started.send(request.prompt.clone()).unwrap();
            StartBackgroundOutcome::Started(BackgroundRun {
                account:None,id:"background-fixture".into(),session_id:None,folder:request.folder,
                prompt:request.prompt,started_at:"2026-11-28T16:05:00Z".into(),conversation:None,
                teammate_id:None,model:None,state:BackgroundState::Working,waiting_for:None,name:None,
                brought_in:None,not_brought_in:None,
            })
        }));
        let (entered,replacing) = std::sync::mpsc::channel();
        let (release,wait) = std::sync::mpsc::channel();
        let wait = std::sync::Mutex::new(wait);
        let count = std::sync::atomic::AtomicUsize::new(0);
        s.background_runs.watcher.as_mut().unwrap().set_receipt_replacer(Arc::new(move |from,to| {
            if count.fetch_add(1,std::sync::atomic::Ordering::SeqCst)==0 {
                entered.send(()).unwrap();
                wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            }
            std::fs::rename(from,to)
        }));
        let mut rt=job203_mount(s);
        job203_until(&mut rt,0.0, |_| replacing.try_recv().is_ok());
        rt.update(|s,tx| { assert!(send(s,tx,"My captured background message")); });
        assert!(pending(&rt.state));
        assert!(rt.state.background_runs.watcher.is_none(),"Start cannot reload a second manager while Look holds it");
        assert!(launches.try_recv().is_err(),"it has not reached the host yet");
        rt.state.draft.replace_text("Next untouched draft");
        release.send(()).unwrap();
        job203_until(&mut rt,0.1,|s|!pending(s));
        assert_eq!(launches.recv_timeout(Duration::from_secs(30)).unwrap(),"My captured background message");
        assert!(launches.try_recv().is_err(),"the captured start executes once");
        assert_eq!(rt.state.draft.text,"Next untouched draft");
        assert!(rt.state.background_runs.runs.iter().any(|run|run.id=="background-fixture"));
        let _=flush_for_quit(&mut rt.state,std::time::Instant::now()+Duration::from_secs(6));
    }

    #[test]
    fn job203_stop_does_not_wait_on_the_cli_and_the_second_press_cannot_repeat_it() {
        let (_root,store,mut s) = job203_fixture();
        let entered = store.root().join("stop-entered");
        let release = store.root().join("stop-release");
        let finished = store.root().join("stop-finished");
        // A local fake process, held by a file rather than a scheduler delay.
        let script = r#"import os,sys,time
from pathlib import Path
assert sys.argv[1:] == ['stop','ad39859a']
with Path(os.environ['ENTERED']).open('a') as f: f.write('stop\n')
until=time.monotonic()+30
while not Path(os.environ['RELEASE']).exists() and time.monotonic()<until:
    time.sleep(.01)
Path(os.environ['FINISHED']).touch()
sys.exit(0 if Path(os.environ['RELEASE']).exists() else 1)
"#;
        let mut watcher = native::background_runs_for_with_program(&store,"python3",
            vec!["-c".into(),script.into()],vec![
                ("ENTERED".into(),entered.to_string_lossy().into_owned()),
                ("RELEASE".into(),release.to_string_lossy().into_owned()),
                ("FINISHED".into(),finished.to_string_lossy().into_owned()),
            ]);
        s.background_runs.runs = watcher.list();
        // No watch registered in this fixture; only the Stop is outstanding.
        s.background_runs.watcher = Some(watcher);
        let mut rt = job203_mount(s);
        job203_press(&mut rt,"bg-stop-ad39859a");
        assert!(!finished.exists(),"the Stop control returns before Claude answers");
        job203_until(&mut rt,0.0, |_|entered.exists());
        assert!(!finished.exists());
        assert!(rt.state.background_runs.last_stopped_id.is_none(),"no success before the genuine answer");
        job203_press(&mut rt,"bg-stop-ad39859a");
        std::fs::write(&release,"").unwrap();
        job203_until(&mut rt,0.1,|s|s.background_runs.last_stopped_id.as_deref()==Some("ad39859a"));
        assert_eq!(std::fs::read_to_string(&entered).unwrap().lines().count(),1);
        assert!(rt.state.background_runs.runs.iter().any(|r|r.id=="ad39859a"));
        assert!(rt.state.background_runs.worker.is_none());
    }

    #[test]
    fn job203_orphaned_folder_receipt_also_waits_off_the_window() {
        let (_root,store,mut s) = job203_fixture();
        let gone = store.root().join("vanished-worktree");
        std::fs::create_dir_all(&gone).unwrap();
        let path = store.root().join("claude-background.json");
        let mut rows: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        rows[0]["folder"] = serde_json::json!(gone);
        std::fs::write(&path,rows.to_string()).unwrap();
        let mut watcher = native::background_runs_for_with_program(&store,"python3",
            vec![fixture_script().to_string_lossy().into_owned()],vec![]);
        assert_eq!(watcher.resume(),vec!["ad39859a"]);
        s.background_runs.runs = watcher.list();
        std::fs::remove_dir(&gone).unwrap();
        let ui = std::thread::current().id();
        let (entered,replacing) = std::sync::mpsc::channel();
        let (release,wait) = std::sync::mpsc::channel();
        let wait = std::sync::Mutex::new(wait);
        watcher.set_receipt_replacer(Arc::new(move |from,to| {
            let thread = std::thread::current().id();
            entered.send(thread).unwrap();
            if thread != ui { wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap(); }
            std::fs::rename(from,to)
        }));
        s.background_runs.watcher = Some(watcher);
        let mut rt = job203_mount(s);
        let mut observed = None;
        job203_until(&mut rt,0.0, |_| { observed = replacing.try_recv().ok(); observed.is_some() });
        assert_ne!(observed.unwrap(),ui,"beginning the look writes the orphaned receipt off-thread too");
        assert_eq!(rt.state.background_runs.runs[0].state,BackgroundState::Working);
        release.send(()).unwrap();
        job203_until(&mut rt,0.1,|s|s.background_runs.runs[0].state==BackgroundState::Failed);
        assert!(rt.state.background_runs.watcher.as_ref().unwrap().watching().is_empty());
        assert!(!poll(&mut rt.state,99.0,&mut Tx::default()),"there is nothing left to watch");
        assert!(rt.state.background_runs.worker.is_none());
    }

    #[test]
    fn job203_quit_takes_the_outstanding_receipt_without_starting_a_queued_action() {
        // on_quit disposes global hosts; keep this witness isolated.
        const CHILD: &str = "LOCUST_JOB203_BACKGROUND_QUIT_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let (_root,store) = crate::org::tests::temp_store();
            let name = format!("{}::job203_quit_takes_the_outstanding_receipt_without_starting_a_queued_action",
                module_path!().split_once("::").unwrap().1);
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact",&name,"--test-threads=1","--nocapture"])
                .env(CHILD,"1")
                .env("LOCUST_NATIVE_DATA",store.root())
                .env("HOME",store.root().join("home"))
                .env("XDG_CONFIG_HOME",store.root().join("config"))
                .env("APPDATA",store.root().join("appdata"))
                .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped())
                .spawn().unwrap();
            let deadline = std::time::Instant::now()+Duration::from_secs(30);
            loop {
                if child.try_wait().unwrap().is_some() { break; }
                if std::time::Instant::now()>=deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("the isolated background quit witness did not finish");
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let output=child.wait_with_output().unwrap();
            let stdout=String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && stdout.contains("1 passed"),"{stdout}\n{}",String::from_utf8_lossy(&output.stderr));
            return;
        }
        let (_root,store,mut s) = job203_fixture();
        let (entered,replacing) = std::sync::mpsc::channel();
        let (release,wait) = std::sync::mpsc::channel();
        let wait=std::sync::Mutex::new(wait);
        s.background_runs.watcher.as_mut().unwrap().set_receipt_replacer(Arc::new(move |from,to| {
            entered.send(()).unwrap();
            wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            std::fs::rename(from,to)
        }));
        let mut rt=job203_mount(s);
        job203_until(&mut rt,0.0, |_| replacing.try_recv().is_ok());
        job203_press(&mut rt,"bg-dismiss-bc123456");
        // The only already-admitted worker may finish, including its save.
        // The queued removal must not be admitted as another during shutdown.
        release.send(()).unwrap();
        crate::on_quit(&mut rt.state,&mut Tx::default());
        assert!(rt.state.background_runs.worker.is_none(),"the actual quit took the receipt");
        assert!(rt.state.background_runs.watcher.is_some(),"the sole manager returned");
        let rows: serde_json::Value=serde_json::from_slice(&std::fs::read(store.root().join("claude-background.json")).unwrap()).unwrap();
        assert_eq!(rows[0]["state"],"blocked");
        assert_eq!(rows.as_array().unwrap().len(),2,"another action cannot start on quit");
        assert!(rt.state.background_runs.close_result.as_ref().unwrap().is_err(),"the unsent action is reported");
    }

    #[test]
    fn job203_quit_deadline_never_waits_again_or_starts_an_unsent_operation() {
        let (_root,store,mut s)=job203_fixture();
        let (entered,replacing)=std::sync::mpsc::channel();
        let (release,wait)=std::sync::mpsc::channel();
        let (saved,finished)=std::sync::mpsc::channel();
        let wait=std::sync::Mutex::new(wait);
        s.background_runs.watcher.as_mut().unwrap().set_receipt_replacer(Arc::new(move |from,to| {
            entered.send(()).unwrap();
            wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            let result=std::fs::rename(from,to);
            saved.send(()).unwrap();
            result
        }));
        let mut rt=job203_mount(s);
        job203_until(&mut rt,0.0, |_|replacing.try_recv().is_ok());
        let first=flush_for_quit(&mut rt.state,std::time::Instant::now()).unwrap_err();
        assert!(first.contains("Shutdown did not finish"));
        assert_eq!(flush_for_quit(&mut rt.state,std::time::Instant::now()+Duration::from_secs(30)).unwrap_err(),first);
        assert!(!poll(&mut rt.state,99.0,&mut Tx::default()));
        assert!(rt.state.background_runs.worker.is_none());
        assert_eq!(rt.state.background_runs.runs[0].state,BackgroundState::Working);
        release.send(()).unwrap();
        finished.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(std::fs::read_to_string(store.root().join("claude-background.json")).unwrap().contains("blocked"));
    }

    // Electron claude-background-runs.ts:89–101 lets the run go on when its file cannot be written. The window says so
    // once the look that met it is taken, and does not count the same words as a change again.
    #[test]
    fn a_look_whose_record_cannot_be_written_says_so_in_the_window() {
        let (_dir, store) = crate::org::tests::temp_store();
        let folder = store.root().join("unwritten-folder");
        std::fs::create_dir(&folder).unwrap();
        let file = store.root().join("claude-background.json");
        let runs = [serde_json::json!({
            "id": "0b52a1fe", "folder": folder, "prompt": "measure", "startedAt": "2026-12-16T05:00:00Z", "state": "working",
        })];
        std::fs::write(&file, serde_json::to_vec(&runs).unwrap()).unwrap();
        let mut watcher = native::background_runs_for_with_program(
            &store,
            "python3",
            vec![fixture_script().to_string_lossy().into_owned()],
            vec![("CLAUDE_BG_AGENTS_JSON".into(), r#"[{"id":"0b52a1fe","kind":"background","state":"done"}]"#.into())],
        );
        assert_eq!(watcher.resume(), vec!["0b52a1fe"]);
        // A folder with something in it stands where the file goes: no replacement can land on it.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        std::fs::write(file.join("in-the-way"), "").unwrap();
        let mut s = State::default();
        s.data = Some(store.clone());
        s.background_runs.runs = watcher.list();
        s.background_runs.watcher = Some(watcher);

        poll(&mut s, 0.0, &mut Tx::default());
        assert!(s.background_runs.save_note.is_none(), "nothing has failed yet");
        let mut changed = false;
        for _ in 0..1000 {
            changed |= poll(&mut s, 0.5, &mut Tx::default());
            if s.background_runs.worker.is_none() { break; }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(changed);
        assert_eq!(s.background_runs.runs[0].state, BackgroundState::Done, "the run itself is still followed");
        let note = s.background_runs.save_note.as_deref().expect("the window says its record was not written");
        assert!(note.contains("goes on") && note.contains("could not write"), "{note}");
        assert!(!poll(&mut s, 0.6, &mut Tx::default()), "the same words are not a new change");
    }

    fn fixture_script() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("scripts")
            .join("fixtures")
            .join("claude-bg.py")
    }

    fn words(rt: &rune::Runtime<State>) -> String {
        rt.elements()
            .iter()
            .filter_map(|e| e.text.clone().or(e.label.clone()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn background_runs_panel_sorts_newest_first_counts_live_and_renders_states() {
        let mut s = State::default();
        let p = Palette::new(true);
        assert!(view(&s, &p).is_none());
        assert!(header_badge(&s, &p).is_none());

        let mut blocked = sample_run("ad39859a", BackgroundState::Blocked, "2026-10-06T22:00:00Z");
        blocked.waiting_for = Some("permission prompt".into());
        let mut done = sample_run("bc123456", BackgroundState::Done, "2026-10-06T22:05:00Z");
        done.brought_in = Some("mission_back".into());

        s.background_runs.open = true;
        s.background_runs.runs = vec![blocked.clone(), done.clone()];
        s.background_runs.note = Some(BackgroundNote {
            text: "Claude Code has not been told to trust this folder.".into(),
            set_up: true,
        });

        assert_eq!(live_count(&s.background_runs.runs), 1);
        let ordered = sorted_newest_first(&s.background_runs.runs);
        assert_eq!(ordered[0].id, "bc123456");
        assert_eq!(ordered[1].id, "ad39859a");

        // Panel and header badge render when open/populated.
        assert!(header_badge(&s, &p).is_some());
        assert!(view(&s, &p).is_some());

        // Live run cannot be dismissed; finished run can.
        assert!(!dismiss_local(&mut s.background_runs, "ad39859a"));
        assert_eq!(s.background_runs.runs.len(), 2);
        assert!(dismiss_local(&mut s.background_runs, "bc123456"));
        assert_eq!(s.background_runs.runs.len(), 1);
        assert_eq!(s.background_runs.runs[0].id, "ad39859a");
    }

    // case: apps/desktop/src/main/claude-background-runs.ts:126–145 (c29efbfd1);
    // Native must still apply that listing if the oldest recorded working folder disappeared.
    #[test]
    fn a_missing_first_background_folder_does_not_hide_a_later_finished_run() {
        let (_dir, store) = crate::org::tests::temp_store();
        let gone = store.root().join("old-worktree");
        let existing = store.root().join("current-worktree");
        std::fs::create_dir(&gone).unwrap();
        std::fs::create_dir(&existing).unwrap();
        let record = |id: &str, folder: &std::path::Path, started_at: &str| serde_json::json!({
            "id": id, "folder": folder, "prompt": format!("Prompt for {id}"),
            "startedAt": started_at, "state": "working",
        });
        let runs = [record("ad39859a", &gone, "2026-10-06T22:00:00Z"),
                    record("bc123456", &existing, "2026-10-06T22:05:00Z")];
        std::fs::write(store.root().join("claude-background.json"), serde_json::to_vec(&runs).unwrap()).unwrap();
        let mut watcher = native::background_runs_for_with_program(
            &store,
            "python3",
            vec![fixture_script().to_string_lossy().into_owned()],
            vec![("CLAUDE_BG_AGENTS_JSON".into(),
                  r#"[{"id":"ad39859a","kind":"background","state":"working"},{"id":"bc123456","kind":"background","state":"done"}]"#.into())],
        );
        assert_eq!(watcher.resume(), vec!["ad39859a", "bc123456"]);
        std::fs::remove_dir(&gone).unwrap();
        let mut s = State::default();
        s.browser.initialized = true;
        s.data = Some(store.clone());
        s.background_runs.open = true;
        s.background_runs.runs = watcher.list();
        s.background_runs.watcher = Some(watcher);
        let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update_if(|s, tx| crate::poll(s, 0.0, tx));
        // `claude agents` answers on its own thread (O52): the look ends at the poll that takes its answer.
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            if rt.state.background_runs.worker.is_none() && rt.state.background_runs.agents_answer.is_none() { break; }
            std::thread::sleep(std::time::Duration::from_millis(10));
            rt.update_if(|s, tx| crate::poll(s, 0.0, tx));
        }
        rt.frame(0.05);
        assert_eq!(rt.state.background_runs.runs[1].state, BackgroundState::Done,
                   "the other run must turn Done at the first look");
        assert!(words(&rt).contains("The run's folder is no longer available."),
                "the orphaned row must explain why it cannot be watched");
        assert_eq!(live_count(&rt.state.background_runs.runs), 0,
                   "the missing folder must not leave a phantom live row");
        assert!(rt.state.background_runs.watcher.as_ref().unwrap().watching().is_empty(),
                "the missing folder must not keep the poll armed");
        let mut reopened = native::background_runs_for(&store);
        assert!(reopened.resume().is_empty(), "a restart must not retry the missing folder");
        assert_eq!(reopened.list()[0].not_brought_in.as_deref(),
                   Some("The run's folder is no longer available."));
    }

    #[test]
    fn background_run_from_fake_claude_shows_in_window_through_main_poll() {
        let (_dir, store) = crate::org::tests::temp_store();
        let script = fixture_script();
        assert!(script.exists(), "fixture script missing: {}", script.display());
        let agents_file = store.root().join("fake-agents.json");
        let calls_file = store.root().join("fake-calls.jsonl");
        std::fs::write(
            &agents_file,
            r#"[{"id":"ad39859a","kind":"background","state":"blocked","waitingFor":"permission prompt"}]"#,
        )
        .expect("write fake agents");

        // Start a run through native::background_runs_for_with_program using the fake script.
        let mut watcher = native::background_runs_for_with_program(
            &store,
            "python3",
            vec![script.to_string_lossy().into_owned()],
            vec![
                (
                    "CLAUDE_BG_AGENTS_FILE".to_string(),
                    agents_file.to_string_lossy().into_owned(),
                ),
                (
                    "CLAUDE_BG_CALLS_FILE".to_string(),
                    calls_file.to_string_lossy().into_owned(),
                ),
            ],
        );
        let started = watcher.start(StartBackgroundRequest {
            prompt: "Run the release checklist.".into(),
            folder: store.root().to_string_lossy().into_owned(),
            sandbox: BackgroundSandbox::ReadOnly,
            ask_each: false,
            conversation: None,
            teammate_id: None,
            model: Some("haiku".into()),
            effort: None,
            account: None,
        });
        assert!(matches!(started, StartBackgroundOutcome::Started(_)));

        // Verify setup() loads persisted runs via native::background_runs_for(store).
        let mut boot_state = State::default();
        boot_state.data = Some(store.clone());
        setup(&mut boot_state);
        assert!(boot_state.background_runs.watcher.is_some());
        assert_eq!(boot_state.background_runs.runs.len(), 1);
        assert_eq!(boot_state.background_runs.runs[0].id, "ad39859a");

        // Wire the fake-script watcher into a window State and drive it through main::poll + main::view.
        let mut s = State::default();
        s.data = Some(store.clone());
        s.background_runs.watcher = Some(watcher);
        assert!(take_agents_answer(&mut s));
        // Calling setup() or poll() again must NOT recreate the watcher or reload from disk.
        std::fs::write(store.root().join("claude-background.json"), "[]").expect("clear file");
        setup(&mut s);
        let _ = crate::poll(&mut s, 1.0, &mut Tx::default());
        assert_eq!(s.background_runs.runs.len(), 1);
        assert_eq!(s.background_runs.runs[0].state, BackgroundState::Blocked);
        assert_eq!(
            s.background_runs.runs[0].waiting_for.as_deref(),
            Some("permission prompt")
        );

        // Verify the exact argv sent to the fake claude script (one --bg start, one agents --json --all poll).
        let recorded: Vec<Vec<String>> = std::fs::read_to_string(&calls_file)
            .expect("calls log")
            .lines()
            .map(|line| serde_json::from_str(line).expect("json argv"))
            .collect();
        assert_eq!(
            recorded,
            vec![
                vec![
                    "--bg".to_string(),
                    "--permission-mode".to_string(),
                    "plan".to_string(),
                    "--model".to_string(),
                    "haiku".to_string(),
                    "--".to_string(),
                    "Run the release checklist.".to_string(),
                ],
                vec![
                    "agents".to_string(),
                    "--json".to_string(),
                    "--all".to_string(),
                ],
            ]
        );

        // Render the real main window: header badge is drawn before the panel is opened.
        let mut rt = rune::Runtime::new(
            s,
            crate::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let initial_words = words(&rt);
        assert!(
            initial_words.contains("In the background · 1 live"),
            "expected header badge in window, got:\n{initial_words}"
        );
        assert!(
            !initial_words.contains("Run the release checklist."),
            "panel should stay closed until opened"
        );

        // Click the header badge button to open the panel and verify the run card is drawn.
        let (x, y) = rt
            .find("background-runs-badge-button")
            .expect("header badge button on screen");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        let open_words = words(&rt);
        assert!(
            open_words.contains("Run the release checklist."),
            "expected prompt in open panel, got:\n{open_words}"
        );
        assert!(
            open_words.contains("Waiting for you (permission prompt). Open it to answer."),
            "expected blocked state words in open panel, got:\n{open_words}"
        );
        assert!(
            open_words.contains("Open it to answer"),
            "expected Open it to answer action in open panel, got:\n{open_words}"
        );
    }
}
