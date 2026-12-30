//! An in-flight handoff reserves the conversation until its linked successor is admitted.

use super::*;
use std::sync::Condvar;

#[cfg(test)]
pub(super) static BEFORE_SUCCESSOR: Mutex<Option<Box<dyn FnOnce() + std::marker::Send>>> = Mutex::new(None);

pub const SWITCHING: &str = "Handing it over";
pub const ON_THE_CLOUD: &str = "This is running on your cloud computer. Stop it first, then choose where to continue. Nothing was changed.";
pub const IN_CODEX_CLOUD: &str = "This is running in Codex Cloud. Stop it first, then choose where to continue. Nothing was changed.";
pub const NOT_ACTIVE: &str = "That mission is no longer active, so there is nothing to hand off.";
const STOPPED_UNSAFE: &str = "The mission was stopped, but it could not be reconciled, so nothing was handed off.";
/// codex-mission.ts:3769-3774 over mission-store's checkpoint.ts:215-219: a ledger that stops short of its end is
/// reconciled `unsafe`, and a brief from it would carry that damage into the next run.
const STOPPED_TORN: &str = "The mission was stopped, but it could not be handed off safely: The mission ledger stopped short of its end during recovery, so the recorded history is incomplete.";
// The prior turn can have a post-edit check to write after its runtime closes. Never time out sooner than the
// ordinary check would have spent; tests that deliberately break the notification still have a short watchdog.
const WRITER_WAIT: Duration = if cfg!(test) { Duration::from_secs(22) } else {
    Duration::from_millis(crate::edit_check::CHECK_TIMEOUT_MS + 30_000)
};
pub(crate) const IPC_WAIT: Duration = Duration::from_millis(crate::edit_check::CHECK_TIMEOUT_MS + 90_000);


#[derive(Clone, Debug)]
pub struct Request {
    pub anchor: String,
    pub mission: String,
    pub run: String,
    pub runtime: String,
    pub mode: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub account: Option<String>,
}

struct Receipt {
    mission: String,
    settled: Mutex<bool>,
    finished: Condvar,
}

// Always take the RUNNING mutex before this one when both are needed. The final send admission uses the
// same lock order as reservation, so the source's writer finishing cannot admit a competing continuation.
static HANDOFFS: Mutex<Option<HashMap<String, Arc<Receipt>>>> = Mutex::new(None);
static NATIVE_SOURCES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// Only registered ordinary turns supply a canonical anchor; a mission ID is not an alias for that anchor.
pub(super) fn registered(mission: &str, anchor: &str) {
    crate::invariants::lock(&NATIVE_SOURCES).get_or_insert_with(HashMap::new).insert(mission.to_owned(), anchor.to_owned());
}

pub(super) fn unregistered(mission: &str) {
    if let Some(sources) = crate::invariants::lock(&NATIVE_SOURCES).as_mut() {
        sources.remove(mission);
    }
}

fn reservations<T>(f: impl FnOnce(&mut HashMap<String, Arc<Receipt>>) -> T) -> T {
    f(crate::invariants::lock(&HANDOFFS).get_or_insert_with(HashMap::new))
}

pub(super) struct Reservation {
    anchor: String,
    receipt: Arc<Receipt>,
    stop: Arc<AtomicBool>,
    aborted: bool,
    validated: bool,
    pub(super) successor: Option<String>,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        reservations(|all| { all.remove(&self.anchor); });
    }
}

impl Reservation {
    fn acquire(anchor: &str, mission: &str) -> Result<Self, String> {
        with_running(|running| reservations(|all| {
            if all.contains_key(anchor) || all.values().any(|r| r.mission == mission) {
                return Err(SWITCHING.to_owned());
            }
            let owns_anchor = crate::invariants::lock(&NATIVE_SOURCES).as_ref()
                .and_then(|sources| sources.get(mission)).is_some_and(|held| held == anchor);
            if !owns_anchor { return Err(NOT_ACTIVE.to_owned()); }
            let stop = running.get(mission)
                .filter(|stop| running.get(anchor).is_some_and(|owner| Arc::ptr_eq(stop, owner)))
                .filter(|flag| !flag.load(Ordering::Acquire))
                .ok_or(NOT_ACTIVE)?
                .clone();
            let receipt = Arc::new(Receipt { mission: mission.to_owned(), settled: Mutex::new(false), finished: Condvar::new() });
            all.insert(anchor.to_owned(), receipt.clone());
            Ok(Self { anchor: anchor.to_owned(), receipt, stop, aborted: false, validated: false, successor: None })
        }))
    }

    pub(super) fn stop_and_read(&mut self, store: &Store) -> Result<TurnRecords, String> {
        let stopped = with_running(|running| {
            running.get(&self.receipt.mission).is_some_and(|flag| Arc::ptr_eq(flag, &self.stop))
                && !self.stop.swap(true, Ordering::AcqRel)
        });
        if !stopped {
            return Err(NOT_ACTIVE.to_owned());
        }
        self.aborted = true;
        let settled = crate::invariants::lock(&self.receipt.settled);
        let (done, _) = self.receipt.finished.wait_timeout_while(settled, WRITER_WAIT, |done| !*done)
            .unwrap_or_else(|e| e.into_inner());
        if !*done {
            return Err(STOPPED_UNSAFE.to_owned());
        }
        let id = &self.receipt.mission;
        let path = store.write_path(id).map_err(|_| STOPPED_UNSAFE)?;
        if crate::ledger::read_ledger(&path).is_ok_and(|read| !read.unreadable && !read.issues.is_empty()) {
            return Err(STOPPED_TORN.to_owned());
        }
        let settled = crate::ledger::read_settled_handoff(&path, id).map_err(|_| STOPPED_UNSAFE)?;
        self.validated = true;
        #[cfg(test)]
        {
            let pause = crate::invariants::lock(&BEFORE_SUCCESSOR).take();
            if let Some(pause) = pause { pause(); }
        }
        Ok(TurnRecords { path, metadata: settled.metadata, events: settled.events, checkpoints: settled.checkpoints, incomplete: false })
    }

    pub(super) fn switched(&self) -> bool { self.aborted }
}

pub(super) fn blocks(key: &str, admitted: Option<&Reservation>) -> bool {
    reservations(|all| {
        all.iter().any(|(anchor, held)| (anchor == key || held.mission == key)
            && !admitted.is_some_and(|ticket| Arc::ptr_eq(&ticket.receipt, held)))
    })
}

/// The exact writer, including host-side records, has finished. Never inferred from a terminal event alone.
pub(super) fn writer_finished(mission: &str) -> bool {
    reservations(|all| {
        if let Some(receipt) = all.values().find(|r| r.mission == mission) {
            *crate::invariants::lock(&receipt.settled) = true;
            receipt.finished.notify_all();
            true
        } else { false }
    })
}

#[derive(Debug)]
pub struct Accepted {
    pub started: Started,
    pub mission: String,
}

pub fn handoff(request: Request) -> Result<Accepted, String> {
    if !crate::ledger::safe_id(&request.anchor) || !crate::ledger::safe_id(&request.mission) {
        return Err(NOT_ACTIVE.to_owned());
    }
    let mut ticket = Reservation::acquire(&request.anchor, &request.mission)?;
    let store = store().ok_or("The native data folder is unavailable.")?;
    // An engine can own a side question or comparison too, but neither can be a thread handoff.
    // The source metadata and folder must belong to this writer, not to an Electron copy.
    let path = store.write_path(&request.mission).map_err(|_| NOT_ACTIVE)?;
    let meta = crate::ledger::read_ledger_for_handoff_start(&path, &request.mission).ok_or(NOT_ACTIVE)?;
    if meta["runId"].as_str() != Some(request.run.as_str()) {
        return Err(NOT_ACTIVE.to_owned());
    }
    // Its work is in the cloud's copy of the folder: the next agent would begin again here, in the folder itself.
    if super::codex_cloud_turn::marked(&meta) {
        return Err(IN_CODEX_CLOUD.to_owned());
    }
    if meta.get("cloudComputer").is_some_and(|mark| mark != &json!(false)) {
        return Err(ON_THE_CLOUD.to_owned());
    }
    let mode = Mode::parse(&request.mode).ok_or("Choose a mode Locust knows. Nothing was changed.")?;
    // Apple's on-device model says why itself, in Electron's words: the send refuses it before the source is stopped.
    if request.runtime != crate::runtime::apple::APPLE_RUNTIME && !crate::mode_facts::runs_on(mode.as_str(), &request.runtime) {
        return Err("The AI agent cannot run in that mode. Nothing was changed.".into());
    }
    if crate::limits::limited_runtimes(&store).contains_key(&crate::agent_accounts::usage_key(&request.runtime, request.account.as_deref())) {
        return Err("That account is at its limit. Nothing was changed.".into());
    }
    if meta["runtime"].as_str() == Some(request.runtime.as_str())
        && meta["account"].as_str() == request.account.as_deref() {
        return Err("That mission is already on this runtime. Nothing was changed.".into());
    }
    let (who, folder) = crate::invariants::lock(&ACTIVE_TEAMMATES).iter()
        .find(|(_, id, _)| id == &request.mission)
        .map(|(who, _, folder)| (who.clone(), folder.clone()))
        .ok_or(NOT_ACTIVE)?;
    let mut teammate = if who.is_empty() {
        nobody(None, request.model.clone())
    } else {
        roster_in(&store)?.into_iter().find(|t| t.id == who)
            .ok_or("The active mission's teammate is no longer on the roster. Nothing was changed.")?
    };
    teammate.account = request.account.clone();
    teammate.model = request.model.clone();
    let job = Send {
        teammate,
        conversation: Some(request.anchor.clone()),
        prompt: meta["prompt"].as_str().ok_or(NOT_ACTIVE)?.to_owned(),
        model: request.model,
        effort: request.effort,
    };
    let origin = Origin {
        folder: Some(folder),
        runtime: Some(request.runtime),
        mode: Some(mode),
        account: Some(request.account),
        ..Origin::default()
    };
    let from = crate::carry_on::display_name(meta["runtime"].as_str().unwrap_or_default());
    let result = send_inner(job, origin, Some(&mut ticket)).map_err(|why| {
        if ticket.switched() {
            if why.starts_with("The mission was stopped,") { why } else {
                format!("The mission was stopped for the handoff, but the new run did not start. {why}")
            }
        } else if why == NOT_ACTIVE {
            why
        } else {
            format!("{why} Nothing was stopped: the mission is still running on {from}.")
        }
    });
    if let Err(why) = &result
        && ticket.validated
    {
        let _ = crate::ledger_write::append_note_with_level(&path, "warning", "host.handoff-refused", why);
    }
    let result = result.map(|started| Accepted {
        started, mission: ticket.successor.take().expect("the accepted handoff names its successor"),
    });
    drop(ticket);
    if result.is_err() && !owns(&request.mission) {
        // Nothing replaced the stopped source. Let waiting app messages see its actual ending now.
        crate::app_queue::on_run_ended(&request.mission);
    }
    result
}
