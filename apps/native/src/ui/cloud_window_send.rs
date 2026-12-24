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
const UNCERTAIN: &str = "Your cloud computer did not answer. Your message may already have been sent — check the conversation before pressing Send.";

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
            s.cloud_computer.uncertain_sends.insert(key, pending.original);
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

pub(crate) fn uncertain_here(s: &State) -> Option<&composer::BoxDraft> {
    if !s.cloud_computer.switch { return None; }
    s.cloud_computer.uncertain_sends.get(&composer_key(s)?)
}

/// shared/start-phase.ts:27–34. Shown only for the exact box whose preparation
/// is pending, not the last cloud request in the window.
pub(crate) fn phase_words(s: &State) -> Option<String> {
    use locust_core::cloud_turns::CloudStartPhase::*;
    if !s.cloud_computer.switch { return None; }
    let key = composer_key(s)?;
    let pending = s.cloud_computer.pending_sends.iter().find(|p| s.drafts.resolved(&p.target) == key)?;
    Some(match pending.phase {
        Some(CloudMaking) => "Making your cloud computer, about a minute".into(),
        Some(CloudWaking) => "Waking your cloud computer, about a minute and a half".into(),
        Some(CloudInstalling) => format!("Setting up {} on your cloud computer", pending.agent.map_or("OpenCode", CloudAgent::display_name)),
        Some(CloudBringing) => "Bringing this folder to your cloud computer".into(),
        None => "Starting".into(),
    })
}

