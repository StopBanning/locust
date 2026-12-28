//! Settings › General › "Your account" (Electron `components/YourAccountSettings.tsx`, accounts slice 3/4/4b).
//!
//! Draws the sealed profile copy card from `locust_core::your_account::YourAccountStatus`: signed-out guide,
//! sync switch and status, one-time recovery code alert, recovery-code bring-here form, computer-to-computer
//! ask/approve flow, and Sync now / Delete my copy actions.

use super::*;
use crate::settings_panel::components::{note, setting_row, settings_box};
use rune::TextStyle;
use chrono::{DateTime, Utc};
use locust_core::your_account::{
    AccountSyncState, BringHereResult, YourAccount, YourAccountStatus,
};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};
use std::path::PathBuf;
use std::time::Duration;
use locust_core::your_account::{AccountLink, YourAccountOptions};
use locust_core::profile_sync::SyncAccountRemote;
#[cfg(test)]
use locust_core::own_models::SecretBox;

#[path = "your_account_armed.rs"]
mod armed;

pub(crate) const HEADING: &str = "Your account";
const SWITCH_LABEL: &str = "Keep a copy on Locust\u{2019}s relay";
/// Electron YourAccountSettings.tsx:96–100: this is visible next to the signed-in lede.
pub(crate) const SYNC_OFF: &str = "Off. Your copy stays as it was; turning sync on again needs no new code.";
const READ_FAILED: &str = "Your account could not be read. Nothing changed.";
const CHANGE_FAILED: &str = "That did not finish. Nothing changed.";

type Identity = (String, u64);
const ACCOUNT_LOOK_EVERY: f64 = 5.0; // YourAccountSettings.tsx:31,59–64
const RESTART_DELAY: f64 = 0.6; // index.ts:10888–10890

// No Debug derives on anything carrying a recovery code or the sealed-copy
// host. The room authentication token is supplied only inside its worker.
enum AccountAction {
    TurnOn, TurnOff, Sync, Delete, Bring(String), BringApproved(String), Ask, StopAsk,
    Approve { room: String, match_code: String }, Ignore(String),
}
enum Work {
    Start, Read { visible_failure: bool }, SyncDue, CheckAsk, Action(AccountAction),
}
impl Work {
    fn user_action(&self) -> bool { matches!(self, Self::Action(_)) }
}

struct Answer {
    scope: Option<Identity>,
    result: Result<(Option<YourAccountStatus>, Option<String>), String>,
    bringing: Option<String>,
    staged_restore: bool,
}
struct AccountOwner {
    profile: PathBuf,
    host: Arc<YourAccount>,
    source: Arc<dyn Fn() -> Option<AccountLink> + Send + Sync>,
    expected: Arc<Mutex<Option<Identity>>>,
    event: Arc<Mutex<Option<(Option<Identity>, YourAccountStatus)>>>,
    staged_restore: Arc<AtomicBool>,
    retired: Arc<AtomicBool>,
}

#[cfg(test)]
pub(crate) struct TestAccountDeps {
    pub secrets: Arc<dyn SecretBox>,
    pub remote: Arc<dyn Fn(&AccountLink) -> Arc<dyn SyncAccountRemote> + Send + Sync>,
    pub running: Arc<dyn Fn() -> Result<Vec<String>, String> + Send + Sync>,
    pub now: Option<Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>>,
    pub restart: Option<Arc<dyn Fn() + Send + Sync>>,
}

#[derive(Default)]
pub(crate) struct AccountPanelState {
    pub status: YourAccountStatus,
    pub code: Option<String>,
    pub recovery_input: TextEdit,
    pub bringing: Option<String>,
    pub failure: Option<String>,
    arms: armed::Arms,
    owner: Option<AccountOwner>,
    // Unknown until Phone's own saved-state worker answers. Later unknown
    // readings leave the last landed status alone.
    scope: Option<Option<Identity>>,
    job: rune::Latest<Answer>,
    private_worker: bool,
    running: Option<Work>,
    queued: Option<(Option<Identity>, AccountAction)>,
    refresh: bool,
    start: bool,
    visible_failure: bool,
    look_at: Option<f64>,
    watch_at: Option<f64>,
    ask_at: Option<f64>,
    restart_at: Option<f64>,
    restart_requested: bool,
    event_waker: Arc<Mutex<Option<Waker>>>,
    stopped: bool,
    #[cfg(test)]
    pub test_deps: Option<TestAccountDeps>,
}

impl AccountPanelState {
    pub(super) fn busy(&self) -> bool {
        self.restart_at.is_some() || self.restart_requested || self.queued.is_some()
            || self.running.as_ref().is_some_and(Work::user_action)
            || self.running.as_ref().is_some_and(|work| matches!(work, Work::CheckAsk) && self.status.asking.is_none())
    }
}

pub(crate) fn setup(s: &mut State, waker: Waker) {
    let acct = &mut s.settings_panel.account;
    if !acct.private_worker {
        acct.job = std::mem::take(&mut acct.job).own_workers();
        acct.private_worker = true;
    }
    acct.job.set_waker(waker.clone());
    *acct.event_waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(waker);
}

/// The same OS host name Electron uses (index.ts:10874), not a shell
/// environment variable which Finder-launched apps need not have.
pub(crate) fn account_computer_name() -> String {
    let mut name = locust_core::build_info::host_name().unwrap_or_else(|| "This computer".into());
    if name.as_bytes().get(name.len().saturating_sub(6)..)
        .is_some_and(|tail| tail.eq_ignore_ascii_case(b".local")) {
        name.truncate(name.len() - 6);
    }
    name
}

fn account_now(_s: &AccountPanelState) -> DateTime<Utc> {
    #[cfg(test)]
    if let Some(now) = _s.test_deps.as_ref().and_then(|deps| deps.now.as_ref()) {
        return now();
    }
    Utc::now()
}

fn owner(s: &State, profile: PathBuf) -> AccountOwner {
    let source = s.phone_anywhere_link.account_link_source(profile.clone());
    let expected = Arc::new(Mutex::new(None::<Identity>));
    let for_link = expected.clone();
    let live = source.clone();
    let event = Arc::new(Mutex::new(None::<(Option<Identity>, YourAccountStatus)>));
    let for_event = event.clone();
    let event_scope = expected.clone();
    let wake = s.settings_panel.account.event_waker.clone();
    #[cfg(test)]
    let deps = s.settings_panel.account.test_deps.as_ref().expect("stand-in account owner");
    #[cfg(test)]
    let (secrets, remote, running, now) = (deps.secrets.clone(), Some(deps.remote.clone()), deps.running.clone(), deps.now.clone());
    #[cfg(not(test))]
    let (secrets, remote, running, now) = (
        locust_core::own_models::secrets(),
        None::<Arc<dyn Fn(&AccountLink) -> Arc<dyn SyncAccountRemote> + Send + Sync>>,
        Arc::new(|| locust_core::engine_api::api().running_now()) as Arc<dyn Fn() -> Result<Vec<String>, String> + Send + Sync>,
        None::<Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>>,
    );
    let staged_restore = Arc::new(AtomicBool::new(false));
    let retired = Arc::new(AtomicBool::new(false));
    let receipt = staged_restore.clone();
    let cancelled = retired.clone();
    let from_profile = profile.clone();
    let refresh_link = source.clone();
    let scope_for_restore = expected.clone();
    let running_for_restore = running.clone();
    let time_for_restore = now.clone();
    let restore = Arc::new(move |folder: &std::path::Path| {
        let current = || {
            let scope = scope_for_restore.lock().unwrap_or_else(|e| e.into_inner()).clone();
            !cancelled.load(Ordering::Acquire)
                && scope.as_ref().zip(refresh_link().as_ref()).is_some_and(|(scope, link)| scope.0 == link.room && scope.1 == link.user)
                && !cancelled.load(Ordering::Acquire)
        };
        if !current() { return Err("Sign in with GitHub first, under Use from anywhere.".into()); }
        // Recheck after the fresh engine read: a held worker cannot stage a
        // restore for a phone identity which has since been retired.
        let live = running_for_restore();
        if !current() { return Err("Sign in with GitHub first, under Use from anywhere.".into()); }
        let at = time_for_restore.as_ref().map_or_else(Utc::now, |now| now());
        crate::backup_section::request_restore_for_relaunch(folder, &from_profile, live, at)?;
        receipt.store(true, Ordering::Release);
        Ok(())
    });
    let host = Arc::new(YourAccount::new(YourAccountOptions {
        profile: profile.clone(),
        // The exact request's room/user is captured on press. A sign-out or
        // a new room while this worker waits never redirects a write.
        link: Arc::new(move || {
            let identity = for_link.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
            live().filter(|link| link.room == identity.0 && link.user == identity.1)
        }),
        secrets,
        computer: Arc::new(account_computer_name),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        busy: Arc::new(move || running().map_or(true, |runs| !runs.is_empty())),
        remote,
        now,
        quiet_ms: None,
        copies_fresh_ms: if cfg!(test) { Some(0) } else { None },
        ask_for_ms: None,
        changed: Some(Arc::new(move |status| {
            let identity = event_scope.lock().unwrap_or_else(|e| e.into_inner()).clone();
            *for_event.lock().unwrap_or_else(|e| e.into_inner()) = Some((identity, status));
            if let Some(waker) = wake.lock().unwrap_or_else(|e| e.into_inner()).as_ref() { waker(); }
        })),
        restore: Some(restore),
    }));
    AccountOwner { profile, host, source, expected, event, staged_restore, retired }
}

pub(crate) fn read(s: &mut State) {
    reset_confirmations(s);
    // What an earlier visit was refused says nothing about this one.
    s.settings_panel.account.failure = None;
    s.settings_panel.account.refresh = true;
    s.settings_panel.account.visible_failure = true;
}

/// Electron keeps the drawn status, clears the typed code and draws the receipt's computer on success.
fn brought(answer: BringHereResult, bringing: &mut Option<String>) -> Result<(Option<YourAccountStatus>, Option<String>), String> {
    match answer {
        BringHereResult::Ok { computer } => {
            *bringing = Some(computer);
            Ok((None, None))
        }
        BringHereResult::Err { reason } => Err(reason),
    }
}

fn start_work(acct: &mut AccountPanelState, scope: Option<Identity>, work: Work) {
    let Some(owner) = acct.owner.as_ref() else { return };
    let host = owner.host.clone();
    let source = owner.source.clone();
    let expected = owner.expected.clone();
    let event = owner.event.clone();
    let staged_restore = owner.staged_restore.clone();
    staged_restore.store(false, Ordering::Release);
    // The worker owns exactly this identity until its answer. Do not replace
    // the token or retarget work by following the Settings page.
    *event.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let kind = match &work {
        Work::Start => Work::Start,
        Work::Read { visible_failure } => Work::Read { visible_failure: *visible_failure },
        Work::SyncDue => Work::SyncDue,
        Work::CheckAsk => Work::CheckAsk,
        Work::Action(_) => Work::Action(AccountAction::Sync), // only role, never input data
    };
    // YourAccountSettings.tsx:49 and :75: a read that breaks says so, never "That did not finish."
    let broke = if matches!(kind, Work::Start | Work::Read { .. }) { READ_FAILED } else { CHANGE_FAILED };
    acct.running = Some(kind);
    acct.job.request((scope, work), move |(scope, work)| {
        *expected.lock().unwrap_or_else(|e| e.into_inner()) = scope.clone();
        let mut bringing = None;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match work {
            Work::Start => host.start().map(|status| (Some(status), None)),
            Work::Read { .. } => host.status_checked().map(|status| (Some(status), None)),
            Work::SyncDue => host.sync_if_due().map(|status| (Some(status), None)),
            Work::CheckAsk => {
                host.check_saved_readable()?;
                Ok((Some(host.check_ask()), None))
            },
            Work::Action(action) => {
                // Re-check on this worker before any mutation, including
                // turnOff/ignore which otherwise do not need a relay read.
                if !scope.as_ref().zip(source().as_ref()).is_some_and(|(target, link)| {
                    target.0 == link.room && target.1 == link.user
                }) {
                    return Err("Sign in with GitHub first, under Use from anywhere.".into());
                }
                // A damaged or unreadable saved key is unknown, not a fresh account.
                host.check_saved_readable()?;
                match action {
                    AccountAction::TurnOn => { let answer = host.turn_on(); Ok((Some(answer.status), answer.code)) }
                    AccountAction::TurnOff => Ok((Some(host.turn_off()), None)),
                    AccountAction::Sync => Ok((Some(host.sync_now()), None)),
                    AccountAction::Delete => Ok((Some(host.delete_copy()), None)),
                    AccountAction::StopAsk => Ok((Some(host.stop_asking()), None)),
                    AccountAction::Approve { room, match_code } => Ok((Some(host.approve(&room, &match_code)), None)),
                    AccountAction::Ignore(room) => Ok((Some(host.ignore(&room)), None)),
                    AccountAction::Ask => Ok((Some(host.ask()), None)),
                    AccountAction::Bring(code) => brought(host.bring_here(&code), &mut bringing),
                    AccountAction::BringApproved(code) => brought(host.bring_approved(&code), &mut bringing),
                }
            }
        })).unwrap_or_else(|_| {
            host.clear_failed_work();
            Err(broke.into())
        });
        Answer { scope, result, bringing, staged_restore: staged_restore.swap(false, Ordering::AcqRel) }
    });
}

fn start_action(s: &mut State, action: AccountAction) {
    if !crate::pages::is(s, crate::pages::Page::Settings)
        || crate::settings_panel::shown_page(s) != Some(crate::settings_pages::SettingsPageId::App) { return; }
    let acct = &mut s.settings_panel.account;
    if acct.busy() || acct.stopped || acct.status.signed_in.is_none() { return; }
    if acct.owner.is_none() {
        acct.failure = Some(CHANGE_FAILED.into());
        return;
    }
    // The painted route is not authority to restore a changed account or
    // start another ask from a stale frame.
    if matches!(action, AccountAction::Bring(_) | AccountAction::BringApproved(_) | AccountAction::Ask)
        && (acct.status.sync == AccountSyncState::On || acct.status.elsewhere.is_none() || acct.bringing.is_some()) {
        return;
    }
    if matches!(action, AccountAction::Ask) && acct.status.asking.is_some() { return; }
    if matches!(action, AccountAction::StopAsk) && acct.status.asking.is_none() { return; }
    let Some(scope @ Some(_)) = acct.scope.clone() else { return };
    acct.failure = None;
    acct.arms.clear();
    if acct.running.is_some() {
        // A status read or automatic push may already own the serial worker.
        // Keep this user's one action, never silently refuse a first press.
        acct.queued = Some((scope, action));
    } else {
        start_work(acct, scope, Work::Action(action));
    }
}

fn land(acct: &mut AccountPanelState, signed_out: bool, status: Option<YourAccountStatus>, code: Option<String>) {
    // Shown once and made once: kept whatever the status beside it says.
    if let Some(code) = code { acct.code = Some(code); }
    // A worker can lose its scoped phone link before the phone's own receipt reaches the window. Only that receipt can
    // establish a definite new signed-out scope.
    if let Some(status) = status && (signed_out || status.signed_in.is_some()) {
        acct.status = status;
        if acct.failure.as_deref() == Some(READ_FAILED) { acct.failure = None; }
    }
}

pub(crate) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if s.demo || s.settings_panel.account.stopped { return false; }
    #[cfg(test)]
    if s.settings_panel.account.test_deps.is_none() { return false; }
    #[cfg(not(test))]
    if crate::HEADLESS.load(std::sync::atomic::Ordering::Relaxed) { return false; }
    let profile = s.data.as_ref().map(|store| store.root().to_path_buf());
    let settled = s.phone_anywhere_link.account_scope(profile.as_deref(), s.phone_anywhere.as_ref());
    let scope_known = settled.is_some();
    let visible = tx.shown() && crate::pages::is(s, crate::pages::Page::Settings)
        && crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::App);
    let mut changed = false;
    // Do not create an account owner until Phone's saved link is read.
    if s.settings_panel.account.owner.as_ref().is_some_and(|o| Some(&o.profile) != profile.as_ref()) {
        dispose(s);
        s.settings_panel.account.stopped = false;
        s.settings_panel.account.scope = None;
        s.settings_panel.account.status = YourAccountStatus::default();
        changed = true;
    }
    if s.settings_panel.account.owner.is_none() {
        if settled.is_none() { return changed; }
        let Some(profile) = profile else { return changed };
        let made = owner(s, profile);
        let acct = &mut s.settings_panel.account;
        acct.owner = Some(made);
        acct.start = true;
    }
    let acct = &mut s.settings_panel.account;
    if let Some(next) = settled {
        if acct.scope.as_ref() != Some(&next) {
            // A definite different identity may not inherit old code, asks,
            // draft, or confirmation. Unknown phone state does not clear it.
            acct.scope = Some(next);
            acct.status = YourAccountStatus::default();
            acct.code = None;
            acct.recovery_input.replace_text(String::new());
            acct.bringing = None;
            acct.arms.clear();
            acct.failure = None;
            acct.queued = None;
            acct.look_at = None;
            acct.watch_at = None;
            acct.ask_at = None;
            acct.start = true;
            changed = true;
        }
    }
    if let Some((scope, status)) = acct.owner.as_ref().and_then(|o| o.event.lock().unwrap_or_else(|e| e.into_inner()).take()) {
        if acct.scope.as_ref() == Some(&scope) { acct.status = status; changed = true; }
    }
    if acct.running.is_some() && !acct.job.is_pending() {
        let kind = acct.running.take().unwrap();
        if let Some(answer) = acct.job.take() {
            if answer.staged_restore {
                // A typed successful staging receipt, not a status string,
                // owns the restart. Moving pages cannot cancel a committed
                // restore. Give its ready note Electron's 600ms to show.
                acct.restart_at = Some(now + RESTART_DELAY);
                acct.queued = None;
            }
            if acct.scope.as_ref() == Some(&answer.scope) {
                if answer.staged_restore && let Some(computer) = answer.bringing {
                    acct.bringing = Some(computer);
                    acct.recovery_input.replace_text(String::new());
                }
                match answer.result {
                    Ok((status, code)) => {
                        land(acct, answer.scope.is_none(), status, code);
                    }
                    Err(why) => {
                        if answer.staged_restore {
                            // A stage already committed even if later work
                            // faulted. Never claim that nothing changed.
                            acct.status.message = Some("Restarting to restore…".into());
                            acct.status.good = Some(true);
                        } else if kind.user_action() || matches!(kind, Work::Start | Work::Read { visible_failure: true }) {
                            acct.failure = Some(why);
                        }
                        if kind.user_action() || matches!(kind, Work::SyncDue) {
                            acct.status.syncing = false;
                        }
                    }
                }
            }
        } else if kind.user_action() {
            acct.failure = Some(CHANGE_FAILED.into());
        }
        changed = true;
    }
    if let Some(at) = acct.restart_at {
        if now >= at {
            acct.restart_at = None;
            acct.restart_requested = true;
            crate::backup_section::relaunch_for_restore(s);
            return true;
        }
        tx.wake_after(Duration::from_secs_f64(at - now));
        return changed;
    }
    if acct.restart_requested { return changed; }
    let Some(scope) = acct.scope.clone() else { return changed };
    // Only the mounted signed-in card has the renderer's five-second read.
    if visible && scope.is_some() {
        let due = *acct.look_at.get_or_insert(now + ACCOUNT_LOOK_EVERY);
        if now >= due { acct.refresh = true; acct.look_at = Some(now + ACCOUNT_LOOK_EVERY); }
        tx.wake_after(Duration::from_secs_f64((acct.look_at.unwrap() - now).max(0.0)));
    } else { acct.look_at = None; }
    let on = scope.is_some() && acct.status.sync == AccountSyncState::On;
    if on {
        let due = *acct.watch_at.get_or_insert(now + locust_core::your_account::ACCOUNT_LOOK_MS as f64 / 1000.0);
        if now >= due {
            acct.owner.as_ref().unwrap().host.touched();
            acct.watch_at = Some(now + locust_core::your_account::ACCOUNT_LOOK_MS as f64 / 1000.0);
        }
        tx.wake_after(Duration::from_secs_f64((acct.watch_at.unwrap() - now).max(0.0)));
    } else { acct.watch_at = None; }
    // The ask has its own five-second lifetime, independent of whether
    // Settings remains open (your-account.ts:395). A held worker or unknown
    // phone receipt does not create an immediate repeating wake.
    if acct.status.asking.is_some() && scope.is_some() {
        let period = locust_core::your_account::ASK_EVERY_MS as f64 / 1000.0;
        let at = *acct.ask_at.get_or_insert(now + period);
        if at > now { tx.wake_after(Duration::from_secs_f64(at - now)); }
    } else { acct.ask_at = None; }
    if acct.running.is_some() { return changed; }
    if let Some((target, action)) = acct.queued.take() {
        if target == scope { start_work(acct, target, Work::Action(action)); }
        return true;
    }
    if std::mem::take(&mut acct.start) {
        acct.refresh = false;
        acct.visible_failure = false;
        start_work(acct, scope.clone(), Work::Start);
        return true;
    }
    if scope_known && acct.ask_at.is_some_and(|at| at <= now) {
        acct.ask_at = Some(now + locust_core::your_account::ASK_EVERY_MS as f64 / 1000.0);
        start_work(acct, scope.clone(), Work::CheckAsk);
        return true;
    }
    if on && let Some(due) = acct.owner.as_ref().unwrap().host.sync_due_at() {
        let wall = account_now(acct).timestamp_millis().max(0) as u64;
        if due <= wall { start_work(acct, scope.clone(), Work::SyncDue); return true; }
        tx.wake_after(Duration::from_millis(due - wall));
    }
    if std::mem::take(&mut acct.refresh) {
        let visible_failure = std::mem::take(&mut acct.visible_failure);
        start_work(acct, scope, Work::Read { visible_failure });
        return true;
    }
    changed
}

#[cfg(test)]
pub(crate) fn test_arm_time(s: &mut State, millis: u64) {
    s.settings_panel.account.arms.milliseconds = millis;
}
#[cfg(test)]
pub(crate) fn test_idle(s: &State) -> bool {
    s.settings_panel.account.running.is_none() && s.settings_panel.account.queued.is_none()
}

#[cfg(test)]
pub(crate) fn test_host(s: &State) -> Arc<YourAccount> {
    s.settings_panel.account.owner.as_ref().unwrap().host.clone()
}

pub(crate) fn dispose(s: &mut State) {
    let acct = &mut s.settings_panel.account;
    acct.stopped = true;
    if let Some(owner) = acct.owner.take() {
        owner.retired.store(true, Ordering::Release);
        owner.host.stop();
    }
    acct.job.cancel();
    acct.running = None;
    acct.queued = None;
    acct.ask_at = None;
    acct.restart_at = None;
    acct.restart_requested = false;
    acct.code = None;
    acct.recovery_input.replace_text(String::new());
}

pub(super) fn reset_confirmations(s: &mut State) {
    s.settings_panel.account.arms.clear();
}

/// Formats byte sizes as Electron's `YourAccountSettings.tsx` `sizeOf`: KB, MB (1 decimal), GB (2 decimals).
pub(crate) fn size_of(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * 1024 * 1024;
    if bytes < MIB {
        let kb = ((bytes as f64) / 1024.0).round() as u64;
        format!("{} KB", kb.max(1))
    } else if bytes < GIB {
        format!("{:.1} MB", (bytes as f64) / (MIB as f64))
    } else {
        format!("{:.2} GB", (bytes as f64) / (GIB as f64))
    }
}

/// Formats an ISO-8601 timestamp relative to `now_ms`, matching Electron's `agoOf`.
pub(crate) fn ago_of(at: &str, now_ms: i64) -> String {
    let Ok(parsed) = DateTime::parse_from_rfc3339(at) else {
        return "just now".into();
    };
    let diff_ms = (now_ms - parsed.timestamp_millis()).max(0);
    let seconds = ((diff_ms as f64) / 1000.0).round() as u64;
    if seconds < 60 {
        "just now".into()
    } else if seconds < 3600 {
        format!("{} min ago", ((seconds as f64) / 60.0).round() as u64)
    } else if seconds < 86_400 {
        format!("{} h ago", ((seconds as f64) / 3600.0).round() as u64)
    } else {
        // The person's own day, not Greenwich's.
        parsed.with_timezone(&chrono::Local).format("%b %-d").to_string()
    }
}

fn toggle_sync(s: &mut State) {
    let on = s.settings_panel.account.status.sync == AccountSyncState::On;
    start_action(s, if on { AccountAction::TurnOff } else { AccountAction::TurnOn });
}

fn sync_now(s: &mut State) {
    if s.settings_panel.account.status.syncing { return; }
    start_action(s, AccountAction::Sync);
}

fn delete_copy(s: &mut State) { start_action(s, AccountAction::Delete); }
fn bring_here(s: &mut State) {
    let typed = s.settings_panel.account.recovery_input.text.clone();
    if typed.encode_utf16().count() > 200 {
        s.settings_panel.account.failure = Some("That was refused.".into());
        return;
    }
    if typed.trim().encode_utf16().count() >= 10 { start_action(s, AccountAction::Bring(typed)); }
}
fn bring_approved(s: &mut State, code: String) { start_action(s, AccountAction::BringApproved(code)); }
fn ask_computer(s: &mut State) { start_action(s, AccountAction::Ask); }
fn stop_asking(s: &mut State) { start_action(s, AccountAction::StopAsk); }
fn approve_ask(s: &mut State, room: String, match_code: String) {
    start_action(s, AccountAction::Approve { room, match_code });
}
fn ignore_ask(s: &mut State, room: String) {
    if s.settings_panel.account.busy() { return; }
    s.settings_panel.account.arms.forget_approval(&room);
    start_action(s, AccountAction::Ignore(room));
}

/// The account status is a note paragraph, not the zero-margin lede.
fn account_paragraph(content: El) -> El {
    // shell.css:13050 resets the lede only; the <p> note retains a 1em block margin at 12px (25730–25736).
    col().w_full().py(12.0).child(content)
}

fn code_text(words: &str, key: impl Into<String>, l: &crate::look::controls::Look) -> El {
    // shell.css:25424: user-select: all. A gesture on part of the code always selects that
    // code, not the surrounding receipt or another room's code.
    let key = key.into();
    text(words.to_owned()).key(key.clone()).font(TextStyle { size: crate::look::type_::ACCOUNT_RECEIPT_CODE_PX, line_height: crate::look::type_::ACCOUNT_RECEIPT_CODE_PX * 1.55, tracking: crate::look::type_::ACCOUNT_RECEIPT_CODE_PX * 0.06, ..l.ty.mono })
        .py(l.t.px("space-2")).color(l.c("text-primary")).wrap_anywhere().selectable(true)
        .on_drag_any(move |drag, tx| {
            if !drag.cancelled() {
                tx.select_all_text(key.clone());
            }
        })
}

fn boxed_button(label: &str, l: &crate::look::controls::Look) -> El {
    crate::phone_section::phone_boxed(l, label, false)
}

pub(crate) fn section(s: &State, p: &Palette) -> El {
    let now_ms = Utc::now().timestamp_millis();
    section_at(s, p, now_ms)
}

pub(crate) fn section_at(s: &State, p: &Palette, now_ms: i64) -> El {
    let l = crate::look::controls::Look::of(p);
    let acct = &s.settings_panel.account;
    let status = &acct.status;
    let busy = acct.busy();

    // Direct box heading, not the 500-weight heading nested inside a setting line.
    // Electron shell.css:25713–25719.
    let mut root = col().key("your-account-section").w_full()
        .child(col().pb(l.t.px("space-2")).child(
            text(HEADING).key("account-heading").role("heading").level(2)
                .font(TextStyle { weight: 600.0, line_height: l.ty.body.size * 1.55, ..l.ty.body })
                .color(l.c("text-primary")),
        ));

    let Some(signed_in) = &status.signed_in else {
        root = root.child(
            col().w_full().min_h(24.0).gap(1.0)
                .child(note(&l, "Sign in once, and your teammates, routines, memories and conversations follow you to any computer where you sign in."))
                .child(account_paragraph(note(&l, "It is your GitHub sign-in. Turn on From anywhere under Your phone, then press Sign in with GitHub there. Locust works fully without one."))),
        );
        return settings_box(&l, "your-account-settings-box", append_footer(root, acct, &l));
    };

    let on = status.sync == AccountSyncState::On;
    let status_words = if on {
        let sync_part = if status.syncing {
            "Syncing now.".to_owned()
        } else if let Some(last) = &status.last_synced {
            format!(
                "Last synced {}: {} files, {}.",
                ago_of(&last.at, now_ms),
                last.files,
                size_of(last.bytes as u64)
            )
        } else {
            "Not synced yet.".to_owned()
        };
        let storage_part = status.storage.map_or_else(String::new, |st| {
            format!(" Using {} of {}.", size_of(st.used), size_of(st.quota))
        });
        format!("{sync_part}{storage_part}")
    } else if status.has_key {
        SYNC_OFF.to_owned()
    } else {
        "Each file is sealed on this computer before it leaves, with a key only your computers hold, so the relay cannot read it. Agent sign-ins and keys are never sent.".to_owned()
    };

    let switch = crate::look::controls::switch(&l, on, SWITCH_LABEL, busy)
        .key("account-switch")
        .on_press(toggle_sync);

    root = root.child(setting_row(
        "account-sync-line",
        col().grow(1.0).shrink().min_w(0.0).gap(1.0)
            .child(note(&l, format!(
                "Signed in with GitHub as {}. Keep a copy of this Locust on Locust’s relay.",
                signed_in.login,
            )))
            .child(account_paragraph(note(&l, status_words).key("account-sync-note"))),
        switch,
    ));

    if let Some(code) = &acct.code {
        root = root.child(
            row()
                .key("account-recovery-alert")
                .role("alert")
                .w_full()
                .gap(24.0)
                .min_h(24.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .gap(1.0)
                        .child(
                            note(&l, "Write down your recovery code. It is shown only now."),
                        )
                        .child(
                            code_text(code, "account-recovery-code", &l),
                        )
                        .child(
                            note(&l, "A new computer opens your copy with this code, or with an OK from a computer already signed in. Lose every computer and this code, and the copy cannot be opened by anyone, Locust included."),
                        ),
                )
                .child(
                    boxed_button("I wrote it down", &l)
                        .key("account-code-dismiss")
                        .on_press(|s: &mut State| {
                            s.settings_panel.account.code = None;
                        }),
                ),
        );
    }

    if !on && let Some(elsewhere) = &status.elsewhere {
        let input_disabled = busy || acct.bringing.is_some();
        let who = if elsewhere.computers == 1 {
            "Another computer keeps".to_owned()
        } else {
            format!("{} other computers keep", elsewhere.computers)
        };
        root = root.child(
            row()
                .key("account-bring-code")
                .w_full()
                .gap(24.0)
                .min_h(24.0)
                .items_end()
                .child(
                    col()
                        .grow(1.0)
                        .gap(1.0)
                        .child(
                            note(&l, format!(
                                "{who} a copy of your Locust, last changed {}. Bring it here with your recovery code.",
                                ago_of(&elsewhere.at, now_ms)
                            )),
                        )
                        .child(
                            note(&l, "Locust restarts once. What it replaces on this computer is moved aside first, not deleted."),
                        )
                        .child(
                            col().pt(l.t.px("space-2")).child({
                                let field = text_input(&acct.recovery_input, l.ty.control.mono())
                                    .key("account-code-input").label("Recovery code")
                                    .single_line().spellcheck(false)
                                    .w_full().max_w(560.0).h(34.0).px(11.0)
                                    .radius(l.t.px("radius-button")).border(1.0, l.c("border-card"))
                                    .fill(l.c("bg-raised")).color(l.c("text-primary"))
                                    .placeholder("XXXXX-XXXXX-…", p.muted)
                                    .disabled(input_disabled);
                                // Rune grants focus to an edit binding even with focusable(false).
                                if input_disabled { field } else {
                                    field.on_edit(|s: &mut State| &mut s.settings_panel.account.recovery_input)
                                    .on_input_paste(|s: &mut State, clipboard, _| {
                                        // Chromium's plain input flattens a pasted CR/LF to spaces,
                                        // discarding trailing line breaks. Rune's default strips them.
                                        if s.settings_panel.account.busy() || s.settings_panel.account.bringing.is_some() {
                                            return true;
                                        }
                                        let pasted = clipboard.text();
                                        if !pasted.contains(['\r', '\n']) {
                                            return false;
                                        }
                                        let one_line = pasted.trim_end_matches(['\r', '\n'])
                                            .replace("\r\n", "\n").replace(['\r', '\n'], " ");
                                        s.settings_panel.account.recovery_input.paste(&one_line);
                                        true
                                    })
                                    .on_input_change(|s: &mut State, _| {
                                        armed::drop_disabled_bring(s);
                                    })
                                }
                            }),
                        ),
                )
                .child(
                    armed::button(s, &l, armed::Action::Bring, "account-bring-button",
                        "Bring it here", "Bring your Locust here".to_owned(), "Restart and bring it", bring_here),
                ),
        );

        if acct.bringing.is_none() {
            let ask_row = if let Some(asking) = &status.asking {
                row()
                    .key("account-asking")
                    .w_full()
                    .gap(24.0)
                    .min_h(24.0)
                    .items_end()
                    .child(
                        col()
                            .grow(1.0)
                            .gap(1.0)
                            .child(
                                note(&l, "Asking. On your other computer, open Settings \u{203a} General \u{203a} Your account, and approve there only if it shows this code:"),
                            )
                            .child(
                                code_text(&asking.match_code, "account-asking-match", &l),
                            )
                            .child(
                                note(&l, if asking.approvals.is_empty() {
                                    "If the codes differ, choose Not mine there. Once it is approved, that computer shows one more code to compare here."
                                } else {
                                    "Approved. Bring your Locust in only if your other computer shows this second code too. If it shows none, its Locust is older: use your recovery code instead."
                                }),
                            )
                            .children(asking.approvals.iter().map(|code| approval_row(s, &l, code))),
                    )
                    .child(
                        crate::phone_section::phone_boxed(&l, "Stop asking", busy)
                            .key("account-stop-asking")
                            .on_press(stop_asking),
                    )
            } else {
                row()
                    .key("account-ask-offer")
                    .w_full()
                    .gap(24.0)
                    .min_h(24.0)
                    .items_end()
                    .child(
                        col().grow(1.0).child(
                            note(&l, "No code to hand? Ask the computer that has your Locust, and approve this one there."),
                        ),
                    )
                    .child(
                        crate::phone_section::phone_boxed(&l, "Ask that computer", busy)
                            .key("account-ask-button")
                            .help("Ask the computer that has your Locust.")
                            .on_press(ask_computer),
                    )
            };
            root = root.child(ask_row);
        }
    }

    if let Some(computer) = &acct.bringing {
        root = root.child(
            note(&l, format!("Your Locust from {computer} is ready. Restarting to bring it in…"))
                .key("account-bringing").role("status").color(l.c("green-text")),
        );
    }

    if on || status.has_key {
        // YourAccountSettings.tsx:148 and shell.css:25331: actions wrap,
        // keeping both controls reachable as the measure decreases.
        let mut acts = row().key("account-acts").w_full().gap(4.0).min_h(24.0).center_y().flex_wrap();
        if on {
            acts = acts.child(
                crate::phone_section::phone_boxed(&l, "Sync now", busy || status.syncing)
                    .key("account-sync-now")
                    .on_press(sync_now),
            );
        }
        acts = acts.child(armed::button(s, &l, armed::Action::Delete, "account-delete-copy",
            "Delete my copy", "Delete my copy on Locust’s relay".to_owned(), "Delete it", delete_copy));
        root = root.child(acts);
    }

    for one in &status.approved {
        root = root.child(
            col().key(format!("account-approved-{}", one.code)).w_full().gap(1.0)
                .mt(l.t.px("space-3")).pt(l.t.px("space-3"))
                .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
                .child(note(&l, format!("{} is approved. On it, choose Bring it in only beside this code:", one.name)))
                .child(code_text(&one.code, format!("account-approved-code-{}", one.code), &l)),
        );
    }

    for ask in &status.asks {
        let room_approve = ask.room.clone();
        let match_approve = ask.match_code.clone();
        let room_ignore = ask.room.clone();
        root = root.child(
            row()
                .key(format!("account-ask-{}", ask.room))
                .role("alert")
                .w_full()
                .gap(24.0)
                .min_h(24.0)
                // shell.css:25336: both margin AND padding separate this ask.
                .mt(l.t.px("space-3")).pt(l.t.px("space-3"))
                .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
                .items_end()
                .child(
                    col()
                        .grow(1.0)
                        .gap(1.0)
                        .child(
                            note(&l, format!("{} asks for your Locust. Approve only if its screen shows this code:", ask.name)),
                        )
                        .child(
                            code_text(&ask.match_code, format!("account-approval-match-{}", ask.room), &l),
                        )
                        .child(
                            note(&l, "Approving hands that computer the key to your copy, sealed so only it can open it. If the codes differ, or it is not your computer, choose Not mine."),
                        ),
                )
                .child(
                    row().key(format!("account-ask-actions-{}", ask.room))
                        .gap(4.0).flex_wrap()
                        .child(
                            armed::button(s, &l, armed::Action::Approve {
                                room: ask.room.clone(), match_code: ask.match_code.clone(),
                            }, format!("account-approve-{}", ask.room), "Approve",
                                format!("Approve {}", ask.name), "Approve it",
                                move |s: &mut State| approve_ask(s, room_approve.clone(), match_approve.clone())),
                        )
                        .child(
                            crate::phone_section::phone_boxed(&l, "Not mine", busy)
                                .key(format!("account-ignore-{}", ask.room))
                                .on_press(move |s: &mut State| {
                                    ignore_ask(s, room_ignore.clone());
                                }),
                        ),
                ),
        );
    }

    settings_box(&l, "your-account-settings-box", append_footer(root, acct, &l))
}

/// One approval that has come, with its code and its own Bring it in.
fn approval_row(s: &State, l: &crate::look::controls::Look, code: &str) -> El {
    let chosen = code.to_owned();
    row().key(format!("account-approval-{code}")).w_full().gap(24.0).min_h(24.0).center_y().flex_wrap()
        .child(code_text(code, format!("account-approval-code-{code}"), l))
        .child(armed::button(s, l, armed::Action::BringApproved { code: code.to_owned() },
            format!("account-bring-approved-{code}"), "Bring it in", format!("Bring in the Locust approved with code {code}"),
            "Restart and bring it", move |s: &mut State| bring_approved(s, chosen.clone())))
}

fn append_footer(mut root: El, acct: &AccountPanelState, l: &crate::look::controls::Look) -> El {
    let text_out = acct
        .failure
        .as_deref()
        .or(acct.status.message.as_deref());
    if let Some(msg) = text_out {
        root = root.child(
            note(l, msg).key("account-message")
                .color(l.c(if acct.failure.is_none() && acct.status.good == Some(true) { "green-text" } else { "amber-text" })),
        );
    }
    root
}

#[cfg(test)]
#[path = "your_account_settings_port_tests.rs"]
mod your_account_settings_port_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_pages::SettingsPageId;
    use chrono::Duration;
    use locust_core::profile_sync::{LastSync, SyncUsage};
    use locust_core::your_account::{
        AccountApproved, AccountAsk, AccountAsking, ElsewhereCopies, SignedInAccount,
    };
    use rune::{ElementInfo, Env, Runtime};

    fn settings_view(s: &State, _: &mut Cx<State>) -> El {
        crate::settings_panel::view(s, &Palette::new(true))
    }

    fn render(status: YourAccountStatus, code: Option<&str>) -> Vec<ElementInfo> {
        let mut s = State::default();
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(SettingsPageId::App);
        s.settings_panel.account.status = status;
        s.settings_panel.account.code = code.map(str::to_owned);
        let mut rt = Runtime::new(s, settings_view, (1200.0, 5000.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        rt.elements().into_iter().filter(|e| !e.exiting).collect()
    }

    fn all_text(els: &[ElementInfo]) -> String {
        els.iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn account_switch(els: &[ElementInfo]) -> Option<&ElementInfo> {
        els.iter()
            .find(|e| e.key.as_deref() == Some("account-switch") && e.role == "switch")
    }

    // YourAccountSettings.tsx:148, shell.css:25331. Actual narrow account
    // panel with both actions mounted, no recovery operation sent.
    #[test]
    fn job233_f_account_actions_wrap_in_the_narrow_panel() {
        let mut s=State::default();
        s.settings_panel.account.status=YourAccountStatus {
            signed_in: Some(SignedInAccount {login:"sample".into()}), sync:AccountSyncState::On,
            has_key:true, ..Default::default()
        };
        let mut rt=Box::new(Runtime::new(s, |s,_| section(s,&Palette::new(true)),
            (180.0,1200.0), Env::new(true,1.0)));
        rt.frame(0.0); rt.settle_all(); rt.frame(0.0);
        let els=rt.elements();
        let get=|key:&str|els.iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap().target;
        let sync=get("account-sync-now"); let delete=get("account-delete-copy"); let acts=get("account-acts");
        assert!(delete[1]>sync[1],"two actions stack instead of escaping the card");
        assert!(delete[0]+delete[2]<=acts[0]+acts[2]+0.1);
    }

    #[test]
    // case: signed out, the card says what an account does and where to sign in, with no switch
    fn signed_out_the_card_says_what_an_account_does_and_where_to_sign_in_with_no_switch() {
        let els = render(YourAccountStatus::default(), None);
        let said = all_text(&els);
        assert!(said.contains("follow you to any computer where you sign in"), "{said}");
        assert!(
            said.contains("Turn on From anywhere under Your phone, then press Sign in with GitHub there."),
            "{said}"
        );
        assert!(account_switch(&els).is_none());
        assert!(!said.contains("Delete my copy"));
    }

    #[test]
    // case: signed in and off, it says the relay cannot read the copy before anything is sent
    fn signed_in_and_off_it_says_the_relay_cannot_read_the_copy_before_anything_is_sent() {
        let els = render(
            YourAccountStatus {
                signed_in: Some(SignedInAccount { login: "colin".into() }),
                sync: AccountSyncState::Off,
                has_key: false,
                syncing: false,
                ..Default::default()
            },
            None,
        );
        let said = all_text(&els);
        assert!(said.contains("Signed in with GitHub as colin."), "{said}");
        assert!(
            said.contains("so the relay cannot read it. Agent sign-ins and keys are never sent."),
            "{said}"
        );
        let look = crate::look::controls::Look::new(true);
        let sw = account_switch(&els).expect("account switch");
        assert!(!crate::look::controls::switch_track_is_on(&els, sw, &look));
        assert!(!said.contains("Delete my copy"));
    }

    #[test]
    // case: on, it says when it last synced, how much, and the storage used, with Sync now and Delete my copy
    fn on_it_says_when_it_last_synced_how_much_and_the_storage_used_with_sync_now_and_delete_my_copy()
    {
        let at = (Utc::now() - Duration::minutes(4))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let els = render(
            YourAccountStatus {
                signed_in: Some(SignedInAccount { login: "colin".into() }),
                sync: AccountSyncState::On,
                has_key: true,
                syncing: false,
                last_synced: Some(LastSync {
                    at,
                    files: 214,
                    bytes: 31 * 1024 * 1024,
                }),
                storage: Some(SyncUsage {
                    used: 33 * 1024 * 1024,
                    quota: 1024 * 1024 * 1024,
                }),
                ..Default::default()
            },
            None,
        );
        let said = all_text(&els);
        assert!(
            said.contains("Last synced 4 min ago: 214 files, 31.0 MB. Using 33.0 MB of 1.00 GB."),
            "{said}"
        );
        let look = crate::look::controls::Look::new(true);
        assert!(crate::look::controls::switch_track_is_on(&els, account_switch(&els).unwrap(), &look));
        assert!(said.contains("Sync now"));
        assert!(said.contains("Delete my copy"));
    }

    #[test]
    // case: the recovery code is shown with what losing it costs, until it is put away
    fn the_recovery_code_is_shown_with_what_losing_it_costs_until_it_is_put_away() {
        let els = render(
            YourAccountStatus {
                signed_in: Some(SignedInAccount { login: "colin".into() }),
                sync: AccountSyncState::On,
                has_key: true,
                syncing: true,
                ..Default::default()
            },
            Some("ABCDE-FGHJK"),
        );
        let said = all_text(&els);
        assert!(said.contains("Write down your recovery code. It is shown only now."));
        assert!(said.contains("ABCDE-FGHJK"));
        assert!(said.contains("cannot be opened by anyone, Locust included"));
        assert!(said.contains("I wrote it down"));
        assert!(said.contains("Syncing now."));
    }

    #[test]
    // case: sizes and times read as a person says them
    fn sizes_and_times_read_as_a_person_says_them() {
        assert_eq!(size_of(300), "1 KB");
        assert_eq!(size_of(500 * 1024), "500 KB");
        assert_eq!(size_of(5 * 1024 * 1024), "5.0 MB");
        let now = DateTime::parse_from_rfc3339("2026-10-31T18:00:00Z")
            .unwrap()
            .timestamp_millis();
        assert_eq!(ago_of("2026-10-31T17:59:30Z", now), "just now");
        assert_eq!(ago_of("2026-10-31T15:00:00Z", now), "3 h ago");
    }

    #[test]
    // case: on a new computer it offers to bring the copy here with the code, and says what a restart does
    fn on_a_new_computer_it_offers_to_bring_the_copy_here_with_the_code_and_says_what_a_restart_does()
    {
        let at = (Utc::now() - Duration::hours(2))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let els = render(
            YourAccountStatus {
                signed_in: Some(SignedInAccount { login: "colin".into() }),
                sync: AccountSyncState::Off,
                has_key: false,
                syncing: false,
                elsewhere: Some(ElsewhereCopies {
                    computers: 1,
                    at: at.clone(),
                }),
                ..Default::default()
            },
            None,
        );
        let said = all_text(&els);
        assert!(
            said.contains("Another computer keeps a copy of your Locust, last changed 2 h ago. Bring it here with your recovery code."),
            "{said}"
        );
        assert!(said.contains("What it replaces on this computer is moved aside first, not deleted."));
        assert!(els.iter().any(|e| e.label.as_deref() == Some("Recovery code")));
        assert!(said.contains("Bring it here"));

        // Already syncing here, it is not offered.
        let syncing_els = render(
            YourAccountStatus {
                signed_in: Some(SignedInAccount { login: "colin".into() }),
                sync: AccountSyncState::On,
                has_key: true,
                syncing: false,
                elsewhere: Some(ElsewhereCopies { computers: 1, at }),
                ..Default::default()
            },
            None,
        );
        assert!(!all_text(&syncing_els).contains("Bring it here"));
    }

    #[test]
    // case: a new computer can ask the one that has your Locust, and shows the code to compare while it waits
    fn a_new_computer_can_ask_the_one_that_has_your_locust_and_shows_the_code_to_compare_while_it_waits()
    {
        let at = (Utc::now() - Duration::minutes(1))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let offer = render(
            YourAccountStatus {
                signed_in: Some(SignedInAccount { login: "colin".into() }),
                sync: AccountSyncState::Off,
                has_key: false,
                syncing: false,
                elsewhere: Some(ElsewhereCopies {
                    computers: 1,
                    at: at.clone(),
                }),
                ..Default::default()
            },
            None,
        );
        let offer_text = all_text(&offer);
        assert!(offer_text.contains(
            "No code to hand? Ask the computer that has your Locust, and approve this one there."
        ));
        assert!(offer_text.contains("Ask that computer"));

        let waiting = render(
            YourAccountStatus {
                signed_in: Some(SignedInAccount { login: "colin".into() }),
                sync: AccountSyncState::Off,
                has_key: false,
                syncing: false,
                elsewhere: Some(ElsewhereCopies {
                    computers: 1,
                    at: at.clone(),
                }),
                asking: Some(AccountAsking {
                    match_code: "ERDZ-QGKN".into(),
                    since: at.clone(),
                    approvals: Vec::new(),
                }),
                ..Default::default()
            },
            None,
        );
        let waiting_text = all_text(&waiting);
        assert!(waiting_text.contains("approve there only if it shows this code:"));
        assert!(waiting_text.contains("ERDZ-QGKN"));
        assert!(waiting_text.contains("Stop asking"));
        assert!(!waiting_text.contains("Ask that computer"));
        assert!(waiting_text.contains("that computer shows one more code to compare here"));
        assert!(!waiting_text.contains("Bring it in"));

        // An approval has come: it is brought in only when the person presses beside its own code.
        let approved = render(
            YourAccountStatus {
                signed_in: Some(SignedInAccount { login: "colin".into() }),
                elsewhere: Some(ElsewhereCopies { computers: 1, at: at.clone() }),
                asking: Some(AccountAsking {
                    match_code: "ERDZ-QGKN".into(),
                    since: at,
                    approvals: vec!["7QKM-20ZB".into()],
                }),
                ..Default::default()
            },
            None,
        );
        let approved_text = all_text(&approved);
        assert!(approved_text.contains("only if your other computer shows this second code too"));
        assert!(approved_text.contains("7QKM-20ZB"));
        assert!(approved.iter().any(|e| e.key.as_deref() == Some("account-bring-approved-7QKM-20ZB") && e.focusable));
    }

    #[test]
    fn a_computer_that_approved_shows_the_second_code_until_it_is_used() {
        let els = render(
            YourAccountStatus {
                signed_in: Some(SignedInAccount { login: "colin".into() }),
                sync: AccountSyncState::On,
                has_key: true,
                approved: vec![AccountApproved { name: "Colin's Mac".into(), code: "7QKM-20ZB".into() }],
                ..Default::default()
            },
            None,
        );
        let said = all_text(&els);
        assert!(said.contains("Colin's Mac is approved. On it, choose Bring it in only beside this code:"), "{said}");
        assert!(said.contains("7QKM-20ZB"));
    }

    #[test]
    fn the_one_time_code_is_kept_when_the_phone_link_drops_as_it_is_made() {
        let mut acct = AccountPanelState::default();
        acct.status.signed_in = Some(SignedInAccount { login: "colin".into() });
        super::land(&mut acct, false, Some(YourAccountStatus::default()), Some("ABCDE-FGHJK".into()));
        assert_eq!(acct.code.as_deref(), Some("ABCDE-FGHJK"));
        assert!(acct.status.signed_in.is_some(), "a lost link is not yet a sign-out");
        super::land(&mut acct, false, None, None);
        assert_eq!(acct.code.as_deref(), Some("ABCDE-FGHJK"));
    }

    #[test]
    fn an_old_sync_is_dated_by_the_persons_own_day() {
        use chrono::TimeZone;
        // Half past midnight and half past eleven at night: one of them is another day in UTC, west or east of it.
        let now = chrono::Local.with_ymd_and_hms(2026, 10, 20, 12, 0, 0).unwrap().timestamp_millis();
        for (hour, minute) in [(0, 30), (23, 30)] {
            let at = chrono::Local.with_ymd_and_hms(2026, 10, 12, hour, minute, 0).unwrap();
            assert_eq!(ago_of(&at.with_timezone(&Utc).to_rfc3339(), now), "Oct 12");
        }
    }

    #[test]
    // case: the computer that has your Locust shows each ask with its code, Approve (asked twice) and Not mine
    fn the_computer_that_has_your_locust_shows_each_ask_with_its_code_approve_asked_twice_and_not_mine()
    {
        let room = "R".repeat(22);
        let els = render(
            YourAccountStatus {
                signed_in: Some(SignedInAccount { login: "colin".into() }),
                sync: AccountSyncState::On,
                has_key: true,
                syncing: false,
                asks: vec![AccountAsk {
                    room: room.clone(),
                    name: "Colin's Mac".into(),
                    match_code: "ERDZ-QGKN".into(),
                }],
                ..Default::default()
            },
            None,
        );
        let said = all_text(&els);
        assert!(
            said.contains("Colin's Mac asks for your Locust. Approve only if its screen shows this code:"),
            "{said}"
        );
        assert!(said.contains("ERDZ-QGKN"));
        assert!(said.contains("If the codes differ, or it is not your computer, choose Not mine."));
        assert!(els.iter().any(|e| e.label.as_deref() == Some("Approve Colin's Mac")));
        assert!(said.contains("Not mine"));
        // Below Sync now and Delete my copy, set apart.
        let delete_el = els
            .iter()
            .find(|e| e.text.as_deref() == Some("Delete my copy"))
            .expect("Delete my copy");
        let ask_el = els
            .iter()
            .find(|e| e.key.as_deref() == Some(&format!("account-ask-{room}")))
            .expect("account-ask row");
        assert!(
            delete_el.rect[1] < ask_el.rect[1],
            "Delete my copy ({}) must appear above ask ({})",
            delete_el.rect[1],
            ask_el.rect[1]
        );
        let acts = els.iter().find(|e| e.key.as_deref() == Some("account-acts")).unwrap();
        assert!((ask_el.target[1] - acts.target[1] - acts.target[3] - 6.0).abs() < 0.1,
            "shell.css:25336 reserves six points above the ask’s rule, independent of its padding");
    }
}

#[cfg(test)]
#[path = "your_account_input_tests.rs"]
mod input_tests;
