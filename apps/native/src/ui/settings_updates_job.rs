//! Settings' UpdateControl: the host owns the result; the frame never waits for the feed.
use super::{SettingsPageId, State, shown_page};
use locust_core::store::Store;
use locust_core::updates::{AppUpdatePhase, AppUpdateState, UPDATE_LANE_FILE, UpdateLane, UpdateService, UpdaterLike, write_update_lane};
use rune::Tx;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

type Service = UpdateService<Box<dyn UpdaterLike>>;

#[derive(Default)]
pub(super) struct UpdateJobs {
    waker: Option<rune::Waker>,
    check: Option<Receiver<()>>,
    lane: Option<Receiver<()>>,
    next_lane: Option<bool>,
}

impl super::Panel {
    pub(crate) fn set_update_waker(&mut self, waker: rune::Waker) {
        self.update_jobs.waker = Some(waker);
    }
}

impl UpdateJobs {
    pub(super) fn checking(&self) -> bool {
        self.check.is_some()
    }
}

/// Screens.tsx:1328–1336: a click becomes busy before it asks, and the promise's completion clears busy.
pub(super) fn check_disabled(update: &AppUpdateState, busy: bool) -> bool {
    busy || matches!(update.phase, AppUpdatePhase::Unsupported | AppUpdatePhase::Checking)
}

pub(super) fn check(s: &mut State, _: &mut Tx) {
    if !showing(s) { return; }
    let p = &mut s.settings_panel;
    if p.update_jobs.checking() || p.update_installing || p.install_pending {
        return;
    }
    let Some(service) = p.update_service.clone() else { return };
    if check_disabled(&service.state(), false) { return; }
    p.update_refusal = None;
    // A stale hit can run again before the next frame. The in-flight slot is the press guard,
    // not the next frame's disabled button. The host is authoritative about the final state.
    p.update_jobs.check = Some(work(service, p.update_jobs.waker.clone(), |svc| { let _ = svc.check(); }));
    p.update = AppUpdateState {
        phase: AppUpdatePhase::Checking,
        current_version: p.update.current_version.clone(),
        every_build: p.update.every_build,
        held_back: None,
        ..AppUpdateState::default()
    };
}

/// Where this copy keeps its chosen lane; None with no data folder, when a choice lasts until the window closes.
pub(super) fn lane_file(data: Option<&Store>) -> Option<PathBuf> {
    data.map(|store| store.root().join(UPDATE_LANE_FILE))
}

/// Beta builds, on or off, as main/index.ts:9719-9727 does it: kept for the next launch (a write that fails is let go),
/// taken by the updater, and the new lane looked at once, so the switch says what it did.
fn take_lane(service: Service, file: Option<PathBuf>, every_build: bool, wake: Option<rune::Waker>) -> Receiver<()> {
    work(service, wake, move |svc| {
        if let Some(file) = file {
            let _ = write_update_lane(&file, UpdateLane { every_build });
        }
        svc.set_every_build(every_build);
        let _ = svc.check();
    })
}

/// Beta builds remains selectable (Screens.tsx:3663–3675); don't block the frame on the updater's
/// lock while a check owns it. Replacing a previously queued lane keeps the latest desired value.
pub(super) fn beta_offered(p: &super::Panel) -> bool {
    p.update.phase != AppUpdatePhase::Unsupported
        && p.update_service.as_ref().is_none_or(Service::supports_update_lanes)
}

pub(super) fn choose_lane(s: &mut State, _: &mut Tx) {
    if !showing(s) { return; }
    let p = &mut s.settings_panel;
    if p.update_installing || p.install_pending || !beta_offered(p) {
        return;
    }
    let next = !p.update.every_build;
    let Some(service) = p.update_service.clone() else {
        p.update.every_build = next;
        return;
    };
    if p.update_jobs.checking() || p.update_jobs.lane.is_some() {
        p.update_jobs.next_lane = Some(next);
    } else {
        p.update_jobs.lane = Some(take_lane(service, lane_file(s.data.as_ref()), next, p.update_jobs.waker.clone()));
    }
}

/// Download hands a Linux package URL to the OS, not to the built-in updater (Screens.tsx:1341–53).
pub(super) fn download(s: &mut State, url: &str) {
    if !showing(s) { return; }
    let p = &mut s.settings_panel;
    let live = p.update_service.as_ref().map(Service::state);
    let live = live.as_ref().unwrap_or(&p.update);
    if p.update_jobs.checking() || live.phase != AppUpdatePhase::Available || live.download_url.as_deref() != Some(url) {
        return;
    }
    p.update_refusal = None;
    s.opened_links.push(url.to_owned());
}

fn showing(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings) && shown_page(s) == Some(SettingsPageId::App)
}

fn work(service: Service, wake: Option<rune::Waker>, run: impl FnOnce(Service) + Send + 'static) -> Receiver<()> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let _wake = crate::agent_accounts_card::CompletionWake(wake);
        let send = send;
        run(service);
        let _ = send.send(());
    });
    receive
}

fn take_completed(slot: &mut Option<Receiver<()>>) -> bool {
    if let Some(result) = slot.as_ref().map(Receiver::try_recv)
        && !matches!(result, Err(TryRecvError::Empty))
    {
        *slot = None;
        return true;
    }
    false
}

/// Check completion and download receipts reach a frame without another user action. No updater
/// I/O or updater lock on the window thread: state() reads only the short-held receipt lock.
pub(super) fn tick(s: &mut State, tx: &mut Tx) -> bool {
    let on_general = showing(s);
    let p = &mut s.settings_panel;
    let jobs = &mut p.update_jobs;
    let check_ended = take_completed(&mut jobs.check);
    let lane_ended = take_completed(&mut jobs.lane);
    let mut changed = check_ended || lane_ended;
    if let Some(svc) = p.update_service.as_ref() {
        let live = svc.state();
        // The UI said Checking on the click, before the worker could publish it. A poll before
        // the worker starts must not bring the old Idle/Ready line and its buttons back.
        let published = !jobs.checking() || matches!(live.phase, AppUpdatePhase::Checking | AppUpdatePhase::Downloading);
        if published && p.update != live {
            p.update = live;
            changed = true;
        }
        if jobs.check.is_none() && jobs.lane.is_none()
            && let Some(next) = jobs.next_lane.take()
        {
            if svc.supports_update_lanes() {
                jobs.lane = Some(take_lane(svc.clone(), lane_file(s.data.as_ref()), next, jobs.waker.clone()));
            }
        }
    }
    if jobs.check.is_none() && jobs.lane.is_none() && on_general && (p.update.phase == AppUpdatePhase::Downloading
        || (p.update.phase == AppUpdatePhase::Available && p.update.download_url.is_none()))
    {
        tx.wake_after(Duration::from_millis(100));
    }
    changed
}

#[cfg(test)]
pub(crate) fn wait_for_work(s: &mut State, tx: &mut Tx) {
    // Tests send the real press and wait for the resulting receipt, never for a wall-clock timer.
    loop {
        let job = s.settings_panel.update_jobs.check.take().or_else(|| s.settings_panel.update_jobs.lane.take());
        let Some(job) = job else { break };
        job.recv().expect("the update worker completed");
        tick(s, tx);
    }
    crate::update_banner::finish_install_test(s,tx);
}

#[cfg(test)]
#[path = "settings_updates_job_tests.rs"]
pub(crate) mod tests;
