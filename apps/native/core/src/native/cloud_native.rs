//! Engine-owned cloud admission, after the ordinary start gates. This
//! branch never constructs a local runtime command. The same registered slot,
//! ledger writer, briefing, event batching, normalizer and approval channel
//! remain responsible for the turn. The service owns the remote copy scope.
use super::*;
use crate::{cloud_service::{Dispatch, PreparedNativeCloud, NativeDriver}, cloud_turn_dispatch::CloudDispatchError, cloud_turns::CloudStartPhase};

fn refused(message: impl Into<String>) -> CloudDispatchError {
    CloudDispatchError::RuntimeStartFailed { message: message.into() }
}
// A known raw terminal is durable while its copy is still being counted.
// The next start may join the service's cancellable settling wait; an
// unrelated unknown Working receipt never earns that permission.
static SETTLING: Mutex<Option<HashSet<String>>> = Mutex::new(None);
pub(super) struct Settling(String);
impl Settling {
    pub(super) fn begin(id: &str) -> Self {
        crate::invariants::lock(&SETTLING).get_or_insert_with(HashSet::new).insert(id.into());
        Self(id.into())
    }
    fn contains(id: &str) -> bool { crate::invariants::lock(&SETTLING).as_ref().is_some_and(|ids| ids.contains(id)) }
}
impl Drop for Settling {
    fn drop(&mut self) { if let Some(ids) = crate::invariants::lock(&SETTLING).as_mut() { ids.remove(&self.0); } }
}

fn check_queue_copy(origin: &Origin, native: &Path, electron: &Path, prior_copy: Option<&(String, String)>) -> Result<(), CloudDispatchError> {
    if !origin.cloud_queue && origin.cloud_after.is_none() { return Ok(()); }
    let words = || refused("The queued message's cloud copy is not confirmed. Nothing was started.");
    if !origin.cloud_queue || prior_copy.is_none() { return Err(words()); }
    let Some(after) = origin.cloud_after.as_deref() else { return Err(words()); };
    if !crate::cloud_turns::recorded_admission(native, after).map_err(refused)?
        || crate::cloud_turns::checked_recorded_of(native, electron, after).map_err(refused)?.as_ref() != prior_copy {
        return Err(words());
    }
    Ok(())
}

fn uncertain() -> CloudDispatchError {
    CloudDispatchError::AdmissionUncertain { message: "Locust could not confirm the cloud mission. It was not started again.".into() }
}

// A native test never discovers a real provider, even when an environment
// enables clouds. A witness may explicitly supply the service bridge.
#[cfg(test)]
pub(super) type Begin = Box<dyn Fn(Dispatch, Arc<AtomicBool>, Box<dyn Fn(CloudStartPhase) + std::marker::Send + Sync>) -> Result<PreparedNativeCloud, CloudDispatchError>>;
#[cfg(test)]
pub(super) type BeginDriver = Box<dyn Fn(Dispatch, Arc<AtomicBool>, Box<dyn Fn(CloudStartPhase) + std::marker::Send + Sync>, Mode, Option<String>, Option<String>) -> Result<PreparedNativeCloud, CloudDispatchError>>;
#[cfg(test)]
thread_local! {
    pub(super) static BEGIN: std::cell::RefCell<Option<Begin>> = std::cell::RefCell::new(None);
    pub(super) static BEGIN_DRIVER: std::cell::RefCell<Option<BeginDriver>> = std::cell::RefCell::new(None);
    pub(super) static OPENCODE_VERSION: std::cell::RefCell<Option<String>> = std::cell::RefCell::new(None);
}

fn begin(input: Dispatch, stop: Arc<AtomicBool>, say: impl Fn(CloudStartPhase) + std::marker::Send + Sync + 'static,
    mode: Mode, effort: Option<String>, resume: Option<String>,
) -> Result<PreparedNativeCloud, CloudDispatchError> {
    #[cfg(test)]
    if BEGIN_DRIVER.with(|hook| hook.borrow().is_some()) {
        return BEGIN_DRIVER.with(|hook| hook.borrow().as_ref().unwrap()(input, stop, Box::new(say), mode, effort, resume));
    }
    #[cfg(test)]
    if BEGIN.with(|hook| hook.borrow().is_some()) {
        return BEGIN.with(|hook| hook.borrow().as_ref().unwrap()(input, stop, Box::new(say)));
    }
    #[cfg(feature = "test-hooks")]
    if crate::cloud_service::test_fixture_active() {
        return crate::cloud_service::begin_native(input, stop, say, mode, effort, resume);
    }
    #[cfg(any(test, feature = "test-hooks"))]
    if crate::invariants::lock(&hooks::STATE).0.is_some() {
        return Err(refused("Cloud is not available in this window."));
    }
    crate::cloud_service::begin_native(input, stop, say, mode, effort, resume)
}

fn version(runtime: &str) -> Result<String, CloudDispatchError> {
    #[cfg(test)]
    if BEGIN.with(|hook| hook.borrow().is_some()) || BEGIN_DRIVER.with(|hook| hook.borrow().is_some()) {
        if runtime == "opencode" {
            return Ok(OPENCODE_VERSION.with(|v| v.borrow().clone()).unwrap_or_else(|| "1.18.27".into()));
        }
        return Ok(if runtime == "claude" { "2.1.296" } else { "0.40.0" }.into());
    }
    #[cfg(feature = "test-hooks")]
    if crate::cloud_service::test_fixture_active() { return Ok("0.40.0".into()); }
    #[cfg(any(test, feature = "test-hooks"))]
    if crate::invariants::lock(&hooks::STATE).0.is_some() { return Err(refused("Cloud is not available in this window.")); }
    // Electron index.ts:6230–6231 uses the chosen installed runtime version.
    // Never ask the local account to sign in for a cloud turn: just a held
    // discovery answer or the existing bounded --version probe.
    let name = match runtime { "claude" => "Claude Code", "opencode" => "OpenCode", _ => "Codex" };
    crate::agents::held_answer().and_then(|rows| rows.into_iter().find(|r| r.id == runtime && r.installed).and_then(|r| r.version))
        .or_else(|| crate::runtime::discovery::find_named(runtime).ok().and_then(|path| crate::runtime::version::probe(&path, name).ok().and_then(|raw| crate::runtime::version::parse(&raw).map(|version| version.version))))
        .ok_or_else(|| refused(format!("Locust could not tell which {name} is installed here.")))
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
pub(super) fn send(mut job: Send, origin: Origin, store: Store, mode: Mode, clock: crate::start_timing::Clock,
    effective_account: Option<String>, expected_tip: Option<&str>) -> Result<Started, CloudDispatchError> {
    let runtime = job.teammate.runtime.as_deref().unwrap_or("codex").to_owned();
    // Until the remaining cloud protocol, rewinds and helper turns are
    // wired, refuse them before the service prepares a copy. Never fall back
    // to a local agent or silently drop a requested runtime command.
    if !matches!(runtime.as_str(), "codex" | "claude" | "opencode")
        || origin.slot.is_some() || origin.started_by.is_some() || origin.rewind.is_some()
        || origin.relay.is_some() || origin.room_history.is_some() || effective_account.is_some()
        || origin.reference_ids.as_ref().is_some_and(|ids| !ids.is_empty())
        || (origin.as_runtime_command && crate::runtime_commands::for_store(&store).is_command(Some(&runtime), &job.prompt))
    {
        return Err(refused("Cloud is not available in this window."));
    }
    // A file named by its place on this computer is copied below only when
    // the person picked it in the composer. Never read such a name out of
    // the words themselves, or send it to the remote agent: refuse before
    // prepare; the original packet can be put back and reattached.
    if crate::attachments_for_run::names_an_unpicked_file(&job.prompt, &origin.picked_files) {
        return Err(refused("One of this message's files is still on this computer. Attach it again with Cloud computer chosen. Nothing was started."));
    }
    let id = mission_for(&origin);
    let native_receipts = store.root().join("cloud-turns.json");
    if crate::cloud_turns::recorded_admission(&native_receipts, &id).map_err(|_| uncertain())?
        || store.write_path(&id).map_err(|_| uncertain())?.exists() { return Err(uncertain()); }
    let version = version(&runtime)?;
    if runtime == "opencode" {
        // codex-mission.ts:1914–1917. ACP is a local OpenCode 2 route;
        // never install or launch it through the legacy cloud server.
        match crate::runtime::opencode::version_major(&version) {
            Some(1) => (),
            Some(2) => return Err(refused("OpenCode 2 runs on this computer through ACP. Turn Cloud off for this conversation, or choose an OpenCode 1 installation for the cloud route.")),
            _ => return Err(refused(format!("OpenCode {version} is not supported. Locust runs OpenCode 1 through its local server and OpenCode 2 through ACP."))),
        }
    }
    let previous = job.conversation.as_deref().map(real_tip).transpose().map_err(refused)?;
    if expected_tip.is_some_and(|expected| previous.as_deref() != Some(expected)) {
        return Err(refused("The conversation moved on before this reply could start. Send it again."));
    }
    let electron_receipts = store.electron().join("cloud-turns.json");
    let mut prior_copy = None;
    let mut resume = None;
    let mut cold = None;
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
            let changed_protocol = runtime == "opencode" && opencode_follow_up_needs_fresh_session(
                prior.mode.as_deref(), prior.cli_version.as_deref(), prior.command_args.as_deref(), false);
            if prior.runtime == runtime && !changed_protocol && prior.mode.as_deref().is_none_or(|old| old == mode.as_str()) {
                resume = prior.thread;
            }
        }
        if resume.is_none() {
            // Electron codex-mission.ts:2209–2216: crossing from a local
            // session to its cloud copy cannot resume the local thread id.
            cold = Some(cold_earlier(tip, &job.prompt));
        }
    }
    check_queue_copy(&origin, &native_receipts, &electron_receipts, prior_copy.as_ref())?;
    let recorded = previous.as_deref().and_then(turn_records).and_then(|t| t.metadata["workspaceId"].as_str().map(str::to_owned));
    let source = match run_folder_choice(&store, store.electron(), &job.teammate, origin.folder.clone(), recorded.as_deref()).map_err(refused)? {
        RunFolder::Here(folder) => folder,
        other => return Err(refused(other.refusal().unwrap_or_default())),
    };
    let source = source.canonicalize().map_err(|_| refused("That folder could not be opened."))?;
    let restore_folder_lease = crate::restored_folders::hold_run_folders(&store, &[&source]).map_err(refused)?;
    let model = job.model.clone().or_else(|| job.teammate.model.clone()).filter(|m| !m.is_empty() && m != "account-default");
    let (model, effort) = if job.effort.is_some() {
        crate::run_effort::start_route(&crate::run_effort::catalog_as_read(), &runtime, model.as_deref(), job.effort.as_deref())
    } else { (model, job.effort.clone()) };
    // Validate the ordinary cloud Claude argv before making a copy. In
    // particular Approve each cannot invoke this computer's permission host.
    let args = if runtime == "claude" {
        crate::cloud_turn_dispatch::cloud_claude_print_args(mode, model.as_deref(), effort.as_deref(), resume.as_deref()).map_err(refused)?
    } else if runtime == "opencode" {
        if let Some(effort) = effort.as_deref() {
            crate::runtime::opencode_serve::validate_effort(effort).map_err(|error| refused(error.to_string()))?;
        }
        ["serve","--port","0","--hostname","127.0.0.1"].map(str::to_owned).to_vec()
    } else { crate::runtime::codex::app_server_args(Some(&version)) };
    // The same native anchor/slot and pool guard precede prepare. The
    // anchor is visible as starting; no mission ledger has been created.
    let anchor = job.conversation.clone().unwrap_or_else(|| id.clone());
    let flag = Arc::new(AtomicBool::new(false));
    let registered = register_turn(&id, &anchor, &job.teammate, &source, &runtime, None, None, None, &flag, None, true, None).map_err(refused)?;
    // Re-read the tip after acquiring the shared anchor: another completed
    // turn between the first read and registration is not ours to resume.
    if let Some(conversation) = &job.conversation {
        if real_tip(conversation).map_err(refused)? != previous.as_deref().unwrap_or_default() {
            return Err(refused("The conversation moved on before this reply could start. Send it again."));
        }
    }
    // The person's picks from outside the project are its own from here, as
    // Electron makes them at the pick. The record names the project's files;
    // only what is SENT names where this run reads them (codex-mission.ts:2866-2874).
    let project = workspace_folder(store.electron()).and_then(|open| open.canonicalize().ok()).unwrap_or_else(|| source.clone());
    let copies = crate::attachments_for_run::PickedCopies::place(&job.prompt, &origin.picked_files, &project)
        .map_err(|why| refused(format!("{why} Nothing was started.")))?;
    job.prompt.clone_from(&copies.prompt);
    let placed = crate::attachments_for_run::attachments_placed_for_cloud(&job.prompt, &project, &source);
    let sent = match &cold {
        Some(earlier) => crate::carry_on::compose_cold_follow_up(earlier, &placed.prompt, false),
        None => placed.prompt,
    };
    clock.track(origin.window_send_id.as_deref(), &runtime);
    let progress = clock.clone();
    let began = begin(Dispatch { mission_id: id.clone(), folder: source.clone(), runtime: runtime.clone(),
        version: Some(version.clone()), model: model.clone(), prompt: job.prompt.clone(), files: placed.files, follows: previous.clone(), side: false }, flag.clone(), move |phase| progress.show_cloud(phase), mode, effort.clone(), resume.clone());
    // A start that may have happened keeps the copies its message names.
    if matches!(&began, Ok(_) | Err(CloudDispatchError::AdmissionUncertain { .. })) { copies.keep(); }
    let mut prepared = began?;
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
        &source, &sent, None, group.as_ref().map(|g| (g.group_name.as_str(), g.instructions.as_str())), Some(&runtime),
        &waiting, remaining, None, Some(&remote), None, Some(mode), &asked, recalled.as_ref()).map_err(|_| uncertain())?;
    if let Some(plan) = crate::briefing::plan_section_for(&runtime, mode) { prompt = format!("{prompt}\n\n{plan}"); }
    let continuation = previous.as_ref().map(|tip| Continuation { mission_id: tip.clone(), thread: resume.clone() });
    let mut extra = json!({"cwd":source,"workspaceId": crate::workspace_settings::workspace_id_for(&source),
        "mode": mode.as_str(), "sandbox":mode.sandbox(), "resolvedRouteId":route_id_at_start(&runtime, model.as_deref(), None),
        "cloudComputer":true, "cliVersion":version});
    if let Some(effort) = &effort { extra["effort"] = json!(effort); }
    if let Some(marker) = origin.window_send_id.as_deref().filter(|id| crate::ledger::safe_id(id)) {
        extra["windowSendId"] = json!(marker);
    }
    // The ledger has the source workspace, not an absolute local path
    // borrowed from the remote child. It never records gh's argv/environment.
    let mut writer = LedgerWriter::create_runtime_with(&store, &id, &job.prompt, model.as_deref().unwrap_or("account-default"),
        &runtime, &runtime, &args, continuation.as_ref(), &extra).map_err(|_| uncertain())?;
    // The warning is appended to this exact ledger before acknowledging admission.
    if let Some(warning) = &prepared.carry_warning {
        writer.append("adapter.diagnostic", json!({"level":"warning","code":"cloud.attachment_carry.notification","message":warning,"terminal":false,"evidence":{"redacted":true}}), None)
            .map_err(|_| uncertain())?;
    }
    for message in &delivered {
        writer.write_peer_link("received", &message.message_id, &message.from.teammate_id, &message.posted_at).map_err(|_| uncertain())?;
    }
    let channel = approvals_channel();
    if !is_nobody(&job.teammate) {
        crate::people::record_owner(&store, &id, &job.teammate.id).map_err(|_| uncertain())?;
        channel.register_teammate(&id, &job.teammate.id);
        let route = json!({"runtime":runtime, "model": model.as_deref().unwrap_or("account-default"), "mode": mode.as_str(), "effort":effort});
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
    let (who, asked) = (job.teammate.id.clone(), job.prompt.clone());
    let sharing = (runtime.clone(), mode.sandbox().to_owned(), turn.model.clone(), origin.started_by.clone());
    #[cfg(any(test, feature = "test-hooks"))]
    let counted = TurnThread::begin();
    std::thread::Builder::new().name("native-cloud-turn".into()).spawn(move || {
        let _restore_folder_lease = restore_folder_lease;
        #[cfg(any(test, feature = "test-hooks"))]
        let _counted = counted;
        let _clock = clock;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let driver = match prepared.take_driver() {
                Ok(driver) => driver,
                Err(error) => {
                    if !CLOSING.load(Ordering::Acquire) { record_failure(&mut writer, flag.load(Ordering::Acquire), &io::Error::other(error)); }
                    return false;
                }
            };
            match driver {
                NativeDriver::Codex(runtime) => {
                    let mut runtime = runtime.with_cancel(flag.clone()).with_cloud_closing(&CLOSING).with_plan_fallback(plan_fallback);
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
                }
                NativeDriver::OpenCode(runtime) => {
                    let mut runtime = runtime.with_cancel(flag.clone()).with_cloud_closing(&CLOSING);
                    if CLOSING.load(Ordering::Acquire) { runtime.close_cloud_connection(); return false; }
                    if runtime.start(&turn).is_err() {
                        if !CLOSING.load(Ordering::Acquire) {
                            record_failure(&mut writer, false, &io::Error::other("The connection to your cloud computer could not start the turn."));
                        }
                        runtime.close_cloud_connection();
                        return false;
                    }
                    let pipe = Pipe { max_waiting: MAX_WAITING_EVENTS, before_append: &|_| {} };
                    let ended = drive_runtime_controlled(&mut runtime, &mut writer, &flag, &mut None, &channel, &mission, &store, pipe, Some(&CLOSING));
                    let confirmed = runtime.close_cloud_connection();
                    ended == DriveEnd::DurableTerminal && confirmed == crate::runtime::codex::CloudEnd::Confirmed
                }
                NativeDriver::Claude(runtime) => {
                    let mut runtime = runtime.with_cancel(flag.clone());
                    if CLOSING.load(Ordering::Acquire) { runtime.close_cloud_connection(); return false; }
                    if runtime.start(&turn).is_err() {
                        if !CLOSING.load(Ordering::Acquire) {
                            record_failure(&mut writer, false, &io::Error::other("The connection to your cloud computer could not start the turn."));
                        }
                        runtime.close_cloud_connection();
                        return false;
                    }
                    let pipe = Pipe { max_waiting: MAX_WAITING_EVENTS, before_append: &|_| {} };
                    let ended = drive_runtime_controlled(&mut runtime, &mut writer, &flag, &mut None, &channel, &mission, &store, pipe, Some(&CLOSING));
                    let confirmed = runtime.close_cloud_connection();
                    ended == DriveEnd::DurableTerminal && confirmed
                }
            }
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
        // Read before the slot is released, as a local turn's is, so a follow-up already knows what was kept.
        let shared = if ended {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pass_on_what_it_said(&store, &who, &source, &mission, &asked, sharing))).ok().flatten()
        } else { None };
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
            if let Some((sharing, relayed)) = shared {
                #[cfg(test)]
                if let Some(hook) = crate::invariants::lock(&hooks::ON_SHARED).take() && let Ok(ledger) = store.write_path(&mission) {
                    hook(&sharing, &relayed, &ledger);
                }
                relay().on_shared(&sharing, &relayed);
            }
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

type Shared = (crate::relay::SharingMission, Vec<crate::relay::RelayedMessage>);

/// What a cloud turn's answer asked Locust to keep or to tell a teammate, done as a local turn's is: its brief says it
/// can. The folder it worked in is a copy, so what it shares names no changed files.
fn pass_on_what_it_said(store: &Store, who: &str, folder: &Path, mission: &str, asked: &str,
    (runtime, sandbox, model, started_by): (String, String, Option<String>, Option<Value>)) -> Option<Shared> {
    let path = store.write_path(mission).ok()?;
    let transcript = ledger::read_transcript(&path);
    let stopped = |item: &ledger::Item| matches!(item, ledger::Item::Note { text, .. } if text == "Stopped");
    if transcript.failed || transcript.running || transcript.items.iter().any(stopped) {
        return None;
    }
    let reply = transcript.items.iter().rev().find_map(|item| match item {
        ledger::Item::Assistant { text, .. } => Some(text.clone()),
        _ => None,
    })?;
    match crate::people::record_reply_changes(store, who, folder, &reply, Some(mission), Some(asked)) {
        Ok((said, changed)) => {
            for (line, level) in said {
                push_relay_notice(mission, &line, level);
            }
            push_memory_changed(changed);
        }
        Err(why) => push_relay_notice(mission, &why, "warning"),
    }
    let (posted, relayed, notices) = crate::people::share_reply_for_relay(store, who, mission, &reply, None);
    if !posted.is_empty() {
        let links: Vec<(&str, &str, &str, &str)> = posted.iter()
            .map(|m| ("posted", m.message_id.as_str(), m.to.teammate_id.as_str(), m.posted_at.as_str())).collect();
        if let Err(error) = crate::ledger_write::append_peer_links(&path, &links) {
            eprintln!("Teammate share links were not recorded: {error}");
        }
    }
    for said in notices {
        push_relay_notice(mission, &said, "warning");
    }
    let peer = crate::people::peer_roster_entry(store, who)?;
    (!relayed.is_empty()).then(|| (crate::relay::SharingMission {
        run_id: format!("run_{mission}"), mission_id: mission.to_owned(), runtime, sandbox, model, peer, relay: None,
        started_by: started_by.as_ref().and_then(crate::relay::MissionStarter::from_json),
    }, relayed))
}

#[cfg(test)]
#[test]
fn what_a_cloud_turn_shares_and_remembers_is_handled_as_a_local_turns_is() {
    let root = std::env::temp_dir().join(format!("cloud-shares-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let mate = |id: &str, name: &str| json!({"teammateId": id, "name": name, "role": "Builds", "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}});
    store.save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [mate("tm_wren", "Wren"), mate("tm_atlas", "Atlas")],
        "missionOwners": {}, "settings": {"relay": true, "memoryMode": "auto"}})).unwrap();
    let turn = |id: &str, end: &str| {
        let mut w = LedgerWriter::create_runtime(&store, id, "Look at the build.", "synthetic-model", "codex", "codex", &[], None).unwrap();
        w.append("run.started", json!({}), None).unwrap();
        w.append("message.delta", json!({"itemId": "a", "operation": "append", "final": true,
            "text": "Done.\n<locust-share to=\"Atlas\">The build runs with pnpm check.</locust-share>\n\n<locust-memory>\nremember :: The build uses pnpm.\n</locust-memory>"}), None).unwrap();
        w.append(end, json!({}), None).unwrap();
        drop(w);
        pass_on_what_it_said(&store, "tm_wren", &root, id, "Look at the build.", ("codex".into(), "read-only".into(), None, None))
    };
    assert!(turn("mission_failed", "run.failed").is_none(), "a turn that failed hands on nothing");
    let (sharing, relayed) = turn("mission_cloud", "run.completed").expect("the relay is handed what it shared");
    assert_eq!((sharing.mission_id.as_str(), sharing.peer.teammate_id.as_str()), ("mission_cloud", "tm_wren"));
    assert_eq!(relayed.iter().map(|m| (m.to_name.as_str(), m.text.as_str())).collect::<Vec<_>>(), [("Atlas", "The build runs with pnpm check.")]);
    let kept = crate::people::memories(&store).unwrap();
    assert!(kept.to_string().contains("The build uses pnpm."), "{kept}");
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(test)]
#[test]
fn job214_d4_only_the_native_receipt_for_the_same_copy_can_send_queued_words() {
    let root = std::env::temp_dir().join(format!("cloud-queue-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir(&root).unwrap();
    let native = root.join("native.json");
    let electron = root.join("electron.json");
    let receipt = |task: &str, computer: &str, mission: &str| serde_json::json!({
        "tasks": {(task): {"taskId":task,"codespace":computer}},
        "turns": {(mission): {"missionId":mission,"taskId":task,"state":"none","at":"2026-01-01T00:00:00Z"}}
    });
    std::fs::write(&native, receipt("t_abcdef","owned-space","mission_a").to_string()).unwrap();
    std::fs::write(&electron, receipt("t_abcdef","owned-space","mission_b").to_string()).unwrap();
    let copy = ("t_abcdef".to_owned(), "owned-space".to_owned());
    let other = ("t_abcdef".to_owned(), "other-space".to_owned());
    let mut origin = Origin { cloud_queue:true, cloud_after:Some("mission_a".into()), ..Origin::default() };
    assert!(check_queue_copy(&origin,&native,&electron,Some(&copy)).is_ok());
    assert!(check_queue_copy(&origin,&native,&electron,Some(&other)).is_err());
    assert!(check_queue_copy(&origin,&native,&electron,None).is_err());
    origin.cloud_after = Some("mission_b".into());
    assert!(check_queue_copy(&origin,&native,&electron,Some(&copy)).is_err());
    origin.cloud_after = None;
    assert!(check_queue_copy(&origin,&native,&electron,Some(&copy)).is_err());
    std::fs::remove_dir_all(root).unwrap();
}
