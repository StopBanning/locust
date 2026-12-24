//! Engine-owned cloud Codex admission, after the ordinary start gates. This
//! branch never constructs a local runtime command. The same registered slot,
//! ledger writer, briefing, event batching, normalizer and approval channel
//! remain responsible for the turn. The service owns the remote copy scope.
use super::*;
use crate::{cloud_service::{Dispatch, PreparedNativeCloud}, cloud_turn_dispatch::CloudDispatchError, cloud_turns::CloudStartPhase};

fn refused(message: impl Into<String>) -> CloudDispatchError {
    CloudDispatchError::RuntimeStartFailed { message: message.into() }
}
// A known raw terminal is durable while its copy is still being counted.
// The next start may join the service's cancellable settling wait; an
// unrelated unknown Working receipt never earns that permission.
static SETTLING: Mutex<Option<HashSet<String>>> = Mutex::new(None);
struct Settling(String);
impl Settling {
    fn begin(id: &str) -> Self {
        crate::invariants::lock(&SETTLING).get_or_insert_with(HashSet::new).insert(id.into());
        Self(id.into())
    }
    fn contains(id: &str) -> bool { crate::invariants::lock(&SETTLING).as_ref().is_some_and(|ids| ids.contains(id)) }
}
impl Drop for Settling {
    fn drop(&mut self) { if let Some(ids) = crate::invariants::lock(&SETTLING).as_mut() { ids.remove(&self.0); } }
}

fn uncertain() -> CloudDispatchError {
    CloudDispatchError::AdmissionUncertain { message: "Locust could not confirm the cloud mission. It was not started again.".into() }
}

// A native test never discovers a real provider, even when an environment
// enables clouds. A witness may explicitly supply the service bridge.
#[cfg(test)]
pub(super) type Begin = Box<dyn Fn(Dispatch, Arc<AtomicBool>, Box<dyn Fn(CloudStartPhase) + std::marker::Send + Sync>) -> Result<PreparedNativeCloud, CloudDispatchError>>;
#[cfg(test)]
thread_local! {
    pub(super) static BEGIN: std::cell::RefCell<Option<Begin>> = std::cell::RefCell::new(None);
}

fn begin(input: Dispatch, stop: Arc<AtomicBool>, say: impl Fn(CloudStartPhase) + std::marker::Send + Sync + 'static) -> Result<PreparedNativeCloud, CloudDispatchError> {
    #[cfg(test)]
    if BEGIN.with(|hook| hook.borrow().is_some()) {
        return BEGIN.with(|hook| hook.borrow().as_ref().unwrap()(input, stop, Box::new(say)));
    }
    #[cfg(any(test, feature = "test-hooks"))]
    if crate::invariants::lock(&hooks::STATE).0.is_some() {
        return Err(refused("Cloud is not available in this window."));
    }
    crate::cloud_service::begin_native_codex(input, stop, say)
}

fn version() -> Result<String, CloudDispatchError> {
    #[cfg(test)]
    if BEGIN.with(|hook| hook.borrow().is_some()) { return Ok("0.40.0".into()); }
    #[cfg(any(test, feature = "test-hooks"))]
    if crate::invariants::lock(&hooks::STATE).0.is_some() { return Err(refused("Cloud is not available in this window.")); }
    // Electron index.ts:6230–6231 uses chosen installed runtime version.
    // Never ask the local account to sign in for a cloud turn: just a held
    // discovery answer or the existing bounded --version probe.
    crate::agents::held_answer().and_then(|rows| rows.into_iter().find(|r| r.id == "codex" && r.installed).and_then(|r| r.version))
        .or_else(|| crate::runtime::discovery::find().ok().and_then(|path| crate::runtime::codex::installed_version(&path)))
        .ok_or_else(|| refused("Locust could not tell which Codex is installed here."))
}

/// The window's exact send marker is not a second mission id. Derive one
/// stable native id from it so a repeated or disconnected request cannot
/// mint a new mission after the first receipt has already been published.
fn mission_for(origin: &Origin) -> String {
    use sha2::{Digest, Sha256};
    match origin.window_send_id.as_deref().filter(|id| crate::ledger::safe_id(id)) {
        Some(marker) => format!("mission_native_cloud_{:x}", Sha256::digest(marker.as_bytes())),
        None => new_id(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn send(job: Send, origin: Origin, store: Store, mode: Mode, clock: crate::start_timing::Clock,
    effective_account: Option<String>, expected_tip: Option<&str>) -> Result<Started, CloudDispatchError> {
    // Until other cloud runtime protocols, rewinds and helper turns are
    // wired, refuse them before the service prepares a copy. Never fall back
    // to a local agent or silently drop a requested runtime command.
    if job.teammate.runtime.as_deref().unwrap_or("codex") != "codex"
        || origin.slot.is_some() || origin.started_by.is_some() || origin.rewind.is_some()
        || origin.relay.is_some() || origin.room_history.is_some() || effective_account.is_some()
        || origin.reference_ids.as_ref().is_some_and(|ids| !ids.is_empty())
        || (origin.as_runtime_command && crate::runtime_commands::for_store(&store).is_command(Some("codex"), &job.prompt))
    {
        return Err(refused("Cloud is not available in this window."));
    }
    let id = mission_for(&origin);
    let native_receipts = store.root().join("cloud-turns.json");
    if crate::cloud_turns::recorded_admission(&native_receipts, &id).map_err(|_| uncertain())?
        || store.write_path(&id).map_err(|_| uncertain())?.exists() { return Err(uncertain()); }
    let version = version()?;
    let previous = job.conversation.as_deref().map(real_tip).transpose().map_err(refused)?;
    if expected_tip.is_some_and(|expected| previous.as_deref() != Some(expected)) {
        return Err(refused("The conversation moved on before this reply could start. Send it again."));
    }
    let electron_receipts = store.electron().join("cloud-turns.json");
    let mut prior_copy = None;
    let mut resume = None;
    let mut sent = job.prompt.clone();
    if let Some(tip) = &previous {
        let prior = prior_of(tip).map_err(refused)?;
        if prior.running || owns(tip) { return Err(refused("A turn is still running in that conversation. Wait for it or stop it first.")); }
        let copy = crate::cloud_turns::checked_recorded_of(&native_receipts, &electron_receipts, tip).map_err(refused)?;
        if copy.is_some() {
            // An Electron attribution is not a native task receipt. Never
            // attempt to resume an unowned session or silently buy a copy.
            if !crate::cloud_turns::recorded_admission(&native_receipts, tip).map_err(refused)? {
                return Err(refused("Cloud is not available in this window."));
            }
            if crate::cloud_turns::recorded_state(&native_receipts, tip) == Some(crate::cloud_turns::CloudTurnState::Working) && !Settling::contains(tip) {
                return Err(refused("The preceding cloud turn's ending has not been confirmed."));
            }
            prior_copy = copy;
            if prior.runtime == "codex" && prior.mode.as_deref().is_none_or(|old| old == mode.as_str()) {
                resume = prior.thread;
            }
        }
        if resume.is_none() {
            // Electron codex-mission.ts:2209–2216: crossing from a local
            // session to its cloud copy cannot resume the local thread id.
            sent = crate::carry_on::compose_cold_follow_up(&cold_earlier(tip, &job.prompt), &job.prompt, false);
        }
    }
    if origin.cloud_queue || origin.cloud_after.is_some() {
        let words = || refused("The queued message's cloud copy is not confirmed. Nothing was started.");
        if !origin.cloud_queue || prior_copy.is_none() { return Err(words()); }
        if let Some(after) = origin.cloud_after.as_deref() {
            if !crate::cloud_turns::recorded_admission(&native_receipts, after).map_err(refused)?
                || crate::cloud_turns::checked_recorded_of(&native_receipts, &electron_receipts, after).map_err(refused)? != prior_copy { return Err(words()); }
        }
    }
    let recorded = previous.as_deref().and_then(turn_records).and_then(|t| t.metadata["workspaceId"].as_str().map(str::to_owned));
    let source = match run_folder_choice(&store, store.electron(), &job.teammate, origin.folder.clone(), recorded.as_deref()).map_err(refused)? {
        RunFolder::Here(folder) => folder,
        other => return Err(refused(other.refusal().unwrap_or_default())),
    };
    let source = source.canonicalize().map_err(|_| refused("That folder could not be opened."))?;
    let model = job.model.clone().or_else(|| job.teammate.model.clone()).filter(|m| !m.is_empty() && m != "account-default");
    let (model, effort) = if job.effort.is_some() {
        crate::run_effort::start_route(&crate::run_effort::catalog_as_read(), "codex", model.as_deref(), job.effort.as_deref())
    } else { (model, job.effort.clone()) };
    // The same native anchor/slot and pool guard precede prepare. The
    // anchor is visible as starting; no mission ledger has been created.
    let anchor = job.conversation.clone().unwrap_or_else(|| id.clone());
    let flag = Arc::new(AtomicBool::new(false));
    let registered = register_turn(&id, &anchor, &job.teammate, &source, "codex", None, None, None, &flag, None, true).map_err(refused)?;
    // Re-read the tip after acquiring the shared anchor: another completed
    // turn between the first read and registration is not ours to resume.
    if let Some(conversation) = &job.conversation {
        if real_tip(conversation).map_err(refused)? != previous.as_deref().unwrap_or_default() {
            return Err(refused("The conversation moved on before this reply could start. Send it again."));
        }
    }
    clock.track(origin.window_send_id.as_deref(), "codex");
    let progress = clock.clone();
    let mut prepared = begin(Dispatch { mission_id: id.clone(), folder: source.clone(), runtime: "codex".into(),
        version: Some(version.clone()), model: model.clone(), prompt: job.prompt.clone(), follows: previous.clone(), side: false }, flag.clone(), move |phase| progress.show_cloud(phase))?;
    // Preparation has a durable Working receipt now. Every refusal from
    // here is uncertain to the caller, never a request to send it again.
    if let Some((task, computer)) = prior_copy {
        if prepared.target.codespace != computer || crate::cloud_turns::cloud_task_dir(&task).ok().as_deref() != Some(prepared.target.dir.as_str()) {
            return Err(uncertain());
        }
    }
    if flag.load(Ordering::Acquire) || CLOSING.load(Ordering::Acquire) { return Err(uncertain()); }
    let remote = PathBuf::from(&prepared.target.dir);
    clock.mark(crate::start_timing::Phase::Briefing);
    let unread = crate::workroom::Workroom::for_store(&store).unread(&job.teammate.id, crate::briefing::MAX_INBOUND_MESSAGES, &origin.include_messages);
    let (waiting, remaining) = unread.map(|u| (u.messages, u.remaining)).unwrap_or_default();
    let group = crate::groups::group_brief_for_tip(&store, previous.as_deref());
    let asked = crate::peer_exchange::asked_in(&sent, None);
    let recalled = crate::people::recall_for_brief(&store, &source, &asked);
    let (mut prompt, delivered, _) = crate::people::cloud_turn_brief_held_in(&store, &job.teammate.id,
        &source, &sent, None, group.as_ref().map(|g| (g.group_name.as_str(), g.instructions.as_str())), Some("codex"),
        &waiting, remaining, None, Some(&remote), None, Some(mode), &asked, recalled.as_ref()).map_err(|_| uncertain())?;
    if let Some(plan) = crate::briefing::plan_section_for("codex", mode) { prompt = format!("{prompt}\n\n{plan}"); }
    let continuation = previous.as_ref().map(|tip| Continuation { mission_id: tip.clone(), thread: resume.clone() });
    let mut extra = json!({"cwd":source,"workspaceId": crate::workspace_settings::workspace_id_for(&source),
        "mode": mode.as_str(), "sandbox":mode.sandbox(), "resolvedRouteId":route_id_at_start("codex", model.as_deref(), None),
        "cloudComputer":true, "cliVersion":version});
    if let Some(effort) = &effort { extra["effort"] = json!(effort); }
    if let Some(marker) = origin.window_send_id.as_deref().filter(|id| crate::ledger::safe_id(id)) {
        extra["windowSendId"] = json!(marker);
    }
    // The ledger has the source workspace, not an absolute local path
    // borrowed from the remote child. It never records gh's argv/environment.
    let mut writer = LedgerWriter::create_runtime_with(&store, &id, &job.prompt, model.as_deref().unwrap_or("account-default"),
        "codex", "codex", &crate::runtime::codex::app_server_args(Some(&version)), continuation.as_ref(), &extra).map_err(|_| uncertain())?;
    for message in &delivered {
        writer.write_peer_link("received", &message.message_id, &message.from.teammate_id, &message.posted_at).map_err(|_| uncertain())?;
    }
    let channel = approvals_channel();
    if !is_nobody(&job.teammate) {
        crate::people::record_owner(&store, &id, &job.teammate.id).map_err(|_| uncertain())?;
        channel.register_teammate(&id, &job.teammate.id);
        let route = json!({"runtime":"codex", "model": model.as_deref().unwrap_or("account-default"), "mode": mode.as_str(), "effort":effort});
        let _ = crate::people::remember_route_of_start(&store, &job.teammate.id, &route);
    }
    if !delivered.is_empty() {
        let ids: Vec<String> = delivered.iter().map(|m| m.message_id.clone()).collect();
        let (delivery_store, delivery_mission) = (store.clone(), id.clone());
        writer.when_began(Box::new(move || {
            if let Err(error) = crate::workroom::Workroom::for_store(&delivery_store).mark_delivered(&ids, &delivery_mission) {
                eprintln!("The teammate messages were not marked delivered, so they will be shown again: {error}");
            }
        }));
    }
    let began = clock.clone();
    writer.when_began(Box::new(move || began.began()));
    clock.admitted(&id);
    clock.show(crate::start_timing::Phase::StartingRuntime);
    // No agent process may launch until the native mission and its peer
    // receipt are durable. The bridge's one-shot ack gates the real driver.
    prepared.recorded()?;
    let plan_fallback = (mode == Mode::Plan).then(|| crate::briefing::told_to_plan(&prompt));
    let turn = Turn { prompt, folder: remote, model, effort, resume, mode, approvals: Some(channel.clone()), mission_id: id.clone(), run_id: format!("run_{id}") };
    let mission = id.clone();
    let receipt_store = store.clone();
    #[cfg(any(test, feature = "test-hooks"))]
    let counted = TurnThread::begin();
    std::thread::Builder::new().name("native-cloud-turn".into()).spawn(move || {
        #[cfg(any(test, feature = "test-hooks"))]
        let _counted = counted;
        let _clock = clock;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut runtime = match prepared.take_codex() {
                Ok(runtime) => runtime.with_cancel(flag.clone()).with_cloud_closing(&CLOSING).with_plan_fallback(plan_fallback),
                Err(error) => {
                    if !CLOSING.load(Ordering::Acquire) { record_failure(&mut writer, flag.load(Ordering::Acquire), &io::Error::other(error)); }
                    return false;
                }
            };
            if CLOSING.load(Ordering::Acquire) { runtime.close_cloud_connection(); return false; }
            if let Err(error) = runtime.start(&turn) {
                if !CLOSING.load(Ordering::Acquire) {
                    if flag.load(Ordering::Acquire) { let _ = runtime.stop(); }
                    let failure = runtime.start_failure(flag.load(Ordering::Acquire), &error);
                    let _ = writer.append(&failure.kind, failure.payload, failure.thread.as_deref());
                }
                runtime.close_cloud_connection();
                return false;
            }
            let pipe = Pipe { max_waiting: MAX_WAITING_EVENTS, before_append: &|_| {} };
            let ended = drive_runtime_controlled(&mut runtime, &mut writer, &flag, &mut None, &channel, &mission, &store, pipe, Some(&CLOSING));
            ended == DriveEnd::DurableTerminal && runtime.close_cloud_connection() == crate::runtime::codex::CloudEnd::Confirmed
        }));
        release_and_flush_approvals(&mut writer, &channel, &mission);
        if result.is_err() && !CLOSING.load(Ordering::Acquire) {
            // Unlike a confirmed remote end, a host panic cannot certify
            // whether the child kept going. Keep the cloud Working receipt.
            record_failure(&mut writer, false, &io::Error::other(
                "This turn stopped unexpectedly before it finished; its outcome is unknown."));
        }
        let ended = result.unwrap_or(false);
        // The service must mark the task scope Settling before the native
        // slot can accept a follow-up, so a slow count cannot be mistaken
        // for another live agent and refused on the interactive clock.
        let reported = prepared.report_end(ended).is_ok();
        let settling = (ended && reported).then(|| Settling::begin(&mission));
        drop(writer);
        drop(registered);
        // Release the native run slot at the real terminal. The service
        // retains its task scope while the changes are read, so a follow-up
        // may wait for the copy instead of refusing on a clock.
        if !reported || prepared.finish(ended && reported).is_err() {
            push_relay_notice(&mission, "Locust could not confirm the cloud change.", "warning");
        }
        drop(settling);
        if ended {
            // Every local consumer hears a real end just once. Never feed
            // remote paths to local edit checks, checkpointing or git.
            live_handoff::writer_finished(&mission);
            crate::approval_record_note::on_run_ended(&store, &mission);
            crate::scout::host::on_run_ended(&store, &mission);
            crate::chat_host::on_run_ended(&mission);
            // The outside app queue has no cloud route in its request yet;
            // do not start its follow-up on the local computer silently.
            let peer = crate::people::peer_roster_entry(&store, &job.teammate.id);
            relay().on_run_ended(&crate::relay::EndedMission { mission_id: mission.clone(), peer, relay: None });
            crate::rooms::on_run_ended(&store, &mission);
        } else {
            relay().on_slot_released();
            crate::rooms::on_slot_released(&store);
        }
        crate::engine_api::changed();
    }).map_err(|_| uncertain())?;
    if origin.as_runtime_command { let _ = crate::github_issues::remember_admitted(&receipt_store, &id, origin.issue.as_ref(), previous.as_deref()); }
    Ok(Started { conversation_id: anchor, mode: mode.as_str().into(), turn: Some(id) })
}
