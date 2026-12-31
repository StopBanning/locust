//! Codex's cloud task rows in the cloud panel (`apps/desktop/src/renderer/src/components/CloudTasks.tsx`):
//! drawn under Claude's sessions in `claude_cloud_panel::beside`, wired to `locust_core::cloud_task_service`
//! (list, refresh, where/environment), with Electron's own words for every state, the empty state,
//! Codex not signed in, and a missing Codex Cloud environment.

use super::*;
use crate::claude_cloud_panel::{CloudFolder, CloudWhere};
use locust_core::changes;
use locust_core::cloud_task_service::{self, CloudApplyResult, CloudStartInput, CloudStartResult, CloudTaskService};
use locust_core::cloud_tasks::{
    CLOUD_THREAD_CHANGES, LEGACY_CLOUD_CHANGES, CloudEnvironment, CloudStartProblem, CloudState,
    CloudTask, refusal_for,
};
use locust_core::store::Store;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

const CODEX_NOT_READY: &str =
    "Cloud tasks run through Codex CLI, which is not installed or not signed in here. Settings > AI agents shows how.";
const CODEX_MENU_REFUSAL: &str = "Codex CLI is not installed or not signed in here.";
const CLOUD_START_FAILED: &str = "The cloud task could not be started. Nothing was sent.";
const EMPTY_STATE: &str = "Pick Cloud in the chat-type menu and describe a task. It runs in Codex Cloud on this repository, as GitHub has it; its change stays there until you apply it here.";
const CHECKING_ENV_FOLDERS: &str = "Checking your other folders for one that has an environment…";
const USE_FOLDER_WITH_ENV: &str = "Or use a folder that has one:";
const FAILED_STATUS: &str = "The cloud could not finish it. Open it in Codex to see why.";
const UNKNOWN_STATUS: &str = "Codex has not said how it is going yet.";
const READING_CHANGE: &str = "Reading the change…";
const NO_CHANGE_RETURNED: &str = "Codex did not return a change for it.";
/// Pending tasks are polled every 15 s while the panel is open (`App.tsx:2937`).
const REFRESH_INTERVAL_MS: u64 = 15_000;

/// What makes the window's `CloudTaskService`; None is this computer's Codex CLI (`cloud_task_service::on_this_computer`).
pub(crate) type MakeCodex = Arc<dyn Fn(&Store) -> CloudTaskService<'static> + Send + Sync>;

/// The one task whose change is currently open in the panel (`CloudTasks.tsx`'s `open` state).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OpenChange {
    pub(crate) task_id: String,
    pub(crate) diff: Option<String>,
    pub(crate) loading: bool,
}

enum Answer {
    Listed {
        folder: String,
        tasks: Vec<CloudTask>,
    },
    Loaded {
        folder: String,
        tasks: Vec<CloudTask>,
        place: CloudWhere,
        codex_ready: bool,
        legacy_cloud: bool,
        environment: Option<CloudEnvironment>,
        folders: Vec<CloudFolder>,
    },
    Started {
        input: CloudStartInput,
        target: Option<composer::DraftTarget>,
        draft: String,
        attached: Vec<String>,
        result: CloudStartResult,
        following: bool,
    },
    Finished {
        task: CloudTask,
        notes: Vec<String>,
    },
    Refreshed {
        task_id: String,
        task: Option<CloudTask>,
    },
    Diff {
        task_id: String,
        diff: Option<String>,
    },
    Applied {
        result: CloudApplyResult,
    },
}

/// Codex Cloud state held inside `claude_cloud_panel::Cloud`.
#[derive(Default)]
pub(crate) struct CodexCloud {
    /// Cloud is the chat type with a Codex model picked: the next send starts a Codex Cloud task.
    /// One message's choice, not a state the box stays in (0.505): another conversation, model change, or send clears it.
    pub(crate) on: bool,
    /// The box `on` was chosen for: its conversation, or the teammate's new one.
    pub(crate) on_for: Option<String>,
    pub(crate) tasks: Vec<CloudTask>,
    pub(crate) place: Option<CloudWhere>,
    pub(crate) codex_ready: Option<bool>,
    pub(crate) environment: Option<CloudEnvironment>,
    /// None while checking other folders for an environment; Some once checked.
    pub(crate) folders: Option<Vec<CloudFolder>>,
    /// What the cloud will not see, said when the newest task started (`CloudTasks.tsx`'s `notes`).
    pub(crate) notes: Vec<String>,
    pub(crate) problem: Option<String>,
    /// The task whose diff is currently open, if any.
    pub(crate) open: Option<OpenChange>,
    /// The task currently being applied to this folder, if any.
    pub(crate) applying: Option<String>,
    pub(crate) make: Option<MakeCodex>,
    listed_folder: Option<String>,
    /// The cloud chat on screen as it was when the tasks were last listed: its newest turn, whether that runs, and how
    /// much it had said. Its task is noted by the engine, which tells the window nothing of it.
    listed_chat: Option<(String, bool, usize)>,
    loaded_folder: Option<String>,
    was_open: bool,
    starting: bool,
    #[cfg(test)]
    force_async: bool,
    following: HashSet<String>,
    notes_for: Option<String>,
    legacy_cloud: Option<bool>,
    next_refresh_ms: u64,
    refreshing: HashSet<String>,
    inbox: Arc<Mutex<Vec<Answer>>>,
}

/// Who the box on screen sends to. On Home that is nobody, whoever was picked last and whatever is behind it.
fn teammate(s: &State) -> Option<&Teammate> {
    crate::composer_target(s).map(|target| target.teammate)
}

/// The teammate a task is kept under: none for one sent from Home.
fn owner(s: &State) -> Option<String> {
    teammate(s).map(|mate| mate.id.clone()).filter(|id| id != crate::nobody().id.as_str())
}

fn folder(s: &State) -> Option<String> {
    teammate(s)
        .and_then(|mate| mate.folder.clone())
        .or_else(|| s.home.folder_path.clone())
}

/// Whether the composer's picked model is a Codex route (Composer.tsx `cloud.where === 'codex'`, 0.503).
pub(crate) fn codex_picked(s: &State) -> bool {
    crate::composer_target(s).is_some_and(|target| crate::thread_view::route_on_the_chip(s, &target).0 == "codex")
}

/// Why Cloud cannot be picked for Codex here, when Codex CLI is known to be unready (`App.tsx:11032`).
pub(crate) fn menu_refusal(s: &State) -> Option<&'static str> {
    (s.cloud.codex.codex_ready == Some(false)).then_some(CODEX_MENU_REFUSAL)
}

/// The chat-type menu's Cloud choice for a Codex model (`Composer.tsx` `cloud.onMode`):
/// turning it on opens the cloud panel and reads this folder's Codex tasks and environment.
pub(crate) fn choose(s: &mut State, on: bool) {
    s.cloud.codex.on = on;
    if !on {
        return;
    }
    s.cloud.codex.on_for = crate::composer_wiring::conversation_draft_key(s);
    // A task that is a chat is followed in the chat; the sidebar's Cloud tasks opens the list.
    if !can_be_a_chat(s) { s.cloud.open = true; }
    refresh(s);
}

/// A task is being started, and the box is emptied when it has.
pub(crate) fn starting(s: &State) -> bool {
    s.cloud.codex.starting
}

/// Cloud is on with a Codex model, and this Codex can say what its task does while it works: the send goes as any other
/// does, and the task is a conversation. An older Codex only starts one (`send` below).
pub(crate) fn as_a_chat(s: &State) -> bool {
    s.cloud.codex.on && codex_picked(s) && can_be_a_chat(s)
}

/// A task sent to Codex Cloud from here would be a conversation, on the model picked.
pub(crate) fn can_be_a_chat(s: &State) -> bool {
    locust_core::native::CODEX_CLOUD_CHATS && s.engine == Some(crate::Kind::Native)
        && s.cloud.codex.make.is_none() && s.cloud.codex.legacy_cloud != Some(true)
}

/// What the mode chip says of a chat in Codex Cloud, and why it says no mode.
pub(crate) const CHIP: &str = "Codex Cloud";
pub(crate) const CHIP_TIP: &str = "This chat works in Codex Cloud, on your GitHub repository. Codex Cloud decides what it may do, and your files here don't change.";
pub(crate) const NO_MODEL_HERE: &str = "Codex Cloud keeps the model and effort this chat began with. Start a new cloud chat to use another.";
pub(crate) const NO_MODE_HERE: &str = "Codex Cloud decides what this chat may do, so there is no mode to pick here.";

/// What is sent from the box goes to Codex Cloud and stays a chat: no mode of Locust's reaches it there.
pub(crate) fn in_codex_cloud(s: &State) -> bool {
    codex_picked(s) && (as_a_chat(s) || on_a_cloud_chat(s))
}

/// The conversation on screen works in Codex Cloud already, so what is sent there goes on with it. Home and the Board
/// keep the last conversation behind them, and a send from there is not for it.
fn on_a_cloud_chat(s: &State) -> bool {
    cloud_turn(s).is_some()
}

/// The newest turn of the conversation on screen, when Codex Cloud ran it.
fn cloud_turn(s: &State) -> Option<&locust_core::ledger::Metadata> {
    if crate::page_shown(s) != crate::pages::Page::Conversation { return None; }
    let pane = s.ledger.as_ref()?;
    pane.snapshot.turn_metas.iter().find(|m| m.mission_id == pane.snapshot.tip).filter(|m| m.codex_cloud)
}

/// This pick changes nothing for the chat on screen: it is in Codex Cloud, which keeps a chat's model. Another agent's
/// model is no such pick: with it the chat is handed to this computer.
pub(crate) fn keeps_its_model(s: &State, pick: &crate::TurnPick) -> bool {
    on_a_cloud_chat(s) && pick.runtime.as_deref().is_none_or(|runtime| runtime == "codex")
}

/// The pick is what the cloud chat on screen runs on already.
pub(crate) fn began_with(s: &State, pick: &crate::TurnPick) -> bool {
    cloud_turn(s).is_some_and(|m| m.model == pick.model && (pick.effort.is_none() || pick.effort == m.effort))
}

/// The box's send starts a conversation of its own, whatever is on screen: Codex Cloud cannot take up one from here.
pub(crate) fn starts_its_own_chat(s: &State) -> bool {
    as_a_chat(s) && !on_a_cloud_chat(s)
}

/// A send with Cloud on and a Codex model picked starts a Codex Cloud task instead of a turn (`App.tsx` `startCloudTask`).
/// True when this branch handled the send (started or refused); a refusal is shown over the box and keeps the draft.
pub(crate) fn send(s: &mut State, typed: &str) -> bool {
    if !s.cloud.codex.on || !codex_picked(s) || as_a_chat(s) {
        return false;
    }
    if s.cloud.codex.starting {
        return true;
    }
    let (Some(store), Some(here)) = (s.data.clone(), folder(s)) else {
        s.composer_note = Some(CLOUD_START_FAILED.into());
        return true;
    };
    let input = CloudStartInput {
        folder: here,
        prompt: typed.to_owned(),
        teammate_id: owner(s),
    };
    let missing = repo_without_environment(s);
    let make = s.cloud.codex.make.clone();
    // Keep the synchronous seam for the injected legacy service used by window tests.
    let legacy_sync = make.is_some();
    #[cfg(test)]
    let legacy_sync = legacy_sync && !s.cloud.codex.force_async;
    if legacy_sync {
        let svc = build_service(&store, &make);
        if svc.supports_legacy_cloud(Path::new(&input.folder)) {
            if let Some(repo) = missing.as_deref() {
                let now = svc.environment(repo, Path::new(&input.folder));
                s.cloud.codex.environment = Some(now);
                if now == CloudEnvironment::Missing {
                    s.composer_note = Some(refusal_for(&CloudStartProblem::NoEnvironment {
                        repo: repo.to_owned(),
                    }));
                    return true;
                }
            }
            finish_start(s, svc.start(input), true);
            return true;
        }
    }

    s.cloud.codex.starting = true;
    s.composer_note = Some("Starting the Cloud task…".into());
    let target = crate::composer_wiring::conversation_draft_key(s).map(|key| s.drafts.destination(key));
    let draft = s.draft.text.clone();
    let attached = s.attached.clone();
    let inbox = s.cloud.codex.inbox.clone();
    std::thread::spawn(move || {
        let svc = build_service(&store, &make);
        let start = CloudStartInput {
            folder: input.folder.clone(),
            prompt: input.prompt.clone(),
            teammate_id: input.teammate_id.clone(),
        };
        let mut pending = Some((input, target, draft, attached));
        let result = if let Some(repo) = missing
            && svc.environment(&repo, Path::new(&start.folder)) == CloudEnvironment::Missing
        {
            CloudStartResult::Err {
                message: refusal_for(&CloudStartProblem::NoEnvironment { repo: repo.clone() }),
                no_environment: Some(repo),
            }
        } else {
            svc.start_with_receipt(start, |task, notes| {
                if let Some((input, target, draft, attached)) = pending.take() {
                    inbox.lock().unwrap_or_else(|err| err.into_inner()).push(Answer::Started {
                        input,
                        target,
                        draft,
                        attached,
                        result: CloudStartResult::Ok { task: task.clone(), notes: notes.to_vec() },
                        following: true,
                    });
                }
            })
        };
        let mut answers = inbox.lock().unwrap_or_else(|err| err.into_inner());
        if let Some((input, target, draft, attached)) = pending {
            answers.push(Answer::Started { input, target, draft, attached, result, following: false });
        } else if let CloudStartResult::Ok { task, notes } = result {
            answers.push(Answer::Finished { task, notes });
        }
    });
    true
}

fn finish_start(s: &mut State, result: CloudStartResult, clear_draft: bool) {
    match result {
        CloudStartResult::Ok { task, notes } => {
            s.cloud.codex.notes_for = Some(task.task_id.clone());
            s.cloud.codex.tasks.retain(|one| one.task_id != task.task_id);
            s.cloud.codex.tasks.push(task);
            s.cloud.panel.codex_tasks = s.cloud.codex.tasks.len();
            s.cloud.codex.notes = notes;
            s.cloud.codex.problem = None;
            s.cloud.open = true;
            s.cloud.codex.on = false;
            if clear_draft {
                s.draft.clear();
                s.attached.clear();
            }
            s.composer_note = None;
        }
        CloudStartResult::Err { message, no_environment } => {
            // Learned from the refusal: the panel says so from now on, and the next send is held back before it goes.
            if let Some(repo) = no_environment
                && s.cloud.codex.place.as_ref().and_then(|place| place.repo.as_deref()) == Some(repo.as_str())
            {
                s.cloud.codex.environment = Some(CloudEnvironment::Missing);
            }
            s.composer_note = Some(message);
        }
    }
}

/// The repository Codex Cloud is known to have no environment for, asked before a send (Electron
/// `repoWithoutCodexEnvironment`); None while not known so.
pub(crate) fn repo_without_environment(s: &State) -> Option<String> {
    if s.cloud.codex.environment != Some(CloudEnvironment::Missing) {
        return None;
    }
    s.cloud.codex.place.as_ref().and_then(|place| place.repo.clone())
}

fn codex_side(s: &State) -> bool {
    !crate::claude_cloud_panel::claude_picked(s) || !s.cloud.codex.tasks.is_empty()
}

pub(super) fn build_service(store: &Store, make: &Option<MakeCodex>) -> CloudTaskService<'static> {
    match make {
        Some(make) => make(store),
        None => cloud_task_service::on_this_computer(store),
    }
}

/// How many Codex Cloud tasks this folder has, for the sidebar's `Cloud tasks` badge (`App.tsx:9372`).
pub(crate) fn sidebar_count(s: &State) -> usize {
    s.cloud.codex.tasks.len()
}

/// Opens the cloud panel in the workroom from the sidebar's `Cloud tasks` badge (`App.tsx:9372`).
pub(crate) fn open_from_sidebar(s: &mut State) {
    if !crate::pages::is(s, crate::pages::Page::Changes) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
    s.background_runs.open = false;
    s.cloud.open = true;
    refresh(s);
}

fn list_folder_tasks(s: &mut State) {
    let current = folder(s);
    s.cloud.codex.listed_folder = current.clone();
    let (Some(store), Some(here)) = (s.data.clone(), current) else {
        s.cloud.codex.tasks.clear();
        s.cloud.panel.codex_tasks = 0;
        return;
    };
    let make = s.cloud.codex.make.clone();
    let inbox = s.cloud.codex.inbox.clone();
    std::thread::spawn(move || {
        let svc = build_service(&store, &make);
        let tasks = svc.list(Some(&here));
        inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Answer::Listed { folder: here, tasks });
    });
}

/// Reads this folder's Codex cloud tasks, GitHub place, Codex readiness, and environment off the window's thread.
pub(crate) fn refresh(s: &mut State) {
    let (Some(store), Some(here)) = (s.data.clone(), folder(s)) else {
        return;
    };
    s.cloud.codex.was_open = s.cloud.open;
    s.cloud.codex.listed_folder = Some(here.clone());
    s.cloud.codex.loaded_folder = Some(here.clone());
    s.cloud.codex.next_refresh_ms = s.cloud.now_ms.saturating_add(REFRESH_INTERVAL_MS);
    s.cloud.codex.folders = None;
    let claude_picked = crate::claude_cloud_panel::claude_picked(s);
    let make = s.cloud.codex.make.clone();
    let inbox = s.cloud.codex.inbox.clone();
    std::thread::spawn(move || {
        let svc = build_service(&store, &make);
        let tasks = svc.list(Some(&here));
        let codex_ready = svc.codex_ready();
        let legacy_cloud = codex_ready && svc.supports_legacy_cloud(Path::new(&here));
        let on = svc.where_folder(Path::new(&here));
        let place = CloudWhere {
            folder_name: Some(locust_core::folders::folder_name(&here)),
            repo: on.repo.clone(),
            branch: on.branch.clone(),
        };
        let on_codex_side = !claude_picked || !tasks.is_empty();
        let environment = if on_codex_side && legacy_cloud && let Some(repo) = on.repo.as_deref() {
            Some(svc.environment(repo, Path::new(&here)))
        } else {
            None
        };
        let mut folders: Vec<(u8, CloudFolder)> = if on_codex_side
            && (on.repo.is_none() || environment == Some(CloudEnvironment::Missing))
        {
            locust_core::folders::list(&store)
                .unwrap_or_default()
                .into_iter()
                .filter(|known| known.path != here && Path::new(&known.path).is_dir())
                .take(40)
                .filter_map(|known| {
                    let other = svc.where_folder(Path::new(&known.path));
                    let repo = other.repo?;
                    let env = if codex_ready {
                        svc.environment(&repo, Path::new(&known.path))
                    } else {
                        CloudEnvironment::Unknown
                    };
                    let rank = match env {
                        CloudEnvironment::Ready => 0,
                        CloudEnvironment::Unknown => 1,
                        CloudEnvironment::Missing => 2,
                    };
                    Some((
                        rank,
                        CloudFolder {
                            id: known.id,
                            name: known.name,
                            repo,
                            path: known.path,
                            environment_ready: env == CloudEnvironment::Ready,
                        },
                    ))
                })
                .take(12)
                .collect()
        } else {
            Vec::new()
        };
        folders.sort_by_key(|(rank, _)| *rank);
        let folders = folders.into_iter().map(|(_, f)| f).collect();
        inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Answer::Loaded {
                folder: here,
                tasks,
                place,
                codex_ready,
                legacy_cloud,
                environment,
                folders,
            });
    });
}

fn refresh_pending(s: &mut State) {
    let Some(store) = s.data.clone() else { return };
    let pending_ids: Vec<String> = s
        .cloud
        .codex
        .tasks
        .iter()
        .filter(|task| {
            task.status.state == CloudState::Pending
                && !s.cloud.codex.refreshing.contains(&task.task_id)
        })
        .map(|task| task.task_id.clone())
        .collect();
    if pending_ids.is_empty() {
        return;
    }
    for task_id in pending_ids {
        s.cloud.codex.refreshing.insert(task_id.clone());
        let store = store.clone();
        let make = s.cloud.codex.make.clone();
        let inbox = s.cloud.codex.inbox.clone();
        std::thread::spawn(move || {
            let svc = build_service(&store, &make);
            let task = svc.refresh(&task_id);
            inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Answer::Refreshed { task_id, task });
        });
    }
}

/// A row may still be drawn after its source folder or task changed.
fn current_task<'a>(s: &'a State, task_id: &str) -> Option<&'a CloudTask> {
    let here = folder(s)?;
    s.cloud.codex.tasks.iter().find(|task| task.task_id == task_id && task.folder == here)
}

fn open_task(s: &mut State, task_id: &str, shown_url: &str) {
    let Some(task) = current_task(s, task_id) else { return };
    if task.browser_url().as_deref() == Some(shown_url) {
        crate::published_cards::open_web_link(s, shown_url);
    }
}

fn can_fetch_change(s: &State, task: &CloudTask) -> bool {
    !task.is_cloud_thread() && s.cloud.codex.legacy_cloud != Some(false)
}

/// Toggle showing a task's diff (`CloudTasks.tsx`'s `show`). Never applies anything.
fn show_change(s: &mut State, task_id: &str) {
    if !current_task(s, task_id).is_some_and(|task| {
        can_fetch_change(s, task) && matches!(task.status.state, CloudState::Ready | CloudState::Applied)
    }) {
        return;
    }
    if s.cloud
        .codex
        .open
        .as_ref()
        .is_some_and(|open| open.task_id == task_id)
    {
        s.cloud.codex.open = None;
        return;
    }
    let Some(store) = s.data.clone() else { return };
    s.cloud.codex.open = Some(OpenChange {
        task_id: task_id.to_owned(),
        diff: None,
        loading: true,
    });
    let id = task_id.to_owned();
    let make = s.cloud.codex.make.clone();
    let inbox = s.cloud.codex.inbox.clone();
    std::thread::spawn(move || {
        let svc = build_service(&store, &make);
        let diff = svc.diff(&id);
        inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Answer::Diff { task_id: id, diff });
    });
}

/// Apply a ready task's change into this folder (`App.tsx:11238-11248`). Called only on the person's click.
fn apply_task(s: &mut State, task_id: &str) {
    if s.cloud.codex.applying.is_some()
        || !current_task(s, task_id).is_some_and(|task| {
            can_fetch_change(s, task) && task.status.state == CloudState::Ready
        })
    {
        return;
    }
    let Some(store) = s.data.clone() else { return };
    s.cloud.codex.applying = Some(task_id.to_owned());
    let id = task_id.to_owned();
    let make = s.cloud.codex.make.clone();
    let inbox = s.cloud.codex.inbox.clone();
    std::thread::spawn(move || {
        let svc = build_service(&store, &make);
        let result = svc.apply(&id);
        inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Answer::Applied { result });
    });
}

/// Applies off-thread Codex task reads and polls pending tasks every 15 s while the panel is open.
pub(crate) fn poll(s: &mut State, now: f64) -> bool {
    let mut changed = false;
    let now_ms = (now.max(0.0) * 1000.0) as u64;
    if s.cloud.codex.on
        && (crate::composer_wiring::conversation_draft_key(s) != s.cloud.codex.on_for || !codex_picked(s))
    {
        s.cloud.codex.on = false;
        changed = true;
    }
    let current_folder = folder(s);
    let chat = if on_a_cloud_chat(s) {
        s.ledger.as_ref().map(|pane| (pane.snapshot.tip.clone(), pane.snapshot.running, pane.items.len()))
    } else { None };
    if chat.is_some() && s.cloud.codex.listed_chat != chat {
        s.cloud.codex.listed_chat = chat;
        list_folder_tasks(s);
        changed = true;
    }
    if !s.cloud.open {
        if s.cloud.codex.was_open || s.cloud.codex.open.is_some() {
            s.cloud.codex.was_open = false;
            s.cloud.codex.open = None;
            s.cloud.codex.refreshing.clear();
            changed = true;
        }
        if s.cloud.codex.listed_folder != current_folder {
            list_folder_tasks(s);
            changed = true;
        }
    } else {
        if !s.cloud.codex.was_open || s.cloud.codex.loaded_folder != current_folder {
            if s.cloud.codex.loaded_folder.is_some() && s.cloud.codex.loaded_folder != current_folder {
                s.cloud.codex.notes.clear();
                s.cloud.codex.problem = None;
                s.cloud.codex.open = None;
            }
            s.cloud.codex.next_refresh_ms = now_ms.saturating_add(REFRESH_INTERVAL_MS);
            refresh(s);
            changed = true;
        }
        let has_pending = s
            .cloud
            .codex
            .tasks
            .iter()
            .any(|task| !task.is_cloud_thread() && task.status.state == CloudState::Pending);
        // A task that is a conversation is followed by the engine, which saves how it stands: only the saved list is read.
        let followed = s.cloud.codex.tasks.iter().any(|task| task.is_cloud_thread() && task.status.state == CloudState::Pending);
        if (followed || has_pending) && now_ms >= s.cloud.codex.next_refresh_ms {
            // Set for both at once: an old task this Codex cannot ask about never moved it on, and the list was read at
            // every look.
            s.cloud.codex.next_refresh_ms = now_ms.saturating_add(REFRESH_INTERVAL_MS);
            if followed { list_folder_tasks(s); }
            if has_pending && s.cloud.codex.legacy_cloud != Some(false) {
                refresh_pending(s);
                changed = true;
            }
        }
    }

    let landed: Vec<Answer> = std::mem::take(
        &mut *s
            .cloud
            .codex
            .inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner()),
    );
    for answer in landed {
        match answer {
            Answer::Listed {
                folder: there,
                tasks,
            } => {
                if folder(s).as_deref() != Some(there.as_str()) {
                    continue;
                }
                merge_task_snapshot(s, &there, tasks);
                s.cloud.panel.codex_tasks = s.cloud.codex.tasks.len();
                changed = true;
            }
            Answer::Loaded {
                folder: there,
                tasks,
                place,
                codex_ready,
                legacy_cloud,
                environment,
                folders,
            } => {
                if folder(s).as_deref() != Some(there.as_str()) {
                    continue;
                }
                merge_task_snapshot(s, &there, tasks);
                s.cloud.codex.place = Some(place);
                s.cloud.codex.codex_ready = Some(codex_ready);
                s.cloud.codex.legacy_cloud = Some(legacy_cloud);
                // An older Codex only starts a task: that one is followed in the list.
                if legacy_cloud && s.cloud.codex.on { s.cloud.open = true; }
                s.cloud.codex.environment = environment;
                s.cloud.codex.folders = Some(folders);
                s.cloud.panel.codex_tasks = s.cloud.codex.tasks.len();
                changed = true;
            }
            Answer::Started { input, target, draft, attached, result, following } => {
                if following && let CloudStartResult::Ok { task, .. } = &result {
                    s.cloud.codex.following.insert(task.task_id.clone());
                    s.cloud.codex.legacy_cloud = Some(false);
                }
                s.cloud.codex.starting = false;
                let same_folder = folder(s).as_deref() == Some(input.folder.as_str());
                let same_teammate = owner(s) == input.teammate_id;
                let current = crate::composer_wiring::conversation_draft_key(s);
                let owner = target.as_ref().map(|target| s.drafts.resolved(target));
                let same_box = owner.is_some() && owner == current && same_folder && same_teammate;
                if matches!(&result, CloudStartResult::Ok { .. })
                    && let Some(key) = &owner
                    && current.as_ref() != Some(key)
                {
                    // An unresolved pending alias can name a different
                    // project's parked packet. A named (including promoted)
                    // record has the exact identity; an unnamed one does not.
                    if key.starts_with("pending:") {
                        s.send_refusals.insert(key.clone(), "The cloud task started, but this draft could not be matched to it. Check before sending again.".into());
                    } else {
                        s.drafts.consume_exact(key, &draft, &attached);
                    }
                }
                if same_box {
                    let clear_draft = s.draft.text == draft && s.attached == attached;
                    finish_start(s, result, clear_draft);
                } else {
                    match result {
                        CloudStartResult::Ok { task, notes } => {
                            if same_folder {
                                s.cloud.codex.notes_for = Some(task.task_id.clone());
                                s.cloud.codex.tasks.retain(|entry| entry.task_id != task.task_id);
                                s.cloud.codex.tasks.push(task);
                                s.cloud.panel.codex_tasks = s.cloud.codex.tasks.len();
                            }
                            s.cloud.codex.notes = notes;
                        }
                        CloudStartResult::Err { message, .. } => {
                            s.cloud.codex.problem = Some(message);
                        }
                    }
                    s.cloud.open = true;
                }
                changed = true;
            }
            Answer::Finished { task, notes } => {
                s.cloud.codex.following.remove(&task.task_id);
                if folder(s).as_deref() == Some(task.folder.as_str()) {
                    if s.cloud.codex.notes_for.as_deref() == Some(task.task_id.as_str()) {
                        s.cloud.codex.notes = notes;
                    }
                    if let Some(row) = s.cloud.codex.tasks.iter_mut().find(|row| row.task_id == task.task_id) {
                        *row = task;
                    } else {
                        s.cloud.codex.tasks.push(task);
                    }
                    s.cloud.panel.codex_tasks = s.cloud.codex.tasks.len();
                }
                changed = true;
            }
            Answer::Refreshed { task_id, task } => {
                s.cloud.codex.refreshing.remove(&task_id);
                if let Some(updated) = task
                    && let Some(entry) = s
                        .cloud
                        .codex
                        .tasks
                        .iter_mut()
                        .find(|t| t.task_id == updated.task_id)
                {
                    *entry = updated;
                    changed = true;
                }
            }
            Answer::Diff { task_id, diff } => {
                if let Some(open) = s.cloud.codex.open.as_mut()
                    && open.task_id == task_id
                {
                    open.diff = diff;
                    open.loading = false;
                    changed = true;
                }
            }
            Answer::Applied { result } => {
                s.cloud.codex.applying = None;
                match result {
                    CloudApplyResult::Ok { task } => {
                        if let Some(entry) = s
                            .cloud
                            .codex
                            .tasks
                            .iter_mut()
                            .find(|t| t.task_id == task.task_id)
                        {
                            *entry = task;
                        }
                        s.cloud.codex.problem = None;
                    }
                    CloudApplyResult::Err { message } => {
                        s.cloud.codex.problem = Some(message);
                    }
                }
                changed = true;
            }
        }
    }
    changed
}

fn created_key(iso: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(iso)
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0)
}

fn newest_first(tasks: &[CloudTask]) -> Vec<&CloudTask> {
    let mut ordered: Vec<&CloudTask> = tasks.iter().collect();
    ordered.sort_by(|left, right| {
        created_key(&right.created_at)
            .cmp(&created_key(&left.created_at))
            .then_with(|| right.created_at.cmp(&left.created_at))
    });
    ordered
}

fn change_counts(task: &CloudTask) -> Option<String> {
    let added = task.status.added?;
    let removed = task.status.removed.unwrap_or(0);
    let files = task.status.files.unwrap_or(0);
    let noun = if files == 1 { "file" } else { "files" };
    Some(format!("+{added} \u{2212}{removed} in {files} {noun}"))
}

// A panel load can finish after a receipt or terminal event reached the window.
fn merge_task_snapshot(s: &mut State, folder: &str, mut tasks: Vec<CloudTask>) {
    for task in &s.cloud.codex.tasks {
        if !task.is_cloud_thread() || task.folder != folder {
            continue;
        }
        match tasks.iter_mut().find(|row| row.task_id == task.task_id) {
            Some(row) if row.status.state == CloudState::Pending => *row = task.clone(),
            None => tasks.push(task.clone()),
            _ => {}
        }
    }
    s.cloud.codex.tasks = tasks;
}

fn status_line(task: &CloudTask, now: chrono::DateTime<chrono::Utc>) -> String {
    let counts = change_counts(task);
    match task.status.state {
        CloudState::Pending => {
            let ago = locust_core::home_team_state::ago_label(&task.created_at, now)
                .unwrap_or_else(|| "just now".into());
            format!("Working in the cloud · started {ago}")
        }
        CloudState::Ready if task.is_cloud_thread() => "Cloud turn completed".into(),
        CloudState::Ready => match counts {
            Some(c) => format!("Ready · {c}"),
            None => "Ready".into(),
        },
        CloudState::Applied => {
            let when = task
                .applied_at
                .as_deref()
                .and_then(|at| locust_core::home_team_state::ago_label(at, now));
            let mut out = match when {
                Some(w) if !w.is_empty() => format!("Applied to this folder {w}"),
                _ => "Applied to this folder".into(),
            };
            if let Some(c) = counts {
                out.push_str(&format!(" · {c}"));
            }
            out
        }
        CloudState::Failed => FAILED_STATUS.into(),
        CloudState::Unknown => UNKNOWN_STATUS.into(),
    }
}

fn open_folder(s: &mut State, path: &str, tx: &mut Tx) {
    if s.data.is_none() { return; }
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    if let Err(e) = crate::pages::open_project_folder(s, Path::new(path), &now, tx) {
        s.status = e;
        s.status_tone = StatusTone::Amber;
    }
}

pub(super) fn problem_view(s: &State, p: &Palette) -> Option<El> {
    let l = crate::look::controls::Look::of(p);
    s.cloud.codex.problem.as_ref().map(|problem| super::claude_cloud_panel::cloud_note(&l, problem.clone())
        .key("codex-cloud-problem").role("alert").color(l.c("amber-text")))
}

/// Codex's section of the cloud panel, drawn under Claude's sessions.
pub(crate) fn view(s: &State, p: &Palette) -> Option<El> {
    if !codex_side(s) {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    use super::claude_cloud_panel::{cloud_note, description, icon_action};
    use crate::look::{controls::{button, Tone}, icons};
    let note = |words: String| cloud_note(&l, words);
    let codex = &s.cloud.codex;
    let ordered = newest_first(&codex.tasks);
    let now = chrono::Utc::now();
    let repo = codex
        .place
        .as_ref()
        .and_then(|place| place.repo.as_deref())
        .or_else(|| s.cloud.panel.place.as_ref().and_then(|p| p.repo.as_deref()));

    let mut body = col()
        .key("codex-cloud-tasks")
        .w_full()
        .gap(l.t.px("space-5"));
    if codex.codex_ready == Some(false) {
        body = body.child(note(CODEX_NOT_READY.into()).key("codex-cloud-not-ready"));
    }

    for (idx, line) in codex.notes.iter().enumerate() {
        body = body.child(note(line.clone()).key(format!("codex-cloud-note-{idx}")));
    }

    if let Some(repo) = repo
        && codex.codex_ready != Some(false)
        && codex.environment == Some(CloudEnvironment::Missing)
    {
        let mut missing = col()
            .key("codex-cloud-no-env")
            .w_full()
            .gap(6.0)
            .child(note(format!(
                "{repo} has no Codex Cloud environment yet, so a task sent from here would be refused. \
                 Make one in the Codex app: Settings > Legacy Codex Cloud, pick this repository, then Save and publish."
            )));
        match &codex.folders {
            None => {
                missing = missing.child(note(CHECKING_ENV_FOLDERS.into()));
            }
            Some(folders) => {
                let ready: Vec<&CloudFolder> =
                    folders.iter().filter(|f| f.environment_ready).collect();
                if !ready.is_empty() {
                    missing = missing.child(note(USE_FOLDER_WITH_ENV.into()));
                    for other in ready {
                        let path = other.path.clone();
                        missing = missing.child(
                            row()
                                .key(format!("codex-cloud-env-folder-{}", other.id))
                                .w_full()
                                .gap(8.0)
                                .center_y()
                                .child(
                                    text(other.name.clone())
                                        .font(l.ty.body)
                                        .color(l.c("text-primary")),
                                )
                                .child(
                                    text(other.repo.clone())
                                        .font(description(&l).mono())
                                        .color(l.c("text-muted"))
                                        .shrink(),
                                )
                                .child(
                                    button(&l, "Open", Tone::Neutral, false)
                                        .key(format!("codex-cloud-env-open-{}", other.id))
                                        .on_press_tx(move |s: &mut State, tx| open_folder(s, &path, tx)),
                                ),
                        );
                    }
                }
            }
        }
        missing = missing.child(
            icon_action(&l, &icons::FOLDER, "Choose a folder…")
                .key("codex-cloud-env-choose")
                .on_press_tx(|_s: &mut State, tx: &mut Tx| crate::home_panel::choose_folder(tx)),
        );
        body = body.child(missing);
    }

    if ordered.is_empty()
        && repo.is_some()
        && codex.codex_ready != Some(false)
        && codex.environment != Some(CloudEnvironment::Missing)
    {
        let words = if codex.legacy_cloud == Some(false) {
            "Pick Cloud in the chat-type menu and describe a task for this GitHub repository."
        } else {
            EMPTY_STATE
        };
        body = body.child(note(words.into()).key("codex-cloud-empty"));
    }

    for task in ordered {
        body = body.child(task_row(s, task, now, &l, p));
    }

    Some(body)
}

fn diff_section(
    s: &State,
    task_id: &str,
    open: &OpenChange,
    l: &crate::look::controls::Look,
    p: &Palette,
) -> El {
    let mut box_el = col()
        .key(format!("codex-task-diff-view-{task_id}"))
        .w_full()
        .gap(6.0);
    if open.loading {
        return box_el.child(
            text(READING_CHANGE)
                .key(format!("codex-task-diff-loading-{task_id}"))
                .font(l.ty.body)
                .color(l.c("text-secondary"))
                .w_full()
                .wrap(),
        );
    }
    let Some(raw) = open.diff.as_deref() else {
        return box_el.child(
            text(NO_CHANGE_RETURNED)
                .key(format!("codex-task-diff-none-{task_id}"))
                .font(l.ty.body)
                .color(l.c("text-secondary"))
                .w_full()
                .wrap(),
        );
    };
    let files = changes::parse(raw);
    for file in &files {
        let (added, removed) = file.counts();
        let mut head = row()
            .w_full()
            .gap(6.0)
            .center_y()
            .child(
                text(file.path.clone())
                    .font(l.ty.mono)
                    .color(l.c("text-primary"))
                    .shrink(),
            );
        if file.status != "MODIFIED" {
            head = head.child(
                text(file.status.to_ascii_lowercase())
                    .font(l.ty.mono)
                    .color(l.c("text-secondary")),
            );
        }
        if added > 0 || removed > 0 {
            head = head.child(
                text(changes::line_counts(added, removed))
                    .font(l.ty.mono)
                    .color(l.c("text-secondary")),
            );
        }
        box_el = box_el.child(col().key(format!("codex-task-file-{task_id}-{}", file.path))
            .role("region").label(format!("Changes to {}", file.path)).w_full().gap(2.0).child(head)
            .child(crate::diff_view::diff_view(s, crate::diff_view::Place::of(task_id, file), file,
                false, None, (None, false), None, p)));
    }
    box_el
}

fn task_row(
    s: &State,
    task: &CloudTask,
    now: chrono::DateTime<chrono::Utc>,
    l: &crate::look::controls::Look,
    p: &Palette,
) -> El {
    use crate::look::{controls::{Tone, button, primary_button}, icons};
    use super::claude_cloud_panel::{APPLY_HELP, icon_action, task_prompt, task_shell, task_state};
    let codex = &s.cloud.codex;
    let title = task
        .status
        .title
        .as_deref()
        .unwrap_or(&task.prompt)
        .to_owned();
    let can_fetch = can_fetch_change(s, task);
    let detached = task.is_cloud_thread()
        && task.status.state == CloudState::Pending
        && !codex.following.contains(&task.task_id);
    let state = if detached || (!task.is_cloud_thread() && !can_fetch && task.status.state == CloudState::Pending) {
        CloudState::Unknown
    } else {
        task.status.state
    };
    let line = if detached {
        "The Cloud task may still be running.".into()
    } else if state == task.status.state {
        status_line(task, now)
    } else {
        UNKNOWN_STATUS.into()
    };
    let showing = codex
        .open
        .as_ref()
        .is_some_and(|open| open.task_id == task.task_id);
    let tone = match state {
        CloudState::Ready | CloudState::Applied => "lime-text",
        CloudState::Failed => "amber-text",
        _ => "text-secondary",
    };
    let mut el = task_shell(l, &title).key(format!("codex-task-{}", task.task_id))
        .child(task_prompt(l, title).key(format!("codex-task-title-{}", task.task_id)))
        .child(task_state(l, line, tone, state == CloudState::Pending)
            .key(format!("codex-task-state-{}", task.task_id)));

    let mut actions = row().w_full().gap(6.0).flex_wrap();
    if can_fetch && matches!(state, CloudState::Ready | CloudState::Applied) {
        let id = task.task_id.clone();
        let label = if showing {
            "Hide the change"
        } else {
            "Show the change"
        };
        actions = actions.child(
            icon_action(l, &icons::DIFF, label).expanded(showing)
                .key(format!("codex-task-diff-{}", task.task_id))
                .on_press(move |s: &mut State| show_change(s, &id)),
        );
    }
    if can_fetch && state == CloudState::Ready {
        let id = task.task_id.clone();
        let busy = codex.applying.is_some();
        let label = if codex.applying.as_deref() == Some(task.task_id.as_str()) {
            "Applying…"
        } else {
            "Apply to this folder"
        };
        actions = actions.child(
            primary_button(l, label, busy).help(APPLY_HELP)
                .key(format!("codex-task-apply-{}", task.task_id))
                .on_press(move |s: &mut State| apply_task(s, &id)),
        );
    }
    if let Some(shown_url) = task.browser_url() {
        let id = task.task_id.clone();
        actions = actions.child(
            button(l, "Open in Codex", Tone::Neutral, false).help("The task in Codex, in your browser")
                .key(format!("codex-task-open-{}", task.task_id))
                .on_press(move |s: &mut State| open_task(s, &id, &shown_url)),
        );
    }
    el = el.child(actions);
    if task.is_cloud_thread() {
        el = el.child(super::claude_cloud_panel::cloud_note(
            l, format!("Cloud thread {}", task.task_id),
        ));
    }
    if !can_fetch && task.applied_at.is_none() {
        let words = if task.is_cloud_thread() { CLOUD_THREAD_CHANGES } else { LEGACY_CLOUD_CHANGES };
        el = el.child(super::claude_cloud_panel::cloud_note(l, words));
    }
    if can_fetch && showing && let Some(open) = &codex.open {
        el = el.child(diff_section(s, &task.task_id, open, l, p));
    }
    el
}

#[cfg(test)]
#[path = "cloud_tasks_tests.rs"]
mod cloud_tasks_tests;

#[cfg(test)]
#[path = "cloud_tasks_apply_tests.rs"]
mod cloud_tasks_apply_tests;

#[cfg(test)]
#[path = "cloud_tasks_more_tests.rs"]
mod cloud_tasks_more_tests;

#[cfg(test)]
#[path = "cloud_tasks_send_tests.rs"]
mod cloud_tasks_send_tests;

#[cfg(test)]
#[path = "cloud_tasks_sidebar_tests.rs"]
mod cloud_tasks_sidebar_tests;
