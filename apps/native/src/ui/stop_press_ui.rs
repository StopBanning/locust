//! Stop on a run that is still starting (Electron's `stopPress`, 0.806): the send has not answered with the run's name
//! yet, but the runtime is already going, so the composer offers Stop and a press is remembered, not dropped. When the
//! start lands with the name, the remembered press is honoured at once.
use super::*;
use locust_core::stop_press::{StopPress, StoppableRun, stop_press};

/// The send is out and its answer has not been taken yet: Electron's `starting` phase, for the conversation on screen.
/// A send keeps its message on the flight until the answer is taken, which covers the moment between the answer
/// landing and the window reading it.
pub(super) fn starting(s: &State) -> bool {
    !s.demo
        && s.flight.as_ref().is_some_and(|f| {
            (s.sending.is_pending() || f.message.is_some()) && active_matches(s, &f.teammate_id, f.conversation_id.as_deref())
        })
}

/// Whether the composer offers Stop: for a running turn this window may stop, and for one still starting. (`can_stop`
/// stays the running-only test, which the turn's other controls and tests read.)
pub(super) fn offered(s: &State) -> bool {
    can_stop(s) || starting(s) || acknowledged_here(s)
}

/// Composer.tsx:2315–2333 (3f8b2e0b2): the run still occupies the Stop
/// seat until its own terminal receipt, including after a successful IPC.
pub(super) fn acknowledged_here(s: &State) -> bool {
    let Some(pane) = s.ledger.as_ref().filter(|p| p.snapshot.running && p.after_tip.is_none()) else { return false };
    if send_away::asked_to_stop(s, pane) { return true; }
    let Some(id) = s.stop_acknowledged.as_deref() else { return false };
    if s.engine == Some(Kind::Native) {
        pane.snapshot.tip == id
    } else {
        pane.conversation.conversation_id.as_deref() == Some(id)
    }
}

pub(super) fn cancelling(s: &State) -> bool {
    s.stopping.is_pending() || s.stopping_receipt_pending
        || s.stop_when_named.as_ref().is_some_and(|key| shown_key(s).as_ref() == Some(key))
        || acknowledged_here(s)
}

/// The key a starting run is filed under: its conversation once it has one, else the teammate it was sent to.
fn shown_key(s: &State) -> Option<String> {
    let f = s.flight.as_ref()?;
    Some(f.conversation_id.clone().unwrap_or_else(|| format!("pending:{}", f.teammate_id)))
}

/// Called by Stop before it cancels: true when the press was answered here (remembered for a starting run).
pub(super) fn remembered(s: &mut State) -> bool {
    if !starting(s) {
        return false;
    }
    let key = shown_key(s);
    match stop_press(Some(StoppableRun { phase: "starting", run_id: None }), key.as_deref()) {
        StopPress::CancelWhenNamed { key } => {
            s.stop_when_named = Some(key);
            s.status = "Stopping…".into();
            s.status_tone = StatusTone::Muted;
        }
        StopPress::Cancel { .. } | StopPress::Nothing => {}
    }
    true
}

/// After a send lands: a press remembered while it was starting stops the turn it started. Returns whether it acted.
pub(super) fn named(s: &mut State) -> bool {
    if s.sending.is_pending() || s.stop_when_named.is_none() {
        return false;
    }
    s.stop_when_named = None;
    // A send that failed started nothing (its flight is gone); there is nothing to stop.
    let Some(conversation) = s.flight.as_ref().and_then(|f| f.conversation_id.clone()) else {
        return true;
    };
    let marked = send_away::turn_on_screen(s, &conversation);
    if let Some(turn) = &marked { s.stopped_by_you.insert(turn.clone()); }
    if s.engine != Some(Kind::Native) {
        // Through the door: the start set the window's own turn, so Stop takes its ordinary path.
        stop(s);
        return true;
    }
    // Native: by the engine's registry, before the window's ledger has seen the turn running. By the turn's own id, as
    // an ordinary Stop is: `acknowledged_here` looks for it, and a reply's differs from its conversation's.
    let turn = marked.clone().unwrap_or(conversation);
    s.stopping_person_turn = marked;
    s.stopping_turn = Some(turn.clone());
    s.stopping_receipt_pending = true;
    s.stopping.request(turn, |id| {
        let result = stop_by_id(true, &id);
        (id, result)
    });
    true
}

/// Why a Stop had nothing to stop: the turn finished by itself first.
pub(super) const ALREADY_ENDED: &str = "That turn had already ended.";

/// Asks for one conversation's turn to stop, by its id alone, whatever is on screen. Waits for the answer, so call it
/// off the window's thread.
pub(super) fn stop_by_id(native: bool, id: &str) -> Result<String, String> {
    // A turn this process runs stops through the runtime (turn/interrupt, recorded as cancelled); any other goes
    // through Locust's door.
    let api = locust_core::engine_api::api();
    let running = api.running_now()?;
    if running.iter().any(|run| run == id) {
        return api.stop(id);
    }
    if native {
        return Err(ALREADY_ENDED.to_owned());
    }
    Engine::local().and_then(|e| e.stop_turn(id)).map_err(|words| {
        if native::door_unreachable(&words) { STOP_ELSEWHERE.to_owned() } else { words }
    })
}

#[cfg(test)]
#[path = "stop_press_ui_tests.rs"]
mod tests;
