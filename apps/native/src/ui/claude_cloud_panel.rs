//! Claude's cloud panel (`CloudTasks.tsx`): beside the conversation, what was sent to the cloud from this folder.
//! CLAUDE'S CLOUD SAYS WHAT IT WORKS ON (0.545): a folder that is not on GitHub is said to start with no project, before
//! a send, with the person's folders that are on GitHub one click away. Codex's environment is not Claude's concern.
//!
//! Reached from the composer's chat type menu (Cloud, offered while a Claude model is picked), as Electron's App.tsx
//! does: choosing it opens this panel beside the conversation and reads where a send would go, and the start form
//! gains the organization environment field. A send with Cloud on starts a Claude cloud session instead of a turn.
//! Under them, Claude's session rows (`ClaudeCloudSessions`, one `CloudWatch` each); Codex's task rows wait.

use super::*;
use locust_core::claude_cloud::{
    ClaudeCloud, ClaudeCloudAnswer, ClaudeCloudReading, ClaudeCloudSession, CloudChoice, CloudReads, CloudSendResult,
};
use crate::look::{controls::{Look, Tone, button, glyph}, icons};
use locust_core::cloud_watch::{cloud_updated_label, CloudWatch, WatchStep, WatchStop};
use std::collections::{HashMap, HashSet};
use locust_core::store::Store;
use std::sync::Mutex;

pub(super) const TITLE: &str = "Cloud tasks";
const CHECKING: &str = "Checking your other folders…";
const FOLDERS_THAT_ARE: &str = "Your folders that are:";
const NONE_ON_GITHUB: &str =
    "None of the folders Locust knows is on GitHub yet. Push this project to GitHub, or open one that is.";

/// Where a send from here would go (`PublicCloudWhere`).
#[derive(Clone, Debug, Default)]
pub(crate) struct CloudWhere {
    pub folder_name: Option<String>,
    pub repo: Option<String>,
    pub branch: Option<String>,
}

/// One of the person's folders that is on GitHub (`PublicCloudFolder`).
#[derive(Clone, Debug)]
pub(crate) struct CloudFolder {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub path: String,
    /// Whether Codex Cloud has an environment for it.
    pub environment_ready: bool,
}

/// Claude's cloud, when a Claude model is picked or a session was sent from this folder.
#[derive(Clone, Debug, Default)]
pub(crate) struct ClaudeSide {
    pub picked: bool,
    pub sessions: Vec<ClaudeCloudSession>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Panel {
    pub place: Option<CloudWhere>,
    /// None while Locust is still asking which folders are on GitHub.
    pub folders: Option<Vec<CloudFolder>>,
    pub claude: Option<ClaudeSide>,
    /// Codex Cloud tasks sent from this folder.
    pub codex_tasks: usize,
}

impl Panel {
    fn claude_picked(&self) -> bool {
        self.claude.as_ref().is_some_and(|c| c.picked)
    }

    /// Codex's warnings are about Codex Cloud: not said while Claude's is the one picked, unless Codex tasks are here.
    fn codex_side(&self) -> bool {
        !self.claude_picked() || self.codex_tasks > 0
    }

    pub(super) fn title(&self) -> String {
        if self.claude_picked() {
            return "Claude’s cloud".into();
        }
        match &self.place {
            Some(CloudWhere { repo: Some(repo), branch, .. }) => match branch {
                Some(branch) => format!("{repo} · {branch}"),
                None => repo.clone(),
            },
            _ => "Codex Cloud".into(),
        }
    }

    /// What is said when this folder is not on GitHub; None when it is, or when nothing here is about to be sent.
    pub(super) fn not_on_github(&self) -> Option<String> {
        let place = self.place.as_ref()?;
        if place.repo.is_some() || !(self.codex_side() || self.claude_picked()) {
            return None;
        }
        let name = place.folder_name.as_deref().unwrap_or("This folder");
        Some(if self.claude_picked() && !self.codex_side() {
            format!(
                "{name} is not on GitHub. Claude’s cloud works on a copy of a GitHub repository, so a task sent from here \
                 starts with no project. Open a folder that is on GitHub to work on it there."
            )
        } else {
            format!(
                "{name} is not on GitHub. A cloud task runs on a copy of a GitHub repository in Codex Cloud, not on this \
                 computer, so it needs a folder that is on GitHub."
            )
        })
    }

    /// A folder's repository, with Codex's missing environment said only on Codex's side.
    pub(super) fn repo_line(&self, folder: &CloudFolder) -> String {
        if folder.environment_ready || !self.codex_side() {
            folder.repo.clone()
        } else {
            format!("{} · no cloud environment", folder.repo)
        }
    }
}

/// What makes the window's `ClaudeCloud`; None is this computer's Claude Code (`claude_cloud::on_this_computer`).
pub(crate) type MakeClaude = Arc<dyn Fn(&Store, Arc<CloudReads>) -> ClaudeCloud<'static> + Send + Sync>;

/// What a read off the window's thread brought.
enum Answer {
    Where { folder: String, place: CloudWhere, folders: Vec<CloudFolder>, sessions: Vec<ClaudeCloudSession>, environment: Option<String> },
    /// A session read in its own worktree (Show what it did, Check again, or the watch).
    Read { id: String, reading: ClaudeCloudReading },
    Applied { id: String, result: CloudSendResult },
    Sent { id: String, result: CloudSendResult },
    Home { result: CloudSendResult, known: bool },
    Terminal { id: String, result: CloudSendResult },
    /// None means the worker ended without an answer, not a definite refusal.
    Started { result: Option<ClaudeCloudAnswer> },
}

/// The exact originating box, not the one showing when a worker answers.
struct StartOrigin {
    target: composer::DraftTarget,
    profile: std::path::PathBuf,
    folder: String,
    teammate: String,
    visit: u64,
    departed: bool,
    words: String,
    files: Vec<String>,
    /// A row's own Send lends the composer its temporary words; it does not own the person's draft.
    consume_box: bool,
}

impl StartOrigin {
    fn in_profile(&self, s: &State) -> bool {
        s.data.as_ref().is_some_and(|store| store.root() == self.profile)
    }

    fn key(&self, s: &State) -> String { s.drafts.resolved(&self.target) }

    fn here(&self, s: &State) -> bool {
        self.in_profile(s)
            && crate::composer_wiring::conversation_draft_key(s).as_deref() == Some(self.key(s).as_str())
    }

    fn same_place(&self, s: &State) -> bool {
        self.here(s) && folder(s).as_deref() == Some(self.folder.as_str())
            && teammate(s).is_some_and(|mate| mate.id == self.teammate)
            // A named conversation survives visits. A pending alias does not
            // prove the same unnamed project/box after a navigation.
            && (!self.key(s).starts_with("pending:") || (!self.departed && self.visit == s.page_visit))
    }
}

/// One session row's own state (`ClaudeCloudRow`'s hooks).
#[derive(Default)]
pub(crate) struct Row {
    /// Tell it more.
    pub(crate) draft: TextEdit,
    pub(crate) sending: bool,
    /// The line said under the row.
    pub(crate) said: Option<String>,
    pub(crate) reading: Option<ClaudeCloudReading>,
    pub(crate) checking: bool,
    pub(crate) applying: bool,
    pub(crate) applied: bool,
    opening_terminal: bool,
    /// What it did is shown.
    pub(crate) expanded: bool,
    // CloudTasks.tsx:350–355: each expanded row owns its minute clock.
    age_due: Option<f64>,
    age_mount_wake: bool,
    age_ms: Option<i64>,
    /// The row's watch while Watch is on; None once it stops.
    pub(crate) watch: Option<CloudWatch>,
    /// The read under way was asked for by the watch, which takes what it brings.
    watch_waiting: bool,
}

/// Claude's cloud in the window (App.tsx's `cloudOn`, `cloudPanel`, `claudeCloud` and `cloudEnvironment`).
#[derive(Default)]
pub(crate) struct Cloud {
    /// Cloud is the chat type: the next send goes to Claude's cloud. One message's choice, not a state the box stays
    /// in (0.505): another conversation, or a send, sets it back.
    pub(crate) on: bool,
    /// The teammate it was chosen for.
    pub(crate) on_for: Option<String>,
    /// The panel beside the conversation.
    pub(crate) open: bool,
    pub(crate) panel: Panel,
    /// The environment field's words, for `environment_folder` only.
    pub(crate) environment: TextEdit,
    pub(crate) environment_folder: Option<String>,
    /// The words as last read or set back: anything else was typed, and a later read leaves it alone.
    pub(crate) environment_read: String,
    /// The one ledger of reads under way, shared by every `ClaudeCloud` the window makes.
    pub(crate) reads: Arc<CloudReads>,
    inbox: Arc<Mutex<Vec<Answer>>>,
    starting: Option<StartOrigin>,
    /// One window-local held receipt per ambiguous start. Never retry it merely because time passed.
    unanswered: Vec<(StartOrigin, &'static str)>,
    pub(crate) make: Option<MakeClaude>,
    /// Each session row's state, by the session's id; gone with the panel, as Electron's rows unmount.
    pub(crate) rows: HashMap<String, Row>,
    /// The line over the rows (Bring it home's answer).
    pub(crate) note: Option<String>,
    /// The window's clock at its last poll, in milliseconds: what a watch starts from.
    pub(crate) now_ms: u64,
    /// Codex Cloud tasks in this panel (`src/ui/cloud_tasks.rs`).
    pub(crate) codex: crate::cloud_tasks::CodexCloud,
}

/// The conversation's teammate.
fn teammate(s: &State) -> Option<&Teammate> {
    composer_target(s).map(|target| target.teammate)
}

/// The agent and model the box would send on: the one picked for this turn, else the teammate's own.
fn route(s: &State) -> Option<(String, String, Option<String>)> {
    let mate = teammate(s)?;
    let pick = composer_pick_for(s, &mate.id);
    let runtime = pick.and_then(|p| p.runtime.clone()).or(mate.runtime.clone())?;
    let model = pick.map(|p| p.model.clone()).or(mate.model.clone()).unwrap_or_else(|| "account-default".into());
    Some((runtime, model, pick.and_then(|p| p.effort.clone())))
}

/// Claude's cloud is what Cloud means while a Claude model is picked (0.538).
pub(super) fn claude_picked(s: &State) -> bool {
    route(s).is_some_and(|(runtime, _, _)| runtime == "claude")
}

/// The folder a send from here starts in: the teammate's own, else the one Locust has open.
fn folder(s: &State) -> Option<String> {
    teammate(s).and_then(|mate| mate.folder.clone()).or_else(|| s.home.folder_path.clone())
}

fn git_in(args: &[&str], cwd: &std::path::Path) -> Result<locust_core::cloud_tasks::Ran, String> {
    let out = std::process::Command::new("git").args(args).current_dir(locust_core::child_paths::ordinary(cwd).map_err(|e|e.to_string())?).output().map_err(|e| e.to_string())?;
    Ok(locust_core::cloud_tasks::Ran::new(
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    ))
}

/// Where a send would go, the person's folders that are on GitHub, this folder's sessions and its saved environment,
/// read off the window's thread (App.tsx's `cloudWhere`, `cloudFolders`, `listClaudeCloud`, `getClaudeCloudEnvironment`).
pub(super) fn refresh(s: &mut State) {
    crate::cloud_tasks::refresh(s);
    let (Some(store), Some(here)) = (s.data.clone(), folder(s)) else { return };
    let make = s.cloud.make.clone();
    let reads = s.cloud.reads.clone();
    let inbox = s.cloud.inbox.clone();
    let wake = s.send_waker.clone();
    std::thread::spawn(move || {
        let claude = match &make {
            Some(make) => make(&store, reads),
            None => locust_core::claude_cloud::on_this_computer(&store, reads),
        };
        let on = locust_core::cloud_tasks::folder_on_github(std::path::Path::new(&here), &git_in);
        let place = CloudWhere { folder_name: Some(locust_core::folders::folder_name(&here)), repo: on.repo, branch: on.branch };
        let folders = locust_core::folders::list(&store)
            .unwrap_or_default()
            .into_iter()
            .filter(|known| known.path != here && std::path::Path::new(&known.path).is_dir())
            .filter_map(|known| {
                let ran = git_in(&["remote", "get-url", "origin"], std::path::Path::new(&known.path)).ok()?;
                let repo = (ran.code == 0).then(|| locust_core::cloud_tasks::github_repo_of(ran.stdout.trim())).flatten()?;
                // Whether Codex Cloud has an environment is Codex's question, asked on its side.
                Some(CloudFolder { id: known.id, name: known.name, repo, path: known.path, environment_ready: true })
            })
            .collect();
        let answer = Answer::Where { sessions: claude.list(&here), environment: claude.environment(&here), folder: here, place, folders };
        inbox.lock().unwrap_or_else(|e| e.into_inner()).push(answer);
        // The window sleeps until something wakes it.
        if let Some(wake) = wake { wake(); }
    });
}

/// The chat type menu's Cloud (Composer.tsx's `cloud.onMode`): on, it opens the panel and reads where a send goes.
pub(super) fn choose(s: &mut State, on: bool) {
    s.cloud.on = on;
    if !on {
        return;
    }
    s.cloud.on_for = teammate(s).map(|mate| mate.id.clone());
    s.cloud.open = true;
    refresh(s);
}

/// What came back from off the window's thread, and Cloud set back once the conversation or the agent changes.
pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let now_ms = (now.max(0.0) * 1000.0) as u64;
    s.cloud.now_ms = now_ms;
    // A closed panel's rows are gone, their watches with them (Electron unmounts them).
    if !s.cloud.open && !s.cloud.rows.is_empty() {
        s.cloud.rows.clear();
        changed = true;
    }
    changed |= tick_watches(s, now_ms);
    // Each watch's next read is a timer of its own: nothing else wakes an idle window for it.
    if let Some(next) = s.cloud.rows.values().filter_map(|row| row.watch.as_ref()?.next_wake()).min() {
        tx.wake_after(Duration::from_millis(next.saturating_sub(now_ms).max(1)));
    }
    if s.cloud.on && (teammate(s).map(|mate| mate.id.clone()) != s.cloud.on_for || !claude_picked(s)) {
        s.cloud.on = false;
        changed = true;
    }
    let landed: Vec<Answer> = std::mem::take(&mut *s.cloud.inbox.lock().unwrap_or_else(|e| e.into_inner()));
    for answer in landed {
        match answer {
            Answer::Where { folder: there, place, folders, sessions, environment } => {
                if folder(s).as_deref() != Some(there.as_str()) {
                    continue;
                }
                s.cloud.panel.place = Some(place);
                s.cloud.panel.folders = Some(folders);
                s.cloud.panel.claude = Some(ClaudeSide { picked: claude_picked(s), sessions });
                let typed = s.cloud.environment_folder.as_deref() == Some(there.as_str())
                    && s.cloud.environment.text != s.cloud.environment_read;
                if !typed {
                    let saved = environment.unwrap_or_default();
                    s.cloud.environment.replace_text(saved.clone());
                    s.cloud.environment_read = saved;
                    s.cloud.environment_folder = Some(there);
                }
            }
            Answer::Read { id, reading } => {
                let Some(row) = s.cloud.rows.get_mut(&id) else { continue };
                row.checking = false;
                row.applied = false;
                if std::mem::take(&mut row.watch_waiting) {
                    let stopped = row.watch.as_mut().and_then(|watch| watch.read(now_ms, Some(reading.clone()))).and_then(|(_, stop)| stop);
                    if let Some(stop) = stopped {
                        row.watch = None;
                        row.said = Some(watch_stopped(stop).into());
                    }
                }
                row.reading = Some(reading);
            }
            Answer::Applied { id, result } => {
                let Some(row) = s.cloud.rows.get_mut(&id) else { continue };
                row.applying = false;
                match result {
                    CloudSendResult::Ok => {
                        row.applied = true;
                        row.said = Some(APPLIED.into());
                    }
                    CloudSendResult::Err { message } => row.said = Some(message),
                }
            }
            Answer::Sent { id, result } => {
                let Some(row) = s.cloud.rows.get_mut(&id) else { continue };
                row.sending = false;
                match result {
                    CloudSendResult::Ok => {
                        row.draft.clear();
                        row.said = Some(SENT.into());
                    }
                    CloudSendResult::Err { message } => row.said = Some(message),
                }
            }
            Answer::Terminal { id, result } => {
                let Some(row) = s.cloud.rows.get_mut(&id) else { continue };
                row.opening_terminal = false;
                row.said = Some(match result {
                    CloudSendResult::Ok => TERMINAL_OPENED.into(),
                    CloudSendResult::Err { message } => message,
                });
            }
            Answer::Started { result } => finish_start(s, result),
            Answer::Home { result, known } => {
                s.cloud.note = Some(match result {
                    CloudSendResult::Ok if known => HOME_KNOWN.into(),
                    CloudSendResult::Ok => HOME_UNKNOWN.into(),
                    CloudSendResult::Err { message } => message,
                });
            }
        }
        changed = true;
    }
    changed |= crate::cloud_tasks::poll(s, now);
    changed |= tick_age(s, now, tx);
    changed
}

/// The same mount as the window's beside slot (main.rs:3968–3969,4029).
/// A row hidden by the background panel or the file viewer is not a live
/// minute clock, even though the state can still remember its reading.
fn tick_age(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    const EVERY: f64 = 60.0;
    let file_viewer_shown = (crate::pages::is(s, crate::pages::Page::Conversation) && s.compare.file_column.is_none()
        || crate::compare_view::column_viewer_shown(s)) && crate::reply_actions::viewer_in_slot(s);
    let visible = tx.shown() && s.cloud.open && !s.background_runs.open && !file_viewer_shown;
    let drawn: HashSet<_> = if visible {
        s.cloud.panel.claude.as_ref().map(|side| side.sessions.iter().map(|session| session.id.as_str()).collect()).unwrap_or_default()
    } else {
        HashSet::new()
    };
    let mut changed = false;
    for (id, row) in &mut s.cloud.rows {
        if !row.expanded || !drawn.contains(id.as_str()) {
            row.age_due = None;
            row.age_mount_wake = false;
            row.age_ms = None;
            continue;
        }
        let next = match row.age_due {
            Some(due) if now < due - 1e-6 => continue,
            Some(due) => due + (1.0 + ((now - due) / EVERY).max(0.0).floor()) * EVERY,
            None => now + EVERY,
        };
        let stamp = (crate::label_wall_seconds(now) * 1000.0).round() as i64;
        changed |= row.age_ms.replace(stamp) != Some(stamp);
        row.age_due = Some(next);
        tx.wake_after(Duration::from_secs_f64((next - now).max(0.0)));
    }
    changed
}

/// The environment typed for this folder; empty for another folder's.
fn environment_here(s: &State) -> String {
    if s.cloud.environment_folder.is_some() && s.cloud.environment_folder == folder(s) {
        s.cloud.environment.text.trim().to_owned()
    } else {
        String::new()
    }
}

/// The Claude start form's cloud part: the organization environment field, only while Cloud is on with a Claude
/// model picked (Composer.tsx: `cloud.on && cloud.where === 'claude'`).
pub(super) fn start_form(s: &State, p: &Palette) -> Option<El> {
    if !s.cloud.on || !claude_picked(s) {
        return None;
    }
    let shown = if s.cloud.environment_folder.is_some() && s.cloud.environment_folder == folder(s) {
        s.cloud.environment.clone()
    } else {
        TextEdit::default()
    };
    Some(environment_field(
        &shown,
        |s: &mut State| {
            if s.cloud.environment_folder != folder(s) {
                s.cloud.environment.clear();
                s.cloud.environment_read.clear();
                s.cloud.environment_folder = folder(s);
            }
            &mut s.cloud.environment
        },
        p,
    ))
}

const STARTING: &str = "Starting the Cloud task…";
const START_UNKNOWN: &str = locust_core::claude_cloud::UNCONFIRMED_START_MESSAGE;
const STARTED_UNMATCHED: &str = "The cloud task started, but this draft could not be matched to it. Check before sending again.";

fn unknown_start(message: &str) -> Option<&'static str> {
    use locust_core::claude_cloud::UNCONFIRMED_WINDOW_MESSAGE;
    match message {
        START_UNKNOWN => Some(START_UNKNOWN),
        UNCONFIRMED_WINDOW_MESSAGE => Some(UNCONFIRMED_WINDOW_MESSAGE),
        _ => None,
    }
}

/// The exact originating box stays held even after the user changes mode.
pub(super) fn pending_here(s: &State) -> bool {
    s.cloud.starting.as_ref().is_some_and(|origin| origin.here(s))
        || s.cloud.unanswered.iter().any(|(origin, _)| unanswered_here(origin, s))
}

/// A start whose answer is not known holds back the words it took, not every later request in that box: once the box
/// holds other words, they are a new request.
fn unanswered_here(origin: &StartOrigin, s: &State) -> bool {
    origin.here(s) && s.draft.text == origin.words
}

pub(super) fn starting_here(s: &State) -> bool {
    s.cloud.starting.as_ref().is_some_and(|origin| origin.here(s))
}

pub(super) fn pending_note(s: &State) -> Option<&'static str> {
    if starting_here(s) { Some(STARTING) }
    else { s.cloud.unanswered.iter().find(|(origin, _)| unanswered_here(origin, s)).map(|(_, note)| *note) }
}

/// The temporary box for a button's own words was restored by the caller.
/// Its receipt must never consume the actual draft, even if the words happen to match.
pub(super) fn start_belongs_to_row(s: &mut State) {
    if let Some(origin) = s.cloud.starting.as_mut() { origin.consume_box = false; }
}

/// Capture navigation at the actual draft switch, even if the person returns
/// before the worker's next poll. An unresolved pending alias is not a named
/// conversation and can be reused by another fresh box.
pub(super) fn leaving_box(s: &mut State, previous: Option<&str>) {
    let leaving = s.cloud.starting.as_ref().is_some_and(|origin| {
        let key = origin.key(s);
        key.starts_with("pending:") && previous == Some(key.as_str())
    });
    if leaving && let Some(origin) = s.cloud.starting.as_mut() { origin.departed = true; }
}

fn finish_start(s: &mut State, result: Option<ClaudeCloudAnswer>) {
    let Some(origin) = s.cloud.starting.take() else { return };
    if !origin.in_profile(s) {
        // Never land a receipt in another data folder.
        match result {
            Some(ClaudeCloudAnswer::Ok { .. }) => s.cloud.unanswered.push((origin, STARTED_UNMATCHED)),
            Some(ClaudeCloudAnswer::Err { message }) => {
                if let Some(note) = unknown_start(&message) { s.cloud.unanswered.push((origin, note)); }
            }
            _ => s.cloud.unanswered.push((origin, START_UNKNOWN)),
        }
        return;
    }
    let key = origin.key(s);
    let same = origin.same_place(s);
    match result {
        Some(ClaudeCloudAnswer::Ok { session }) => {
            if folder(s).as_deref() == Some(origin.folder.as_str()) {
                let picked = claude_picked(s);
                let side = s.cloud.panel.claude.get_or_insert_with(|| ClaudeSide { picked, sessions: Vec::new() });
                side.sessions.retain(|one| one.id != session.id);
                side.sessions.insert(0, session);
            }
            if same {
                s.cloud.open = true;
                s.cloud.on = false;
                if origin.consume_box && s.draft.text == origin.words && s.attached == origin.files {
                    s.draft.clear();
                    s.attached.clear();
                }
                s.send_refusals.remove(&key);
            } else if origin.consume_box {
                // Pending keys are not conversation identities when parked. Never
                // guess which project's unnamed box should lose its words.
                if key.starts_with("pending:") || origin.here(s) {
                    s.cloud.unanswered.push((origin, STARTED_UNMATCHED));
                } else {
                    s.drafts.consume_exact(&key, &origin.words, &origin.files);
                }
            }
        }
        Some(ClaudeCloudAnswer::Err { message }) => {
            if let Some(note) = unknown_start(&message) {
                s.cloud.unanswered.push((origin, note));
            } else {
                // This is a definite refusal. Its words never left the box.
                s.send_refusals.insert(key, message);
            }
        }
        _ => {
            // A lost reply is not permission for another start. Keep the original
            // packet and address held, with a note visible only for that box.
            s.cloud.unanswered.push((origin, START_UNKNOWN));
        }
    }
}

/// App.tsx:5113–5123 awaits one startClaudeCloud answer. Native asks the
/// same existing service on a worker, keeping the originating draft until its
/// receipt; no retry, no new launch path.
pub(super) fn send(s: &mut State, typed: &str) -> bool {
    if !s.cloud.on || !claude_picked(s) { return false; }
    if pending_here(s) { return true; }
    // Preserve the old single-launch owner. A different box may have its own
    // local Send while this one is outstanding, but not a second cloud launch.
    if s.cloud.starting.is_some() {
        if let Some(key) = crate::composer_wiring::conversation_draft_key(s) {
            s.send_refusals.insert(key, STARTING.into());
        }
        return true;
    }
    let (Some((_, model, effort)), Some(here), Some(store), Some(key), Some(teammate_id)) =
        (route(s), folder(s), s.data.clone(), crate::composer_wiring::conversation_draft_key(s),
            teammate(s).map(|mate| mate.id.clone())) else {
        s.composer_note = Some("That could not be sent to the cloud.".into());
        return true;
    };
    let effort = effort.filter(|effort| {
        s.models.values().flatten().filter(|m| m.runtime == "claude").flat_map(|m| &m.models).any(|m| m.id == model && m.efforts.contains(effort))
    });
    let environment = environment_here(s);
    let choice = CloudChoice { model: Some(model), effort, environment: (!environment.is_empty()).then_some(environment) };
    let target = s.drafts.destination(key.clone());
    s.send_refusals.remove(&key);
    s.composer_note = None;
    s.cloud.starting = Some(StartOrigin {
        target, profile: store.root().to_owned(), folder: here.clone(), teammate: teammate_id.clone(),
        visit: s.page_visit, departed: false, words: s.draft.text.clone(), files: s.attached.clone(), consume_box: true,
    });
    let (make, reads, inbox, wake) = (s.cloud.make.clone(), s.cloud.reads.clone(), s.cloud.inbox.clone(), s.send_waker.clone());
    let typed = typed.to_owned();
    #[cfg(test)]
    let policy = locust_core::org_policy::current();
    let spawned = std::thread::Builder::new().spawn(move || {
        #[cfg(test)]
        locust_core::org_policy::use_policy_on_this_thread(Some(policy));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let claude = match &make {
                Some(make) => make(&store, reads),
                None => locust_core::claude_cloud::on_this_computer(&store, reads),
            };
            claude.start(&here, &typed, Some(&teammate_id), Some(&choice))
        })).ok();
        inbox.lock().unwrap_or_else(|e| e.into_inner()).push(Answer::Started { result });
        if let Some(wake) = wake { wake(); }
    });
    if spawned.is_err() {
        // No worker was created, so no launch could have gone through.
        finish_start(s, Some(ClaudeCloudAnswer::Err { message: "That could not be sent to the cloud.".into() }));
    }
    true
}

/// The panel beside the conversation (App.tsx: after the background panel, `cloudPanel && screen === 'workroom'`).
pub(super) fn beside(s: &State, p: &Palette) -> Option<El> {
    if !s.cloud.open || s.background_runs.open {
        return None;
    }
    let mut panel = s.cloud.panel.clone();
    panel.codex_tasks = s.cloud.codex.tasks.len();
    if (!claude_picked(s) || panel.codex_tasks > 0)
        && let Some(folders) = &s.cloud.codex.folders
    {
        panel.folders = Some(folders.clone());
    }
    if (!claude_picked(s) || panel.place.is_none())
        && let Some(place) = &s.cloud.codex.place
    {
        panel.place = Some(place.clone());
    }
    if let Some(side) = panel.claude.as_mut() {
        side.picked = claude_picked(s);
    }
    let l = Look::of(p);
    // CloudTasks.tsx:86–101, shell.css:20900–20902,22530–22551. The outer app owns the
    // viewport; the fraction here is relative to the pane row, bounded by the viewer's token limits.
    // Rune paints border_sides without reserving the CSS border's space.
    let mut list = col().key("cloud-tasks-scroll").grow(1.0).min_h(0.0).w_full()
        .padding(l.t.px("space-5")).gap(l.t.px("space-5"))
        .scroll(ScrollSpec { stick_bottom: false });
    list = list.children(crate::cloud_tasks::problem_view(s, p))
        .children(sessions_view(s, p))
        .children(elsewhere(&panel, &l))
        .children(crate::cloud_tasks::view(s, p));
    Some(col().key("cloud-tasks-beside").role("complementary").label(TITLE)
        .w_frac(0.44).min_w(420.0).max_w(520.0).h_full().pl(1.0)
        .fill(l.c("bg-chrome")).border_sides([0.0, 0.0, 0.0, 1.0], l.c("border-hairline"))
        .child(panel_head(&panel, &l)).child(list))
}

const INTRO: &str = "Describe a task and send it. Claude does the work on Anthropic\u{2019}s machines, not this computer. Show what it \
     did reads its conversation and its change here; Apply brings the change into this folder. If Claude Code needs to ask \
     you something first, such as whether you trust this folder, it opens a window for that.";
const APPLIED: &str = "Its change is in this folder, not committed. Look it over before you keep it.";
const SENT: &str = "Sent. Check again in a moment to read its reply.";
const HOME_KNOWN: &str = "Claude Code opened in this folder and is bringing this session\u{2019}s work into it.";
const HOME_UNKNOWN: &str =
    "Claude Code opened in this folder with its list of cloud sessions. Pick this one, and its work comes into this folder.";
const TERMINAL_NOTE: &str =
    "Continue in terminal opens its own copy in a fresh worktree. Locust does not see what happens there. Use /remote-control in Claude Code to keep steering from your phone.";
const TERMINAL_OPENED: &str =
    "Claude Code opened its own copy in a terminal. Locust does not see what happens there; use /remote-control in Claude Code to steer from your phone.";
const CLAUDE_CODE_SESSIONS: &str = "https://claude.ai/code";

fn watch_stopped(stop: WatchStop) -> &'static str {
    match stop {
        WatchStop::Time => "Watch stopped after 30 minutes.",
        WatchStop::Unchanged => "Watch stopped after two reads with nothing new.",
        WatchStop::Failed => "Watch stopped because the session could not be read. Check again; the last reading stays here.",
    }
}

/// One job for the window's `ClaudeCloud`, run off the window's thread; what it answers lands in `poll`.
fn off_thread(s: &State, job: impl FnOnce(&ClaudeCloud<'static>) -> Option<Answer> + Send + 'static) {
    let Some(store) = s.data.clone() else { return };
    let (make, reads, inbox) = (s.cloud.make.clone(), s.cloud.reads.clone(), s.cloud.inbox.clone());
    let wake = s.send_waker.clone();
    std::thread::spawn(move || {
        let claude = match &make {
            Some(make) => make(&store, reads),
            None => locust_core::claude_cloud::on_this_computer(&store, reads),
        };
        if let Some(answer) = job(&claude) {
            inbox.lock().unwrap_or_else(|e| e.into_inner()).push(answer);
            if let Some(wake) = wake { wake(); }
        }
    });
}

/// Re-read the actual destination at press time. A drawn row can outlive a folder or session change.
fn current_session<'a>(s: &'a State, id: &str) -> Option<&'a ClaudeCloudSession> {
    let here = folder(s)?;
    s.cloud.panel.claude.as_ref()?.sessions.iter()
        .find(|session| session.id == id && session.folder == here)
}

fn open_session_web(s: &mut State, id: &str, shown_url: &str) {
    let Some(session) = current_session(s, id) else { return };
    if session.url.as_deref().unwrap_or(CLAUDE_CODE_SESSIONS) == shown_url {
        crate::published_cards::open_web_link(s, shown_url);
    }
}

/// Read the session once; a read already under way is the one answer (`readOnce`).
fn read_once(s: &mut State, id: &str) {
    let row = s.cloud.rows.entry(id.to_owned()).or_default();
    if row.checking {
        return;
    }
    row.checking = true;
    row.said = None;
    let id = id.to_owned();
    off_thread(s, move |claude| Some(Answer::Read { reading: claude.check(&id), id }));
}

/// Show what it did / Check again.
pub(super) fn check(s: &mut State, id: &str) {
    if current_session(s, id).is_none_or(|session| session.session_id.is_none()) {
        return;
    }
    s.cloud.rows.entry(id.to_owned()).or_default().expanded = true;
    read_once(s, id);
}

/// Watch / Stop watching: a watch from the window's clock, its first read at once unless a reading is shown.
pub(super) fn toggle_watch(s: &mut State, id: &str) {
    if current_session(s, id).is_none_or(|session| session.session_id.is_none()) {
        return;
    }
    let now = s.cloud.now_ms;
    let row = s.cloud.rows.entry(id.to_owned()).or_default();
    if row.applying {
        return;
    }
    row.expanded = true;
    row.watch = match row.watch.take() {
        Some(_) => None,
        None => Some(CloudWatch::start(now, row.reading.as_ref())),
    };
    row.watch_waiting = false;
}

/// Hide what it did: the watch stops with it.
fn hide(s: &mut State, id: &str) {
    let row = s.cloud.rows.entry(id.to_owned()).or_default();
    row.expanded = false;
    row.age_due = None;
    row.age_mount_wake = false;
    row.age_ms = None;
    row.watch = None;
}

/// Every open row's watch, from the window's poll: a read when one is due, the line said when it stops.
fn tick_watches(s: &mut State, now_ms: u64) -> bool {
    let mut changed = false;
    let ids: Vec<String> = s.cloud.rows.iter().filter(|(_, row)| row.watch.is_some()).map(|(id, _)| id.clone()).collect();
    for id in ids {
        let Some(row) = s.cloud.rows.get_mut(&id) else { continue };
        let Some(watch) = row.watch.as_mut() else { continue };
        match watch.poll(now_ms) {
            WatchStep::Wait => {}
            WatchStep::Read => {
                row.watch_waiting = true;
                read_once(s, &id);
                changed = true;
            }
            WatchStep::Stopped(stop) => {
                row.watch = None;
                row.said = Some(watch_stopped(stop).into());
                changed = true;
            }
        }
    }
    changed
}

/// Apply to this folder: its change comes in, not committed.
pub(super) fn apply(s: &mut State, id: &str) {
    if current_session(s, id).is_none_or(|session| session.session_id.is_none()) {
        return;
    }
    let row = s.cloud.rows.entry(id.to_owned()).or_default();
    if row.applying || row.applied {
        return;
    }
    row.watch = None;
    row.applying = true;
    let id = id.to_owned();
    off_thread(s, move |claude| Some(Answer::Applied { result: claude.apply(&id), id }));
}

/// Tell it more: a follow-up to the session by its id.
pub(super) fn tell_more(s: &mut State, id: &str) {
    if current_session(s, id).is_none_or(|session| session.session_id.is_none()) {
        return;
    }
    let row = s.cloud.rows.entry(id.to_owned()).or_default();
    let words = row.draft.text.trim().to_owned();
    if words.is_empty() || row.sending {
        return;
    }
    row.sending = true;
    row.said = None;
    let id = id.to_owned();
    off_thread(s, move |claude| Some(Answer::Sent { result: claude.send(&id, &words), id }));
}

/// Bring it home: Claude Code opens in this folder and brings the session's work into it.
pub(super) fn home(s: &mut State, id: &str) {
    let Some(session) = current_session(s, id) else { return };
    let known = session.session_id.is_some();
    let id = id.to_owned();
    off_thread(s, move |claude| Some(Answer::Home { result: claude.home(&id), known }));
}

/// Use only the still-current displayed target, and never launch the same row twice while pending.
fn continue_in_terminal(s: &mut State, id: &str, shown_session_id: &str) {
    let Some(session) = current_session(s, id) else { return };
    if session.session_id.as_deref() != Some(shown_session_id) || s.data.is_none() {
        return;
    }
    let folder = session.folder.clone();
    let row = s.cloud.rows.entry(id.to_owned()).or_default();
    if row.opening_terminal || row.checking {
        return;
    }
    row.watch = None;
    row.opening_terminal = true;
    let id = id.to_owned();
    let shown_session_id = shown_session_id.to_owned();
    off_thread(s, move |claude| {
        let result = claude.continue_in_terminal(&id, &folder, &shown_session_id);
        Some(Answer::Terminal { id, result })
    });
}

/// Remove from this list; the session itself stays on claude.ai.
pub(super) fn forget(s: &mut State, id: &str) {
    if current_session(s, id).is_none() {
        return;
    }
    if let Some(side) = s.cloud.panel.claude.as_mut() {
        side.sessions.retain(|one| one.id != id);
    }
    s.cloud.rows.remove(id);
    let id = id.to_owned();
    off_thread(s, move |claude| {
        claude.forget(&id);
        None
    });
}

/// Claude's cloud sessions from this folder (`ClaudeCloudSessions`), while Claude is picked or a session is here.
pub(super) fn sessions_view(s: &State, p: &Palette) -> Option<El> {
    let side = s.cloud.panel.claude.as_ref()?;
    let picked = claude_picked(s);
    if !picked && side.sessions.is_empty() {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let mut list = col().key("cloud-sessions").w_full().gap(l.t.px("space-3"));
    if picked || side.sessions.is_empty() {
        list = list.child(cloud_note(&l, INTRO).key("cloud-sessions-intro"));
    }
    if let Some(note) = &s.cloud.note {
        list = list.child(cloud_note(&l, note.clone()).key("cloud-sessions-note").role("status"));
    }
    for session in &side.sessions {
        list = list.child(session_row(s, session, &l, p));
    }
    Some(list)
}

fn session_row(s: &State, session: &ClaudeCloudSession, l: &crate::look::controls::Look, p: &Palette) -> El {
    use crate::look::controls::primary_button;
    let blank = Row::default();
    let state = s.cloud.rows.get(&session.id).unwrap_or(&blank);
    let id = session.id.clone();
    let key = |what: &str| format!("cloud-session-{what}-{id}");
    let note = |words: String| cloud_note(l, words);
    let known = session.session_id.is_some();
    let clock = state.age_ms.and_then(chrono::DateTime::from_timestamp_millis).unwrap_or_else(chrono::Utc::now);
    let ago = locust_core::home_team_state::ago_label(&session.started_at, clock).unwrap_or_else(|| "just now".into());
    let read = match &state.reading {
        Some(ClaudeCloudReading::Ok { exchanges, checked_at, diff, change_too_big, note }) => {
            Some((exchanges, checked_at, diff, *change_too_big, note))
        }
        _ => None,
    };
    let mut el = task_shell(l, session.title.as_deref().unwrap_or(&session.prompt))
        .key(format!("cloud-session-{id}"));
    // CloudTasks.tsx:350–355 mounts this effect after the row expands.
    // A Check/Watch press can be the last event the idle window receives.
    // First layout asks only for this row's initial data frame.
    if state.expanded && state.age_due.is_none() && !state.age_mount_wake {
        let one = id.clone();
        el = el.on_layout_tx(move |s: &mut State, _, tx| {
            if tx.shown() && s.cloud.open && !s.background_runs.open
                && let Some(row) = s.cloud.rows.get_mut(&one)
                && row.expanded && row.age_due.is_none() && !row.age_mount_wake
            {
                row.age_mount_wake = true;
                tx.wake_after(Duration::ZERO);
            }
            tx.live_only();
        });
    }
    let mut prompt = task_prompt(l, session.prompt.clone()).key(key("prompt"));
    if let Some(title) = &session.title {
        // .lc-cloudtask__title and its following prompt, shell.css:23273–23279.
        el = el.child(text(title.clone()).font(rune::TextStyle { weight: 600.0, ..inherited_body() })
            .color(l.c("text-primary")).wrap());
        prompt = prompt.font(description(l)).color(l.c("text-secondary"));
    }
    el = el.child(prompt).child(task_state(l, if known {
        format!("In Claude\u{2019}s cloud since {ago}.")
    } else {
        format!("Sent to Claude\u{2019}s cloud {ago}. Follow it on claude.ai or in the Claude app.")
    }, "text-secondary", false).key(key("state")));
    if let Some(said) = &session.note {
        el = el.child(note(said.clone()));
    }
    let mut actions = row().w_full().gap(6.0).flex_wrap();
    if known {
        let label = if state.checking {
            "Reading it…"
        } else if read.is_none() {
            "Show what it did"
        } else {
            "Check again"
        };
        let one = id.clone();
        actions = actions.child(primary_button(l, label, state.checking).key(key("check"))
            .help("Claude Code brings the session in out of sight, in a worktree of its own; this folder is not touched")
            .on_press(move |s: &mut State| {
            if !s.cloud.rows.get(&one).is_some_and(|row| row.checking) {
                check(s, &one)
            }
        }));
        let one = id.clone();
        actions = actions.child(
            button(l, if state.watch.is_some() { "Stop watching" } else { "Watch" }, Tone::Neutral, state.applying)
                .key(key("watch")).checked(state.watch.is_some())
                .help("Read every 90 seconds; stops after two unchanged reads, 30 minutes, or when you hide this row")
                .on_press(move |s: &mut State| toggle_watch(s, &one)),
        );
        if state.expanded {
            let one = id.clone();
            actions = actions.child(button(l, "Hide what it did", Tone::Neutral, false).key(key("hide")).on_press(move |s: &mut State| hide(s, &one)));
        }
    }
    let web = if known {
        button(l, "See it on claude.ai", Tone::Neutral, false).help("This session, on claude.ai")
    } else {
        primary_button(l, "See it on claude.ai", false).help("Your Claude Code sessions, in your browser")
    };
    let one = id.clone();
    let shown_url = session.url.clone().unwrap_or_else(|| CLAUDE_CODE_SESSIONS.into());
    actions = actions.child(web.key(key("web"))
        .on_press(move |s: &mut State| open_session_web(s, &one, &shown_url)));
    let terminal_session = session.session_id.as_ref().filter(|_| cfg!(target_os = "macos") || s.cloud.make.is_some());
    if let Some(session_id) = terminal_session {
        let one = id.clone();
        let session_id = session_id.clone();
        let label = if state.opening_terminal { "Opening terminal…" } else { "Continue in terminal" };
        actions = actions.child(button(l, label, Tone::Neutral, state.opening_terminal || state.checking)
            .key(key("terminal")).on_press(move |s: &mut State| continue_in_terminal(s, &one, &session_id)));
    }
    let one = id.clone();
    let help = if known {
        "Claude Code brings this session’s work into this folder"
    } else {
        "Opens Claude Code here with its list of cloud sessions: pick this one and its work comes into this folder"
    };
    actions = actions.child(button(l, "Bring it home", Tone::Neutral, false).key(key("home")).help(help)
        .on_press(move |s: &mut State| home(s, &one)));
    let one = id.clone();
    actions = actions.child(
        crate::look::press::css_icon_button(row().size(28.0, 28.0).center().radius(l.t.px("radius-button")).role("button").focusable(true)
            .label(format!("Remove \"{}\" from this list", session.prompt))
            .help("Remove from this list (the session itself stays on claude.ai)")
            .hover(l.c("hover-surface-strong")).hover_group().focus_ring(2.0, 2.0, l.c("focus-ring"))
            .child(glyph(l, &icons::CLOSE, 13.0, Some(l.c("text-muted"))).group_color(l.c("text-primary"))))
            .key(key("forget")).on_press(move |s: &mut State| forget(s, &one)),
    );
    el = el.child(actions);
    if terminal_session.is_some() {
        el = el.child(note(TERMINAL_NOTE.into()).key(key("terminal-note")));
    }
    if state.expanded {
        if let Some(ClaudeCloudReading::Err { message }) = &state.reading {
            el = el.child(note(message.clone()).key(key("problem")).role("alert"));
        }
    }
    if let (true, Some((exchanges, checked_at, diff, too_big, read_note))) = (state.expanded, read) {
        // .lc-cloudtask__read, shell.css:23299–23303.
        let mut shown = col().key(key("read")).w_full().pt(l.t.px("space-3")).gap(l.t.px("space-3"));
        let now_ms = clock.timestamp_millis();
        shown = shown.child(note(cloud_updated_label(checked_at, now_ms)).key(key("updated")).role("status"));
        if !exchanges.is_empty() || read_note.is_none() {
            shown = shown.child(note(if exchanges.is_empty() {
                "Claude Code brought it in, but it has no finished reply yet.".into()
            } else {
                let at = locust_core::home_team_state::ago_label(checked_at, clock).unwrap_or_else(|| "just now".into());
                format!("What it said, as of {at}:")
            }));
        }
        if !exchanges.is_empty() {
            let mut thread = col().key(key("thread")).role("list").label("The session’s conversation")
                .w_full().max_h(420.0).gap(l.t.px("space-4")).scroll(ScrollSpec { stick_bottom: false });
            for (index, exchange) in exchanges.iter().enumerate() {
                let mut one = col().role("listitem").w_full().gap(l.t.px("space-2"))
                    .child(text(exchange.prompt.clone()).font(description(l)).color(l.c("text-secondary"))
                        .w_full().wrap_anywhere());
                if index > 0 {
                    one = one.pt(l.t.px("space-4"))
                        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"));
                }
                if let Some(answer) = &exchange.answer {
                    one = one.child(crate::reply_actions::reply_with_copy(s, answer, false, false, p));
                }
                thread = thread.child(one);
            }
            shown = shown.child(thread);
        }
        if let Some(said) = read_note {
            shown = shown.child(note(said.clone()));
        }
        if too_big {
            shown = shown.child(note("Its change is too big to show here. Apply still brings it in whole.".into()));
        }
        let files = diff.as_deref().map(changes::parse).unwrap_or_default();
        if !files.is_empty() {
            // CloudTasks.tsx:467–481; .lc-review__files / __path, shell.css:21059–21084.
            let mut listed = col().key(key("files")).w_full().gap(l.t.px("space-4"));
            let caption = type_::SIDEBAR_MONO_CAPTION
                .lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING);
            for file in &files {
                let (added, removed) = file.counts();
                let mut head = row().key(format!("cloud-session-file-head-{id}-{}", file.path))
                    .w_full().items_baseline().gap(l.t.px("space-2"))
                    .child(text(file.path.clone()).font(caption).color(l.c("text-primary")).shrink().truncate());
                if file.status != "MODIFIED" {
                    head = head.child(text(file.status.to_ascii_lowercase()).font(caption).color(l.c("text-muted")));
                }
                head = head.child(crate::changes_panel::line_count_marks(added, removed, p));
                listed = listed.child(col().key(format!("cloud-session-file-{id}-{}", file.path))
                    .role("region").label(file.path.clone()).w_full().gap(l.t.px("space-2")).child(head)
                    .child(crate::diff_view::diff_view(s, crate::diff_view::Place::of(&id, file), file,
                        false, None, (None, false), None, p)));
            }
            shown = shown.child(listed);
        }
        if !files.is_empty() || too_big {
            let label = if state.applied {
                "Applied"
            } else if state.applying {
                "Applying…"
            } else {
                "Apply to this folder"
            };
            let one = id.clone();
            // CloudTasks.tsx:483–487 uses the same start-aligned action band as above the read.
            shown = shown.child(row().key(key("read-actions")).w_full().gap(l.t.px("space-3")).flex_wrap()
                .child(primary_button(l, label, state.applying || state.applied).key(key("apply"))
                    .help(APPLY_HELP).on_press(move |s: &mut State| apply(s, &one))));
        }
        if diff.is_none() && !too_big && read_note.is_none() {
            shown = shown.child(note("It has changed nothing yet.".into()));
        }
        el = el.child(shown);
    }
    if known {
        let one = id.clone();
        let sent = id.clone();
        let more = text_input(&state.draft, l.ty.body)
            .key(key("more"))
            .single_line()
            .label(format!("Tell \"{}\" more", session.title.as_deref().unwrap_or(&session.prompt)))
            .placeholder("Tell it more…", p.muted)
            .grow(1.0)
            .h(30.0)
            .border(1.0, p.hairline)
            // CloudTasks.tsx:508: while its own send is waiting, this field
            // is disabled, not just the Send button. An edit binding itself
            // can grant focus in Rune, so remove it for that interval.
            .disabled(state.sending)
            .read_only(state.sending)
            .focusable(!state.sending);
        let more = if state.sending { more } else {
            more.on_edit(move |s: &mut State| &mut s.cloud.rows.entry(one.clone()).or_default().draft)
                .on_submit(move |s: &mut State, _: &mut Tx| tell_more(s, &sent))
        };
        let one = id.clone();
        let busy = state.sending || state.draft.text.trim().is_empty();
        el = el.child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(more)
                .child(button(l, if state.sending { "Sending…" } else { "Send" }, Tone::Neutral, busy).key(key("send")).on_press(move |s: &mut State| tell_more(s, &one))),
        );
    }
    if let Some(said) = &state.said {
        el = el.child(note(said.clone()).key(key("said")).role("status"));
    }
    el
}

/// Open one of the person's folders, as Choose folder does with the one chosen.
fn open_folder(s: &mut State, path: &str, tx: &mut Tx) {
    if s.data.is_none() { return; }
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    if let Err(e) = crate::pages::open_project_folder(s, std::path::Path::new(path), &now, tx) {
        s.status = e;
        s.status_tone = StatusTone::Amber;
    }
}

// CloudTasks.tsx:226,479. The same action in both clouds has the same non-destructive promise.
pub(super) const APPLY_HELP: &str =
    "Its change comes into this folder, not committed, so you can look before you keep it";

pub(super) fn description(l: &Look) -> rune::TextStyle {
    rune::TextStyle { size: l.t.px("text-description"), ..type_::BODY }
}

pub(super) fn cloud_note(l: &Look, words: impl Into<String>) -> El {
    text(words.into()).font(description(l)).color(l.c("text-muted")).w_full().wrap()
}

// CloudTasks.tsx:205–214,388–402; shell.css:22566–22612.
pub(super) fn task_shell(l: &Look, title: &str) -> El {
    col().role("group").label(title.to_owned()).w_full().gap(l.t.px("space-3")).pb(l.t.px("space-5") + 1.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
}

// shell.css:24–30,22573–22579: the prompt inherits the body's size and leading.
fn inherited_body() -> rune::TextStyle {
    type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING)
}

pub(super) fn task_prompt(l: &Look, words: String) -> El {
    text(words).font(inherited_body()).color(l.c("text-primary")).w_full().wrap().max_lines(3)
}

pub(super) fn task_state(l: &Look, words: String, tone: &str, pending: bool) -> El {
    let mut out = row().w_full().center_y().gap(l.t.px("space-3"));
    if pending {
        out = out.child(el().key("cloud-task-pending-dot").size(7.0, 7.0).radius(crate::look::shape::CLAUDE_CLOUD_PANEL_TASK_STATE_CLOUD_TASK_PENDING_DOT).fill(l.c("amber")).a11y_hidden()
            .looping(rune::LoopSpec::opacity(crate::look::motion::CLOUD_TASK_BREATH_SECONDS, crate::look::motion::CLOUD_TASK_BREATH_DELAY_SECONDS, 0.35, 1.0).max_fps(crate::look::motion::SLOW_LOOP_FPS)));
    }
    out.child(text(words).font(description(l)).color(l.c(tone)).shrink().wrap())
}

pub(super) fn icon_action(l: &Look, icon: &'static rune::Icon, name: &str) -> El {
    // .lc-button with a leading icon: shell.css:686–708.
    let ease = rune::Curve::tween(crate::look::motion::CLAUDE_CLOUD_CONTROL_HOVER_SECONDS, rune::Easing::EASE);
    row().h(30.0).px(l.t.px("space-5")).gap(7.0).center_y().role("button").focusable(true)
        .label(name.to_owned()).radius(l.t.px("radius-control")).fill(l.c("bg-control"))
        .border(1.0, l.c("border-control")).hover(l.c("hover-surface"))
        .hover_border(l.c("hover-border")).hover_motion(ease, ease).press_scale(0.98)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(glyph(l, icon, 13.0, Some(l.c("text-secondary"))).key(format!("cloud-action-icon-{}", icon.name)))
        .child(text(name.to_owned()).font(description(l)).color(l.c("text-secondary")))
}

fn cross_button(l: &Look, name: impl Into<String>, help: &str) -> El {
    // .lc-viewer__close, shell.css:21173–21190: 13px glyph + 3px padding, with one CSS hover curve.
    let ease = rune::Curve::tween(crate::look::motion::CLAUDE_CLOUD_CONTROL_HOVER_SECONDS, rune::Easing::EASE);
    row().size(19.0, 19.0).center().radius(l.t.px("radius-control")).role("button")
        .focusable(true).label(name.into()).help(help.to_owned()).hover(l.c("bg-control"))
        .hover_group().hover_motion(ease, ease)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(glyph(l, &icons::CLOSE, 13.0, Some(l.c("text-muted"))).key("cloud-tasks-close-glyph")
            .group_color(l.c("text-primary")))
}

fn panel_head(panel: &Panel, l: &Look) -> El {
    row().key("cloud-tasks").w_full().gap(l.t.px("space-3")).center_y()
        .px(l.t.px("space-5")).pt(l.t.px("space-4")).pb(l.t.px("space-4") + 1.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
        .child(glyph(l, &icons::CLOUD, 14.0, Some(l.c("text-muted"))).key("cloud-tasks-icon"))
        .child(col().shrink().min_w(0.0).gap(1.0)
            .child(text(TITLE).key("cloud-tasks-title").font(inherited_body()).color(l.c("text-primary")).truncate())
            .child(text(panel.title()).key("cloud-tasks-where")
                .font(type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING))
                .color(l.c("text-muted")).truncate()))
        .child(rune::spacer())
        .child(cross_button(l, "Close", "Close").key("cloud-tasks-close")
            .on_press(|s: &mut State| s.cloud.open = false))
}

#[cfg(test)]
fn view(panel: &Panel, p: &Palette) -> El {
    let l = Look::of(p);
    col().child(panel_head(panel, &l)).children(elsewhere(panel, &l))
}

fn elsewhere(panel: &Panel, l: &Look) -> Option<El> {
    let said = panel.not_on_github()?;
    let name = panel.place.as_ref()?.folder_name.as_deref().unwrap_or("This folder");
    let mut elsewhere = col().key("cloud-tasks-elsewhere").w_full().items_start().gap(l.t.px("space-4"))
        .child(cloud_note(l, said).spans(vec![rune::Span {
            color: Some(l.c("text-primary")), ..rune::Span::new(0, name.len()).bold()
        }]));
    match &panel.folders {
        None => elsewhere = elsewhere.child(cloud_note(l, CHECKING)),
        Some(folders) if folders.is_empty() => elsewhere = elsewhere.child(cloud_note(l, NONE_ON_GITHUB)),
        Some(folders) => {
            let mut rows = col().role("list").w_full().gap(l.t.px("space-2"));
            for folder in folders {
                let path = folder.path.clone();
                rows = rows.child(row().key(format!("cloud-tasks-folder-{}", folder.id)).role("listitem")
                    .w_full().gap(l.t.px("space-4")).center_y().py(l.t.px("space-3"))
                    .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
                    .child(text(folder.name.clone()).font(l.ty.body).color(l.c("text-primary")).truncate())
                    .child(text(panel.repo_line(folder)).font(description(l).mono()).color(l.c("text-muted"))
                        .grow(1.0).min_w(0.0).truncate())
                    .child(button(l, "Open", Tone::Neutral, false).key(format!("cloud-tasks-open-{}", folder.id))
                        .on_press_tx(move |s: &mut State, tx| open_folder(s, &path, tx))));
            }
            elsewhere = elsewhere.child(cloud_note(l, FOLDERS_THAT_ARE)).child(rows);
        }
    }
    Some(elsewhere.child(icon_action(l, &icons::FOLDER, "Choose a folder…").key("cloud-tasks-choose")
        .on_press_tx(|_s: &mut State, tx: &mut Tx| crate::home_panel::choose_folder(tx))))
}

pub(super) const ENVIRONMENT_LABEL: &str = "Run on your organization's environment (ID)";
const ENVIRONMENT_HELP: &str =
    "Optional. Use an environment ID supplied by your organization. Saved for this folder when you send a task.";
const ENVIRONMENT_INVALID: &str =
    "Use ccpool_ followed by 1 to 80 letters, digits, underscores or hyphens, or leave this empty.";

/// W6's optional environment field for a Claude cloud start (`CloudEnvironmentField.tsx`): empty is fine, anything else
/// must be an environment ID, and the line under it says which. Claude Code documents no list command, so it is typed.
/// `edit` finds the field's words in the state that holds them.
pub(super) fn environment_field(
    value: &TextEdit,
    edit: impl Fn(&mut State) -> &mut TextEdit + Clone + 'static,
    p: &Palette,
) -> El {
    let l = crate::look::controls::Look::of(p);
    let typed = value.text.trim_end_matches(['\r', '\n']);
    let valid = typed.is_empty() || locust_core::claude_cloud::is_cloud_environment_id(typed);
    // .lc-input (shell.css:10821–10830,10846–10862); center its one line inside the CSS border box.
    let face = l.ty.control.lh(l.ty.control.size * type_::LEADING);
    let height = 34.0;
    let edge = if valid { l.c("border-card") } else { l.c("amber-text") };
    let field = text_input(value, face)
        .key("cloud-environment")
        .single_line()
        .label(ENVIRONMENT_LABEL)
        .placeholder("Optional · ccpool_…", p.muted)
        .w_full()
        .h(height)
        .px(11.0).py((height - face.line_height - 2.0) / 2.0)
        .color(l.c("text-primary"))
        .fill(l.c("bg-raised"))
        .radius(l.t.px("radius-button"))
        .border(1.0, edge).border_layout()
        // The more specific invalid edge overrides the focused edge, but not the glow (shell.css:22563–22565).
        .focus_within_ring(1.0, 0.0, if valid { l.c("focus-edge") } else { edge })
        .focus_within_glow(3.0, l.c("focus-glow"))
        .on_edit(move |s: &mut State| edit(s));
    // CloudEnvironmentField.tsx:9–12, shell.css:22541–22565. Only the field edge changes colour.
    col()
        .key("cloud-environment-field")
        .w_full()
        .py(l.t.px("space-3")).px(l.t.px("space-4"))
        .gap(l.t.px("space-2"))
        .child(text(ENVIRONMENT_LABEL).key("cloud-environment-label").font(description(&l)).color(l.c("text-primary")))
        .child(field)
        .child(
            cloud_note(&l, if valid { ENVIRONMENT_HELP } else { ENVIRONMENT_INVALID })
                .key(if valid { "cloud-environment-help" } else { "cloud-environment-invalid" })
                .pretty_lines(),
        )
}

#[cfg(test)]
#[path = "claude_cloud_panel_tests.rs"]
mod claude_cloud_panel_tests;

#[cfg(test)]
#[path = "claude_cloud_panel_window_tests.rs"]
mod claude_cloud_panel_window_tests;

#[cfg(test)]
#[path = "claude_cloud_panel_rows_tests.rs"]
mod claude_cloud_panel_rows_tests;

#[cfg(test)]
#[path = "cloud_tasks_port_tests.rs"]
mod cloud_tasks_port_tests;
