//! The Composer's live route control (status.ts:578–594, App.tsx:6255–6347).
use super::*;
use locust_core::native::live_handoff::{Accepted, Request, SWITCHING};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Source {
    anchor: String,
    mission: String,
    run: String,
    pub(super) runtime: String,
    pub(super) account: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Availability {
    Idle,
    Starting,
    Available(Source),
    Switching,
}

impl Availability {
    pub(super) fn title(&self) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::Starting => Some("Waiting for it to start before it can be handed over"),
            Self::Available(_) => Some("Hand this to another AI agent"),
            Self::Switching => Some(SWITCHING),
        }
    }
    pub(super) fn locked(&self) -> bool { matches!(self, Self::Starting | Self::Switching) }
}

pub(super) fn holds_open_turn(s: &State) -> bool {
    s.handoff_source.as_ref().is_some_and(|source|
        s.ledger.as_ref().and_then(|p| p.conversation.conversation_id.as_deref()) == Some(source.anchor.as_str()))
}

pub(super) fn availability(s: &State) -> Availability {
    if s.handoff_source.is_some() { return Availability::Switching; }
    if !composer_running(s) || s.engine != Some(Kind::Native) { return Availability::Idle; }
    let Some(target) = composer_target(s) else { return Availability::Starting; };
    if let (Some(anchor), Some(pane)) = (target.conversation_id(), target.ledger)
        && pane.snapshot.running
        && !pane.loading
        && pane.after_tip.is_none()
        && let Some(meta) = pane.snapshot.turn_metas.iter().find(|m| m.mission_id == pane.snapshot.tip)
        && let Some(run) = meta.run_id.as_deref()
    {
        return Availability::Available(Source {
            anchor: anchor.to_owned(), mission: meta.mission_id.clone(), run: run.to_owned(),
            runtime: meta.runtime.clone(),
            account: locust_core::agent_accounts::account_from_route(&meta.resolved_route_id).map(str::to_owned),
        });
    }
    Availability::Starting
}

pub(super) fn model_chip_pressed(s: &mut State, id: String) {
    let source = match availability(s) {
        Availability::Starting | Availability::Switching => return,
        Availability::Available(source) => Some(source),
        Availability::Idle => None,
    };
    open_models(s, id);
    s.handoff_menu = source.filter(|_| s.model_menu.is_some());
    s.handoff_effort = None;
}

/// True means this press belonged to the live control. Never stage it as the new conversation's route.
pub(super) fn model_picked(s: &mut State, target_id: &str, pick: &TurnPick, drawn: Option<&Source>) -> bool {
    if s.model_menu.as_deref() != Some(target_id) || drawn != s.handoff_menu.as_ref() {
        return drawn.is_some() || s.handoff_menu.is_some();
    }
    let current = availability(s);
    if current == Availability::Idle && s.handoff_menu.is_none() { return false; }
    if s.handoff_source.is_some() { return true; }
    let Availability::Available(source) = current else { return true; };
    if s.handoff_menu.as_ref() != Some(&source) { return true; }
    let Some(target) = composer_target(s).filter(|t| t.teammate.id == target_id) else { return true; };
    let runtime = pick.runtime.as_deref().or(target.teammate.runtime.as_deref()).unwrap_or(source.runtime.as_str()).to_owned();
    let account = pick.account.clone().unwrap_or_default();
    if runtime == source.runtime && account == source.account { return true; }
    // The choice the person actually made, even when the destination cannot run it. Host preflight refuses it
    // while the source still runs; never ask a route-dependent fallback to widen it.
    let mode = target.mode(s, &source.runtime);
    let request = Request {
        anchor: source.anchor.clone(), mission: source.mission.clone(), run: source.run.clone(),
        runtime, mode, model: Some(pick.model.clone()), effort: pick.effort.clone(), account,
    };
    s.handoff_source = Some(source);
    s.handoff_menu = None;
    s.handoff_job.request(request, |request| locust_core::engine_api::api().handoff(request));
    true
}

pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let Some(result) = s.handoff_job.take() else { return false };
    let Some(source) = s.handoff_source.take() else { return true };
    let here = s.ledger.as_ref().is_some_and(|pane| pane.conversation.conversation_id.as_deref() == Some(source.anchor.as_str()));
    match result {
        Ok(Accepted { started, mission }) => {
            // Keep the stored destination, retarget only the blocker. A queued row for another conversation still waits
            // for the handed-off mission when it originally waited for this source.
            let mut changed = false;
            for row in &mut s.queue_rows {
                if row.wait_for.as_deref() == Some(source.mission.as_str()) {
                    row.wait_for = Some(mission.clone());
                    changed = true;
                }
            }
            if changed { persist_queue(s); }
            if here && let Some(pane) = &s.ledger {
                let title = s.recent.iter().find(|row| row.id == source.anchor)
                    .map(|row| row.title.clone()).unwrap_or_default();
                let header = pane.header.clone();
                s.picks.remove(&header.id);
                if pane.snapshot.tip == source.mission {
                    begin_ledger(s, started.conversation_id, title, header, Some(source.mission), tx);
                }
            }
        }
        Err(why) => {
            if here { s.composer_note = Some(why); }
        }
    }
    true
}

#[cfg(test)]
#[path = "live_handoff_ui_tests.rs"]
mod tests;
