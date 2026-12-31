//! A Codex Cloud task as a conversation's turn. It crosses the gates every send crosses, takes the ordinary run slot and
//! writes an ordinary ledger; its agent is in the cloud (`runtime::codex_cloud`). A turn in such a conversation goes on
//! in the cloud, never on this computer by itself, whoever sends it: the window, a phone, the queue or another app.
use super::*;
use crate::cloud_task_service::CloudTaskService;
use crate::cloud_tasks::{CloudState, CloudTask};
use crate::runtime::codex_cloud::{self, Before, CodexCloud, Look};

/// The turns that were following a cloud task, so the engine finds them again after Locust was closed.
pub(crate) const FOLLOWED: &str = "codex-cloud-turns.json";
/// The mark in a turn's own record.
pub(crate) const MARK: &str = "codexCloud";

const NO_FILES: &str = "Files on this computer cannot go with a cloud task. Take them off, or put what they say in your message.";
const NO_EDIT: &str = "An earlier message of a cloud task cannot be changed. Send what you want changed as a new message.";
const NO_SIDE: &str = "A question on the side cannot be asked about a cloud task. Send it as a message instead.";
const TASK_UNKNOWN: &str = "Locust does not know whether this chat's first message reached Codex Cloud, so it cannot go on from here. Look for the task in Codex, or start a new cloud chat.";
const NOT_INSTALLED: &str = "Codex is not installed on this computer, so Locust cannot reach Codex Cloud.";
const OLD_CODEX: &str = "This version of Codex cannot start a cloud task Locust can follow. Update Codex, then send it again.";
const NOT_CODEX: &str = "Only a Codex model can work in Codex Cloud. Pick one, or turn Cloud off.";
const OWN_CHAT: &str = "A cloud task starts a conversation of its own. Start a new conversation, then send it there.";
/// Following a task takes Codex's own view of it, in a terminal of its own, which Locust has on a Mac and on Linux.
pub const CAN_FOLLOW: bool = cfg!(unix);
const NOT_FOLLOWED_HERE: &str =
    "Locust cannot follow a cloud task on Windows yet. Open it in Codex to go on with it there, or pick another agent to go on here.";
const MOVED_ON: &str = "The conversation moved on before this reply could start. Send it again.";

#[cfg(test)]
thread_local! {
    /// A stand-in for Codex: the program that is run, and its view of a conversation.
    pub(super) static STAND_IN: std::cell::RefCell<Option<(PathBuf, Look)>> = const { std::cell::RefCell::new(None) };
    /// This thread's sends are answered as they are on Windows.
    pub(super) static AS_ON_WINDOWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn marked(metadata: &Value) -> bool {
    metadata[MARK] == true
}

/// Whether this send belongs in Codex Cloud: asked for with a new conversation, or going on with one that is there.
/// Another agent picked for the conversation is a hand-off to this computer, as from any other turn.
pub(super) fn wanted(job: &Send, origin: &Origin, runtime: &str) -> bool {
    if origin.codex_cloud { return true; }
    if runtime != "codex" { return false; }
    let tip = match (crate::side_question::parse_started_by(origin.started_by.as_ref()), &origin.rewind, &job.conversation) {
        (Some(side), ..) => Some(side.of),
        _ if origin.slot.is_some() => return false,
        (None, Some(rewind), _) => Some(rewind.tip.clone()),
        (None, None, Some(conversation)) => real_tip(conversation).ok(),
        (None, None, None) => return false,
    };
    tip.and_then(|tip| turn_header(&tip)).is_some_and(|metadata| marked(&metadata))
}

/// The messages of this conversation, from `tip` back, that asked in the same words. One without an answer may never have
/// reached the cloud.
fn asked_before(tip: Option<&str>, prompt: &str) -> Before {
    let mut at = tip.map(str::to_owned);
    let mut seen = HashSet::new();
    let mut before = Before::default();
    while let Some(id) = at.take() && seen.len() < 512 && seen.insert(id.clone()) {
        let Some(turn) = turn_records(&id).filter(|turn| marked(&turn.metadata)) else { break };
        let answered = turn.events.iter().any(|e| matches!(e["type"].as_str(), Some("message.delta" | "run.completed")));
        if codex_cloud::same_words(turn.metadata["prompt"].as_str().unwrap_or_default(), prompt) {
            if answered { before.answered += 1; }
            else if turn.events.iter().any(|e| e["type"] == "run.started") { before.maybe += 1; }
        }
        at = turn.metadata["continuesFrom"]["missionId"].as_str().map(str::to_owned);
    }
    before
}

struct Tools {
    program: PathBuf,
    env: Vec<(&'static str, String)>,
    look: Look,
}

fn tools(store: &Store, account: Option<&str>, folder: &Path) -> Result<Tools, String> {
    if !CAN_FOLLOW { return Err(NOT_FOLLOWED_HERE.into()); }
    #[cfg(test)]
    if AS_ON_WINDOWS.get() { return Err(NOT_FOLLOWED_HERE.into()); }
    #[cfg(test)]
    if let Some((program, look)) = STAND_IN.with(|held| held.borrow().clone()) {
        return Ok(Tools { program, env: Vec::new(), look });
    }
    #[cfg(any(test, feature = "test-hooks"))]
    if crate::invariants::lock(&hooks::STATE).0.is_some() {
        return Err("Cloud is not available in this window.".into());
    }
    let program = crate::runtime::discovery::find().map_err(|_| NOT_INSTALLED)?;
    if crate::cloud_task_service::installed_cli(&program, folder) != Some(crate::cloud_tasks::CloudCli::Exec) {
        return Err(OLD_CODEX.into());
    }
    let env = account_launch_env(store, "codex", account)?;
    let look = codex_cloud::look_with(program.clone(), folder.to_path_buf(), env.clone());
    Ok(Tools { program, env, look })
}

/// None yet, or a list that says nothing readable, follows nothing; one the disk refused is not written over.
fn followed(store: &Store) -> Result<Vec<String>, String> {
    let held = match std::fs::read(store.root().join(FOLLOWED)) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes).ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err("Locust could not read its list of cloud conversations.".into()),
    };
    Ok(held.and_then(|held| held["missions"].as_array().map(|rows| rows.iter()
            .filter_map(|id| id.as_str()).filter(|id| crate::ledger::safe_id(id)).map(str::to_owned).collect()))
        .unwrap_or_default())
}

/// The cloud tasks Locust follows, as the window asks: a turn among these goes on, though the process its id names is
/// gone and nothing was heard of it for long. Codex Cloud tells no steps, and a restarted engine takes a task up again
/// under the id it had.
///
/// One it could not go back to is kept for the next start, and nobody follows it until then.
pub(crate) fn followed_now() -> Vec<String> {
    let Some(store) = super::store() else { return Vec::new() };
    let unreached = unreached(&store);
    followed(&store).unwrap_or_default().into_iter().filter(|id| !unreached.contains(id)).collect()
}

fn unreached(store: &Store) -> Vec<String> {
    std::fs::read(store.root().join(FOLLOWED)).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|held| held["unreached"].as_array().map(|rows| rows.iter().filter_map(|id| id.as_str()).map(str::to_owned).collect()))
        .unwrap_or_default()
}

/// One writer at a time: up to eight turns begin and end by themselves.
fn change_followed(store: &Store, change: impl FnOnce(&mut Vec<String>)) -> Result<(), String> {
    change_both(store, |held, _| change(held))
}

fn change_both(store: &Store, change: impl FnOnce(&mut Vec<String>, &mut Vec<String>)) -> Result<(), String> {
    static WRITING: Mutex<()> = Mutex::new(());
    let _one = crate::invariants::gate(&WRITING);
    let _others = crate::shared_write::hold(store.root(), "codex-cloud-turns")?;
    let (mut held, mut lost) = (followed(store)?, unreached(store));
    let before = (held.clone(), lost.clone());
    change(&mut held, &mut lost);
    lost.retain(|id| held.contains(id));
    if (&held, &lost) == (&before.0, &before.1) { return Ok(()); }
    let mut file = json!({"missions": held});
    if !lost.is_empty() { file["unreached"] = json!(lost); }
    store.save_json(FOLLOWED, &file)
}

struct Following {
    id: String,
    teammate: Teammate,
    /// The row in the Cloud tasks panel; its id comes with the thread.
    row: Option<CloudTask>,
}

/// What the panel's row says from now on. The conversation is the record; a row that cannot be saved is only not listed.
fn keep_row(store: &Store, row: &Mutex<Option<CloudTask>>, change: impl FnOnce(&mut CloudTask)) {
    if let Some(row) = crate::invariants::lock(row).as_mut() {
        change(row);
        if !row.task_id.is_empty() {
            let _ = CloudTaskService::rows_of(store).remember(row);
        }
    }
}

pub(super) fn send(job: Send, origin: Origin, store: Store, mode: Mode, clock: crate::start_timing::Clock,
    account: Option<String>, expected_tip: Option<&str>) -> Result<Started, String> {
    if crate::side_question::parse_started_by(origin.started_by.as_ref()).is_some() { return Err(NO_SIDE.into()); }
    if origin.rewind.is_some() { return Err(NO_EDIT.into()); }
    if !origin.picked_files.is_empty() || crate::attachments_for_run::names_an_unpicked_file(&job.prompt, &origin.picked_files) {
        return Err(NO_FILES.into());
    }
    if job.teammate.runtime.as_deref().unwrap_or("codex") != "codex" { return Err(NOT_CODEX.into()); }
    if let Some(why) = crate::org_policy::unmetered_refusal(Some(&crate::org_policy::current()), "codex", None, "auto", true, account.is_some()) {
        return Err(why);
    }
    let previous = job.conversation.as_deref().map(real_tip).transpose()?;
    if expected_tip.is_some_and(|expected| previous.as_deref() != Some(expected)) { return Err(MOVED_ON.into()); }
    let mut thread = None;
    if let Some(tip) = &previous {
        // One that Locust is still going back to after a restart runs too.
        let going_back = || followed(&store).is_ok_and(|held| held.contains(tip))
            && turn_records(tip).is_some_and(|turn| !turn.events.iter().any(|e| e["type"].as_str().is_some_and(terminal)));
        if owns(tip) || prior_of(tip)?.running || going_back() {
            return Err("A turn is still running in that conversation. Wait for it or stop it first.".into());
        }
        thread = prior_of(tip)?.thread.filter(|thread| crate::cloud_tasks::is_cloud_thread(thread));
    }
    if let Some(tip) = &previous {
        let Some(turn) = turn_records(tip).filter(|turn| marked(&turn.metadata)) else { return Err(OWN_CHAT.into()) };
        // Its task may be there without Locust knowing which one it is: a second one would begin without the first's words.
        let unsure = |e: &Value| e["type"] == "run.failed"
            && e["payload"]["message"].as_str().is_some_and(|why| why.contains(codex_cloud::START_UNCERTAIN));
        if thread.is_none() && turn.events.iter().any(unsure) { return Err(TASK_UNKNOWN.into()); }
    }
    let recorded = previous.as_deref().and_then(turn_records).and_then(|t| t.metadata["workspaceId"].as_str().map(str::to_owned));
    let folder = match run_folder_choice(&store, store.electron(), &job.teammate, origin.folder.clone(), recorded.as_deref())? {
        RunFolder::Here(folder) => folder.canonicalize().map_err(|_| "That folder could not be opened.")?,
        other => return Err(other.refusal().unwrap_or_default()),
    };
    let lease = (crate::restored_folders::hold_run_folders(&store, &[&folder])?, account_use_lease(&store, "codex", account.as_deref())?);
    let tools = tools(&store, account.as_deref(), &folder)?;
    // A first message needs a repository the cloud can take; one that goes on has its copy there already.
    let (row, notes) = if thread.is_none() {
        let (mut row, notes) = CloudTaskService::rows_of(&store).new_row(&folder, &job.prompt)?;
        row.teammate_id = (!is_nobody(&job.teammate)).then(|| job.teammate.id.clone());
        (Some(row), notes)
    } else { (None, Vec::new()) };
    // A task that is there keeps the model and the level it began with, whatever is picked now, and its record says those.
    let began = thread.as_ref().and(previous.as_deref()).and_then(turn_records)
        .map(|turn| (turn.metadata["model"].as_str().map(str::to_owned), turn.metadata["effort"].as_str().map(str::to_owned)));
    let (model, effort) = began.unwrap_or_else(|| (job.model.clone().or_else(|| job.teammate.model.clone()), job.effort.clone()));
    let model = model.filter(|m| !m.is_empty() && m != "account-default");
    let id = new_id();
    let anchor = job.conversation.clone().unwrap_or_else(|| id.clone());
    let flag = Arc::new(AtomicBool::new(false));
    let registered = register_turn(&id, &anchor, &job.teammate, &folder, "codex", account.as_deref(), None, None, &flag, None, true, previous.as_deref())?;
    if let Some(conversation) = &job.conversation
        && real_tip(conversation)? != previous.as_deref().unwrap_or_default() {
        return Err(MOVED_ON.into());
    }
    let args = codex_cloud::exec_args(thread.as_deref(), model.as_deref(), effort.as_deref(), &job.prompt);
    let continuation = previous.as_ref().map(|tip| Continuation { mission_id: tip.clone(), thread: thread.clone() });
    // The mode is only what was asked for: Codex Cloud is told none. It may change its own copy of the repository, and a
    // record has to say what a turn could do: one that says nothing is not opened by the Electron app.
    let mut extra = json!({"cwd": folder, "workspaceId": crate::workspace_settings::workspace_id_for(&folder),
        "mode": mode.as_str(), "sandbox": "workspace-write", "peerDeliveryFailed": false, "receivedPeerCount": 0,
        "resolvedRouteId": route_id_at_start("codex", model.as_deref(), account.as_deref())});
    extra[MARK] = json!(true);
    if let Some(effort) = &effort { extra["effort"] = json!(effort); }
    if let Some(account) = &account { extra["account"] = json!(account); }
    if let Some(by) = &origin.started_by { extra["startedBy"] = by.clone(); }
    if let Some(relay) = &origin.relay { extra["relay"] = relay.clone(); }
    if let Some(marker) = origin.window_send_id.as_deref().filter(|id| crate::ledger::safe_id(id)) { extra["windowSendId"] = json!(marker); }
    let unsaved = |e: io::Error| format!("Locust could not save this conversation, so nothing was started: {e}");
    // Before there is a turn at all: one that Locust would not find again after a restart is not begun, and one it
    // finds with no task named says so. Whatever fails from here on takes the note away again.
    let told = id.clone();
    change_followed(&store, |held| held.push(told))
        .map_err(|why| format!("Locust could not note this cloud task, so it did not start it. {why}"))?;
    let forget = || { let _ = change_followed(&store, |held| held.retain(|one| one != &id)); };
    let mut writer = LedgerWriter::create_runtime_with(&store, &id, &job.prompt, model.as_deref().unwrap_or("account-default"),
        &tools.program.to_string_lossy(), "codex", &args, continuation.as_ref(), &extra)
        .inspect_err(|_| forget()).map_err(unsaved)?;
    let not_begun = |writer: &mut LedgerWriter, why: String| {
        record_failure(writer, false, &io::Error::other(why.clone()));
        forget();
        why
    };
    for note in notes {
        let kept = writer.append("adapter.diagnostic", json!({"level": "info", "code": "codex.cloud_note", "terminal": false, "message": note, "evidence": {"redacted": true}}), None);
        if let Err(e) = kept { return Err(not_begun(&mut writer, unsaved(e))); }
    }
    if !is_nobody(&job.teammate) {
        if let Err(why) = crate::people::record_owner(&store, &id, &job.teammate.id) { return Err(not_begun(&mut writer, why)); }
        approvals_channel().register_teammate(&id, &job.teammate.id);
        let mut route = json!({"runtime": "codex", "model": model.as_deref().unwrap_or("account-default"), "mode": mode.as_str()});
        if let Some(effort) = &effort { route["effort"] = json!(effort); }
        if let Some(account) = &account { route["account"] = json!(account); }
        let _ = crate::people::remember_route_of_start(&store, &job.teammate.id, &route);
    }
    let began = clock.clone();
    clock.track(origin.window_send_id.as_deref(), "codex");
    writer.when_began(Box::new(move || began.began()));
    clock.admitted(&id);
    clock.show(crate::start_timing::Phase::StartingRuntime);
    let turn = Turn { prompt: job.prompt.clone(), folder: folder.clone(), model: model.clone(), effort: effort.clone(),
        resume: thread, mode, approvals: None, mission_id: id.clone(), run_id: format!("run_{id}") };
    let runtime = CodexCloud::new(tools.program, tools.env, tools.look).asked_before(asked_before(previous.as_deref(), &job.prompt));
    follow(Following { id: id.clone(), teammate: job.teammate, row },
        store, runtime, Some(turn), writer, flag, registered, lease)?;
    Ok(Started { conversation_id: anchor, mode: mode.as_str().into(), turn: Some(id) })
}

#[allow(clippy::too_many_arguments)]
fn follow<L: std::marker::Send + 'static>(what: Following, store: Store, mut runtime: CodexCloud, turn: Option<Turn>, mut writer: LedgerWriter,
    flag: Arc<AtomicBool>, registered: Registered, lease: L) -> Result<(), String> {
    #[cfg(any(test, feature = "test-hooks"))]
    let counted = TurnThread::begin();
    let row = Arc::new(Mutex::new(what.row.clone()));
    let (row_for, store_for) = (row.clone(), store.clone());
    runtime.on_thread(Box::new(move |thread| keep_row(&store_for, &row_for, |row| row.task_id = thread.to_owned())));
    std::thread::Builder::new().name("codex-cloud-turn".into()).spawn(move || {
        let _lease = lease;
        #[cfg(any(test, feature = "test-hooks"))]
        let _counted = counted;
        let channel = approvals_channel();
        let mission = what.id.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // Stopped, or Locust closed, before anything was sent: nothing is.
            if turn.is_some() && (flag.load(Ordering::Acquire) || CLOSING.load(Ordering::Acquire)) {
                record_failure(&mut writer, true, &io::Error::other("stopped before it was sent"));
                return DriveEnd::DurableTerminal;
            }
            if let Some(turn) = &turn && let Err(error) = runtime.start(turn) {
                record_failure(&mut writer, flag.load(Ordering::Acquire), &error);
                return DriveEnd::DurableTerminal;
            }
            let pipe = Pipe { max_waiting: MAX_WAITING_EVENTS, before_append: &|_| {} };
            drive_runtime_controlled(&mut runtime, &mut writer, &flag, &mut None, &channel, &mission, &store, pipe, Some(&CLOSING))
        }));
        // Ends the line to the cloud, not the task.
        drop(runtime);
        release_and_flush_approvals(&mut writer, &channel, &mission);
        drop(writer);
        let end = result.unwrap_or(DriveEnd::Unknown);
        if end != DriveEnd::DurableTerminal {
            // Locust is closing, or could not write: the task may go on, and the next start of the engine finds it.
            drop(registered);
            relay().on_slot_released();
            crate::rooms::on_slot_released(&store);
            crate::engine_api::changed();
            return;
        }
        let ending = turn_records(&mission).and_then(|turn| turn.events.iter().rev()
            .find_map(|e| e["type"].as_str().filter(|kind| terminal(kind)).map(str::to_owned)));
        keep_row(&store, &row, |row| row.status.state = match ending.as_deref() {
            Some("run.completed") => CloudState::Ready,
            Some("run.failed") => CloudState::Failed,
            _ => CloudState::Unknown,
        });
        if let Err(why) = change_followed(&store, |held| held.retain(|id| id != &mission)) {
            eprintln!("A cloud task that ended is still noted as followed: {why}");
        }
        drop(registered);
        live_handoff::writer_finished(&mission);
        crate::approval_record_note::on_run_ended(&store, &mission);
        crate::chat_host::on_run_ended(&mission);
        // Codex was given the person's words and no briefing, so nothing it says is a message to a teammate or a memory.
        let peer = crate::people::peer_roster_entry(&store, &what.teammate.id);
        relay().on_run_ended(&crate::relay::EndedMission { mission_id: mission.clone(), peer, relay: None });
        crate::rooms::on_run_ended(&store, &mission);
        // What another app sent while it worked waited for this.
        crate::app_queue::on_run_ended(&mission);
        crate::engine_api::changed();
    }).map(|_| ()).map_err(|e| format!("The cloud task could not be followed: {e}"))
}

/// Goes back to every cloud task Locust was following when it closed: it went on without us. Only the engine that owns
/// the profile does this, once, as it starts.
pub(crate) fn rejoin_all(store: &Store) {
    for id in followed(store).unwrap_or_default() {
        if owns(&id) || CLOSING.load(Ordering::SeqCst) { continue; }
        match rejoin(store, &id) {
            Ok(true) => { let _ = change_both(store, |_, lost| lost.retain(|one| one != &id)); }
            // It ended, or it is not here any more.
            Ok(false) => { let _ = change_followed(store, |held| held.retain(|one| one != &id)); }
            // Kept for the next start.
            Err(why) => {
                let _ = change_both(store, |_, lost| if !lost.contains(&id) { lost.push(id.clone()) });
                push_relay_notice(&id, &format!("Locust could not go back to this cloud task: {why}"), "warning");
                crate::engine_api::changed();
            }
        }
    }
}

fn rejoin(store: &Store, id: &str) -> Result<bool, String> {
    let Some(turn) = turn_records(id) else {
        // A record the disk would not give just now is not one that is gone.
        return match find_ledger(id).map(std::fs::read) {
            Some(Err(_)) => Err("its record could not be read.".into()),
            _ => Ok(false),
        };
    };
    if !marked(&turn.metadata) || turn.events.iter().any(|e| e["type"].as_str().is_some_and(terminal)) { return Ok(false); }
    let text = |key: &str| turn.metadata[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    let folder = turn.metadata["command"]["cwd"].as_str().map(PathBuf::from).filter(|dir| dir.is_dir())
        .ok_or("its folder is not there any more.")?;
    // A follow-up was sent to a task known before Codex answered for it.
    let thread = turn.events.iter().find_map(|e| e["payload"]["runtimeThreadId"].as_str())
        .or_else(|| turn.metadata["continuesFrom"]["runtimeThreadId"].as_str()).map(str::to_owned);
    let mut writer = LedgerWriter::reopen(store, id).map_err(|e| e.to_string())?;
    let Some(thread) = thread.filter(|thread| crate::cloud_tasks::is_cloud_thread(thread)) else {
        // Closed before Codex named the task: it may have started, and nothing here can say.
        record_failure(&mut writer, false, &io::Error::other(codex_cloud::START_UNCERTAIN));
        return Ok(false);
    };
    let tools = tools(store, text("account").as_deref(), &folder)?;
    let said = turn.events.iter().filter(|e| e["type"] == "message.delta" && e["payload"]["final"] == true)
        .filter_map(|e| e["payload"]["text"].as_str().map(str::to_owned)).collect();
    let told = turn.events.iter().any(|e| e["payload"]["code"] == "codex.cloud_line_dropped");
    let asked = text("prompt").unwrap_or_default();
    let owner = crate::people::team(store).ok().and_then(|team| team["missionOwners"][id].as_str().map(str::to_owned));
    let mut teammate = nobody(Some("codex".into()), text("model"));
    if let Some(owner) = owner { teammate.id = owner; }
    let anchor = first_turn_of(id);
    let flag = Arc::new(AtomicBool::new(false));
    let registered = register_turn(id, &anchor, &teammate, &folder, "codex", text("account").as_deref(), None, None, &flag, None, true, None)?;
    let row = CloudTaskService::rows_of(store).row(&thread);
    let earlier = asked_before(turn.metadata["continuesFrom"]["missionId"].as_str(), &asked);
    let runtime = CodexCloud::rejoin(tools.program, tools.env, tools.look, thread, asked, said, told).asked_before(earlier);
    let lease = account_use_lease(store, "codex", text("account").as_deref())?;
    follow(Following { id: id.to_owned(), teammate, row }, store.clone(), runtime, None, writer, flag, registered, lease)?;
    Ok(true)
}

#[cfg(all(test, unix))]
#[path = "codex_cloud_turn_tests.rs"]
mod codex_cloud_turn_tests;
