//! A composer press addressed to the person's cloud computer. Electron App.tsx:5715–5735,
//! 5969–5995 and codex-mission.ts:1686–1752,1950–1962. Keep the original box packet,
//! never pass the request on to a local engine that cannot admit a cloud turn.
use super::*;
use crate::composer;
use locust_core::cloud_service::Dispatch;
use locust_core::cloud_turn_dispatch::CloudDispatchError;

const UNAVAILABLE: &str = "Cloud is not available in this window.";
const SETUP_NEEDED: &str = "Not sent: your cloud computer is not set up for this repository yet. Your message is back in the box.";
const ADDED_ACCOUNT: &str = "Added accounts run on this computer. Choose This PC's sign-in for a cloud turn.";
// This port doesn't yet have an engine admission receipt; a missing/unknown result
// is not permission to replay. The existing queue uses the same caution.
const UNCERTAIN: &str = "Your cloud computer did not answer. Your message may already have been sent. Check the conversation before pressing Send again.";


// The normal engine Send transaction, with only this extra receipt kept
// beside its ordinary Start. This value follows the same detached row.
#[derive(Clone)]
pub(crate) struct Admission {
    folder: PathBuf,
    agent: Option<CloudAgent>,
    teammate: String,
    queued: bool,
    marker: Option<String>,
    receipt_seen: bool,
    answer: Arc<std::sync::Mutex<Option<CloudDispatchError>>>,
}

impl Admission {
    pub(crate) fn folder(&self) -> PathBuf { self.folder.clone() }
    pub(crate) fn agent(&self) -> Option<CloudAgent> { self.agent }
    pub(crate) fn set_marker(&mut self, marker: Option<String>) { self.marker = marker; }
    pub(crate) fn observe_markers(&mut self, markers: &[String]) {
        self.receipt_seen |= self.marker.as_ref().is_some_and(|id| markers.contains(id));
    }

    pub(crate) fn report(&self, error: CloudDispatchError) -> String {
        let message = match &error {
            CloudDispatchError::RuntimeStartFailed { message }
            | CloudDispatchError::CloudSignInNeeded { message, .. } => format!("Not sent: {message} Your message is back in the box."),
            CloudDispatchError::CloudSetupNeeded { .. } => SETUP_NEEDED.into(),
            CloudDispatchError::AdmissionUncertain { message } =>
                format!("Locust's engine did not answer: {message}"),
        };
        *locust_core::invariants::lock(&self.answer) = Some(error);
        message
    }
}

pub(crate) fn use_old_stand_in(s: &State) -> bool {
    #[cfg(test)]
    { s.cloud_computer.make.is_some() && s.cloud_computer.test_admission.is_none() }
    #[cfg(not(test))]
    { let _ = s; false }
}

/// Preflight is only a local refusal; the engine still checks all authority
/// and spending on its own worker. In particular, named accounts never go.
fn shown_cloud_mission(s: &State) -> Option<String> {
    if !s.cloud_computer.switch { return None; }
    let conversation = crate::composer_target(s)?.conversation_id()?;
    crate::send_away::turn_on_screen(s, conversation)
        .filter(|id| s.cloud_computer.cloud_missions.contains(id))
        .or_else(|| s.ledger.as_ref().filter(|p| p.conversation.conversation_id.as_deref() == Some(conversation))
            .map(|p| p.snapshot.tip.clone()).filter(|id| s.cloud_computer.cloud_missions.contains(id)))
}
fn queued_runtime(s: &State) -> Option<String> {
    if let Some(mission) = shown_cloud_mission(s) {
        if let Some(runtime) = s.ledger.as_ref().and_then(|pane| pane.snapshot.turn_metas.iter()
            .find(|m| m.mission_id == mission)).map(|m| m.runtime.as_str())
            .or_else(|| s.flight.as_ref().and_then(|f| f.header.as_ref()).and_then(|h| h.runtime.as_deref()))
            .filter(|r| matches!(*r, "codex" | "claude" | "opencode")) { return Some(runtime.to_owned()); }
    }
    selected_agent(s).map(|agent| agent.map_or("opencode", CloudAgent::as_str).to_owned())
}
pub(crate) fn queue_route_for_cloud(s: &State) -> (Option<String>, Option<String>) {
    if let Some((_, agent)) = crate::send_away::cloud_queue_waiting(s) {
        return (Some(agent.map_or("opencode", CloudAgent::as_str).to_owned()), None);
    }
    let runtime = queued_runtime(s);
    let tip = shown_cloud_mission(s);
    (runtime, tip)
}
/// Paint-only explanation for an addressed row that cannot go. Do not read
/// the store, ask the owner or start a provider just to draw the queue.
pub(crate) fn queue_hold_reason(s: &State, row: &composer::QueuedRow, running: bool) -> Option<&'static str> {
    if let Some(runtime) = &row.cloud_runtime {
        if !s.cloud_computer.switch || s.engine != Some(crate::Kind::Native) {
            return Some("held — Cloud computer is not available in this window");
        }
        if !offered_agent(s).is_some_and(|agent| agent.map_or("opencode", CloudAgent::as_str) == runtime) {
            return Some("held — choose the agent that was picked for this cloud message");
        }
        if !running && row.cloud_after.is_none() {
            return Some("held — the cloud turn before this message was not confirmed");
        }
    } else if selected_agent(s).is_some() || shown_cloud_mission(s).is_some() || choice_unknown(s) {
        return Some("held — the place for this queued message is not confirmed");
    }
    None
}

pub(crate) fn queue_admission(s: &State, row: &composer::QueuedRow) -> Result<Option<Admission>, String> {
    let Some(runtime) = &row.cloud_runtime else {
        if selected_agent(s).is_some() || shown_cloud_mission(s).is_some() || choice_unknown(s) || pending_here(s) { return Err(CHOICE_UNKNOWN.into()); }
        return Ok(None);
    };
    if !s.cloud_computer.switch { return Err(UNAVAILABLE.into()); }
    if row.cloud_after.is_none() { return Err(CHOICE_UNKNOWN.into()); }
    // A send of its own that nobody can vouch for may be running on this same copy.
    if pending_here(s) || uncertain_here(s).is_some() { return Err(UNCERTAIN.into()); }
    let agent = offered_agent(s).filter(|a| a.map_or("opencode", CloudAgent::as_str) == runtime)
        .ok_or(UNAVAILABLE)?;
    if crate::composer_target(s).and_then(|t| t.conversation_id()) != Some(row.key.as_str()) { return Err(CHOICE_UNKNOWN.into()); }
    admit(s, agent).map(|mut a| { a.queued = true; Some(a) })
}
pub(crate) fn admission(s: &State) -> Result<Option<Admission>, String> {
    if let Some(row) = &s.queue_in_flight { return queue_admission(s, row); }
    if !s.cloud_computer.switch { return Ok(None); }
    if choice_unknown(s) { return Err(CHOICE_UNKNOWN.into()); }
    if pending_here(s) || uncertain_here(s).is_some() {
        return Err(UNCERTAIN.into());
    }
    let Some(agent) = selected_agent(s) else { return Ok(None); };
    admit(s, agent).map(Some)
}
fn admit(s: &State, agent: Option<CloudAgent>) -> Result<Admission, String> {
    if use_old_stand_in(s) || s.engine != Some(crate::Kind::Native) {
        return Err(format!("Not sent: {UNAVAILABLE}"));
    }
    let target = crate::composer_target(s).ok_or_else(|| format!("Not sent: {UNAVAILABLE}"))?;
    let runtime = agent.map_or("opencode", CloudAgent::as_str);
    let pick = target.pick(s);
    let model = pick.map(|p| p.model.clone()).or_else(|| target.teammate.model.clone());
    // An unpicked account defaults to the computer's sign-in for cloud.
    let named_account = match pick.and_then(|p| p.account.as_ref()) {
        Some(explicit) => explicit.is_some(),
        None => target.teammate.account.is_some(),
    };
    let mode = target.mode(s, runtime);
    if let Some(why) = locust_core::org_policy::turn_refusal(Some(&locust_core::org_policy::current()), runtime, model.as_deref(), &mode, true, named_account) {
        return Err(format!("Not sent: {why}"));
    }
    if named_account { return Err(format!("Not sent: {ADDED_ACCOUNT}")); }
    if model.as_deref().is_some_and(|m| m.starts_with("own-")) {
        return Err("Not sent: A model of your own answers from this computer, so it cannot go to your cloud computer. Pick an OpenCode model, or turn Cloud off.".into());
    }
    if runtime == "opencode" && version_of(s, runtime).as_deref().is_some_and(locust_core::runtime::opencode::version_uses_acp) {
        return Err("Not sent: OpenCode 2 runs on this computer through ACP. Turn Cloud off for this conversation, or choose an OpenCode 1 installation for the cloud route.".into());
    }
    let folder = folder(s).ok_or_else(|| "Choose the folder your teammates work in first.".to_owned())?;
    Ok(Admission { folder, agent, teammate: target.teammate.name.clone(), queued: false, marker: None, receipt_seen: false, answer: Arc::default() })
}

pub(crate) fn admitted(s: &mut State, key: &str, cloud: &Admission, conversation: &str, mission: Option<&str>) {
    if let Some(mission) = mission { s.cloud_computer.cloud_missions.insert(mission.to_owned()); }
    // A detached start cannot remove the choice a newer draft made meanwhile.
    if key != conversation {
        s.cloud_computer.choices.insert(conversation.to_owned(),
            Some(if cloud.agent.is_none() { ChatChoice::OpenCode } else { ChatChoice::Computer }));
    }
}

/// Called after the ordinary start receipt has returned the original packet
/// (or held it as unconfirmed), both on screen and off it.
pub(crate) fn refused(s: &mut State, cloud: &Admission, key: &str, original: crate::composer::BoxDraft, error: &str) {
    use crate::cloud_setup::Phase;
    if crate::send_away::unconfirmed(error) {
        if !cloud.queued {
            if cloud.receipt_seen {
                clear_uncertain_note(s, key);
            } else {
                keep_uncertain(s, key.to_owned(), cloud.marker.clone(), original);
            }
        }
        return;
    }
    let answer = locust_core::invariants::lock(&cloud.answer).take();
    let (phase, repo, agent, computer, message) = match answer {
        Some(CloudDispatchError::CloudSetupNeeded { message, setup }) =>
            (if setup.permission { Phase::Permission } else { Phase::Ask }, setup.repo, cloud.agent, None, message),
        Some(CloudDispatchError::CloudSignInNeeded { message, sign_in }) =>
            (Phase::SignIn, sign_in.repo, Some(sign_in.agent), Some(sign_in.computer), message),
        _ => return,
    };
    s.cloud_computer.generation += 1;
    s.cloud_computer.check_owner = Some(key.to_owned());
    s.cloud_computer.check_path = Some(cloud.folder.clone());
    s.cloud_computer.check_teammate = Some(cloud.teammate.clone());
    s.cloud_computer.setup = Some(dialog(phase, Some(repo), agent, computer, message, Some(cloud.folder.clone())));
}

pub(super) struct Pending {
    target: composer::DraftTarget,
    original: composer::BoxDraft,
    folder: PathBuf,
    agent: Option<CloudAgent>,
    teammate: String,
    answer: Arc<dyn Answer>,
    phase: Option<locust_core::cloud_turns::CloudStartPhase>,
}

pub(crate) fn pending_here(s: &State) -> bool {
    if !s.cloud_computer.switch { return false; }
    let Some(key) = composer_key(s) else { return false; };
    s.cloud_computer.pending_sends.iter().any(|p| s.drafts.resolved(&p.target) == key)
}

/// This is a preparation ticket, not a local Flight or an admitted mission.
/// Until the engine speaks cloud admission, its production port explicitly
/// refuses this route. Stand-in ports exercise the same asynchronous handback.
pub(crate) fn submit(s: &mut State, typed: &str) -> bool {
    let Some(agent) = selected_agent(s) else { return false; };
    if pending_here(s) { return true; }
    if uncertain_here(s).is_some() {
        s.composer_note = Some(UNCERTAIN.into());
        return true;
    }
    let Some(target) = crate::composer_target(s) else { return true; };
    let runtime = agent.map_or("opencode", CloudAgent::as_str);
    let teammate = target.teammate.name.clone();
    let pick = target.pick(s);
    let model = pick.map(|p| p.model.clone()).or_else(|| target.teammate.model.clone());
    let account = match pick.and_then(|p| p.account.as_ref()) {
        Some(explicit) => explicit.as_ref(),
        None => target.teammate.account.as_ref(),
    };
    let mode = target.mode(s, runtime);
    // Same check and order as codex-mission.ts:1686–1689, before asking the port.
    if let Some(why) = locust_core::org_policy::turn_refusal(Some(&locust_core::org_policy::current()), runtime, model.as_deref(), &mode, true, account.is_some()) {
        s.composer_note = Some(format!("Not sent: {why}"));
        return true;
    }
    if account.is_some() {
        s.composer_note = Some(format!("Not sent: {ADDED_ACCOUNT}"));
        return true;
    }
    if model.as_deref().is_some_and(|m| m.starts_with("own-")) {
        s.composer_note = Some("Not sent: A model of your own answers from this computer, so it cannot go to your cloud computer. Pick an OpenCode model, or turn Cloud off.".into());
        return true;
    }
    // A production engine has to own admission, including the spending gate.
    // Never ask a standalone dispatch service or ordinary local send to do it.
    if !port(s).is_some_and(|p| p.dispatch_attached()) {
        s.composer_note = Some(format!("Not sent: {UNAVAILABLE}"));
        return true;
    }
    if !crate::can_send(s) { return true; }
    let Some(folder) = folder(s) else {
        s.composer_note = Some("Choose the folder your teammates work in first.".into());
        return true;
    };
    let version = version_of(s, runtime);
    // codex-mission.ts:1914–1916: OpenCode 2 speaks local ACP, not the
    // legacy cloud server protocol.
    if runtime == "opencode" && version.as_deref().is_some_and(locust_core::runtime::opencode::version_uses_acp) {
        s.composer_note = Some("Not sent: OpenCode 2 runs on this computer through ACP. Turn Cloud off for this conversation, or choose an OpenCode 1 installation for the cloud route.".into());
        return true;
    }
    let follows = target.ledger.and_then(|p| p.snapshot.turn_metas.last()).map(|m| m.mission_id.clone());
    let original = composer::BoxDraft { words: typed.to_owned(), files: s.attached.clone(), why: None };
    let (words, attached) = crate::page_points_ui::with_points(s, typed, &s.attached);
    let prompt = composer::with_attachments(&words, &attached);
    let Some(destination) = crate::composer_wiring::capture_draft_key(s) else { return true; };
    let request = Request::Dispatch(Dispatch {
        // Temporary request identity, NOT a native ledger id. The engine-owned
        // start contract must allocate and return its own admitted mission.
        mission_id: format!("m_cloud_{}_{}", std::process::id(), locust_core::invariants::unique_nanos()),
        folder: folder.clone(),
        runtime: runtime.into(),
        version,
        model,
        files: locust_core::cloud_turn_dispatch::prompt_attachment_files(&prompt),
        prompt,
        follows,
        side: false,
    });
    match ask(s, request) {
        Ok(answer) => {
            s.cloud_computer.pending_sends.push(Pending { target: destination, original, folder, agent, teammate, answer, phase: None });
            s.draft.clear();
            s.attached.clear();
            s.composer_note = None;
            s.draft_return_note = None;
        }
        Err(why) => {
            // Synchronous refusal: no work admitted by Port::ask.
            s.composer_note = Some(format!("Not sent: {why}"));
        }
    }
    true
}

fn restore(s: &mut State, pending: &Pending, why: &str) {
    let key = s.drafts.resolved(&pending.target);
    if composer_key(s).as_deref() == Some(key.as_str()) {
        let words = composer::Drafts::restored_text(&pending.original.words, &s.draft.text);
        s.draft.replace_text(words);
        let mut files = pending.original.files.clone();
        composer::drafts::add_unique_files(&mut files, std::mem::take(&mut s.attached));
        s.attached = files;
        s.draft_return_note = Some(why.into());
        s.draft.focused = true;
    } else {
        s.drafts.return_to(&key, &pending.original.words, &pending.original.files, Some(why));
        s.draft_return_note = Some(crate::send_away::RETURNED_ELSEWHERE.into());
    }
}

fn settle(s: &mut State, pending: Pending, result: Result<Reply, CloudComputerError>) {
    use crate::cloud_setup::Phase;
    match result {
        Ok(Reply::Dispatch(Err(CloudDispatchError::CloudSetupNeeded { message, setup }))) => {
            restore(s, &pending, SETUP_NEEDED);
            // App.tsx:5976–5983: a permission refusal lands on Permission,
            // otherwise the paid Set up question. Preserve the folder of the press.
            s.cloud_computer.generation += 1;
            s.cloud_computer.check_owner = Some(s.drafts.resolved(&pending.target));
            s.cloud_computer.check_path = Some(pending.folder.clone());
            s.cloud_computer.check_teammate = Some(pending.teammate.clone());
            s.cloud_computer.setup = Some(dialog(if setup.permission { Phase::Permission } else { Phase::Ask },
                Some(setup.repo), pending.agent, None, message, Some(pending.folder)));
        }
        Ok(Reply::Dispatch(Err(CloudDispatchError::CloudSignInNeeded { message, sign_in }))) => {
            restore(s, &pending, &format!("Not sent: {message} Your message is back in the box."));
            s.cloud_computer.generation += 1;
            s.cloud_computer.check_owner = Some(s.drafts.resolved(&pending.target));
            s.cloud_computer.check_path = Some(pending.folder.clone());
            s.cloud_computer.check_teammate = Some(pending.teammate.clone());
            s.cloud_computer.setup = Some(dialog(Phase::SignIn, Some(sign_in.repo), Some(sign_in.agent),
                Some(sign_in.computer), message, Some(pending.folder)));
        }
        Ok(Reply::Dispatch(Err(CloudDispatchError::RuntimeStartFailed { message }))) => {
            restore(s, &pending, &format!("Not sent: {message} Your message is back in the box."));
        }
        Ok(Reply::Dispatch(Ok(()))) => {
            // Dispatch's current reply means remote completion, not admission.
            // Do not fabricate a local conversation or return words as unsent.
        }
        _ => {
            // Unknown is not a known refusal. Keep separately, never in the
            // editable box as an automatic resend (queue's established rule).
            let key = s.drafts.resolved(&pending.target);
            if composer_key(s).as_deref() == Some(key.as_str()) {
                s.draft_return_note = Some(UNCERTAIN.into());
            }
            keep_uncertain(s, key, None, pending.original);
        }
    }
}

pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    let pending = std::mem::take(&mut s.cloud_computer.pending_sends);
    for mut p in pending {
        if let Some(result) = p.answer.poll() {
            settle(s, p, result);
            changed = true;
            continue;
        }
        let phase = match p.answer.progress() {
            Some(Progress::Prepare(phase)) => Some(phase),
            _ => None,
        };
        if p.phase != phase {
            changed = true;
            p.phase = phase;
        }
        s.cloud_computer.pending_sends.push(p);
    }
    changed
}

/// The address of the box is for restoration only; its exact start marker is
/// the proof of admission. A conversation can be renamed or left behind while
/// the answer travels. Do not match a title, prompt, root, or latest tip.
pub(super) struct UncertainSend {
    key: String,
    marker: Option<String>,
    id: u128,
    packet: composer::BoxDraft,
}

fn keep_uncertain(s: &mut State, key: String, marker: Option<String>, packet: composer::BoxDraft) {
    s.cloud_computer.uncertain_sends.push(UncertainSend {
        key, marker, id: locust_core::invariants::unique_nanos(), packet,
    });
    reconcile_uncertain_read(s);
}

#[cfg(test)]
pub(super) fn keep_uncertain_for_test(s: &mut State, key: String, packet: composer::BoxDraft) {
    keep_uncertain(s, key, None, packet);
}

pub(crate) fn tracks_receipts(s: &State) -> bool {
    s.cloud_computer.switch && (!s.cloud_computer.uncertain_sends.is_empty()
        || crate::send_away::tracks_cloud_receipts(s))
}

fn uncertain_at(s: &State) -> Option<usize> {
    if !s.cloud_computer.switch { return None; }
    let key = composer_key(s)?;
    s.cloud_computer.uncertain_sends.iter().position(|send| send.key == key)
}

pub(crate) fn uncertain_here(s: &State) -> Option<&composer::BoxDraft> {
    Some(&s.cloud_computer.uncertain_sends.get(uncertain_at(s)?)?.packet)
}

/// The two exits are evidence of this exact press or an explicit handback.
/// When a different send is starting from the same unnamed slot, wait until
/// the person returns to that box, rather than restore into the newer draft.
pub(crate) fn restore_handle(s: &State) -> Option<u128> {
    if crate::send_away::on_starting_row(s) { return None; }
    Some(s.cloud_computer.uncertain_sends.get(uncertain_at(s)?)?.id)
}

const RESTORED_UNCERTAIN: &str =
    "Your message may already have been sent. Check the conversation before pressing Send again.";

pub(crate) fn restore_uncertain_here(s: &mut State, tx: &mut rune::Tx, handle: u128) {
    if restore_handle(s) != Some(handle) { return; }
    let Some(at) = uncertain_at(s) else { return };
    let packet = s.cloud_computer.uncertain_sends.remove(at);
    clear_uncertain_note(s, &packet.key);
    s.draft.replace_text(composer::Drafts::restored_text(&packet.packet.words, &s.draft.text));
    let mut files = packet.packet.files;
    composer::drafts::add_unique_files(&mut files, std::mem::take(&mut s.attached));
    s.attached = files;
    s.draft_return_note = Some(RESTORED_UNCERTAIN.into());
    s.draft.focused = true;
    tx.focus_key("composer");
}

fn clear_uncertain_note(s: &mut State, key: &str) {
    if s.send_refusals.get(key).is_some_and(|note| note.starts_with("Send not confirmed. Check the conversation before sending again.")) {
        s.send_refusals.remove(key);
    }
    if composer_key(s).as_deref() == Some(key) {
        // The on-screen loss also left the window's own red status. Do not
        // retain an admission warning after that exact packet is released,
        // and do not overwrite a newer or unrelated status.
        if s.status_tone == crate::StatusTone::Red
            && s.status.contains(": Send not confirmed. Check the conversation before sending again.") {
            s.status.clear();
            s.status_tone = crate::StatusTone::Muted;
        }
        if s.draft_return_note.as_deref() == Some(UNCERTAIN) { s.draft_return_note = None; }
        if s.composer_note.as_deref() == Some(UNCERTAIN) { s.composer_note = None; }
    }
}

pub(crate) fn reconcile_uncertain(s: &mut State, markers: &[String]) -> bool {
    if !tracks_receipts(s) { return false; }
    crate::send_away::observe_cloud_markers(s, markers);
    let mut cleared = Vec::new();
    s.cloud_computer.uncertain_sends.retain(|send| {
        let matched = send.marker.as_ref().is_some_and(|id| markers.contains(id));
        if matched { cleared.push(send.key.clone()); }
        !matched
    });
    for key in &cleared {
        if !s.cloud_computer.uncertain_sends.iter().any(|send| &send.key == key) {
            clear_uncertain_note(s, key);
        }
    }
    !cleared.is_empty()
}

/// The summary and pane reads have already happened. This catches a record
/// that landed before the refusal, too. No new disk read, worker or timer.
pub(crate) fn reconcile_uncertain_read(s: &mut State) -> bool {
    if !tracks_receipts(s) { return false; }
    let mut markers: Vec<String> = s.ledger_summaries.values()
        .filter_map(|summary| summary.window_send_id.clone()).collect();
    for pane in s.ledger.iter().chain(s.parked_ledgers.iter()) {
        if let Some(worker) = &pane.worker {
            markers.extend(worker.window_send_ids().map(str::to_owned));
        }
    }
    reconcile_uncertain(s, &markers)
}

/// shared/start-phase.ts:27–34. Shown only for the exact box whose preparation
/// is pending, not the last cloud request in the window.
pub(crate) fn phase_words(s: &State) -> Option<String> {
    if !s.cloud_computer.switch { return None; }
    let key = composer_key(s)?;
    let pending = s.cloud_computer.pending_sends.iter().find(|p| s.drafts.resolved(&p.target) == key)?;
    Some(pending.phase.map_or_else(|| "Starting".into(),
        |phase| phase.label(pending.agent.map_or("OpenCode", CloudAgent::display_name))))
}

