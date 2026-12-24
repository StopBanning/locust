//! Settings › AI agents › "Let me start sessions on this computer from claude.ai" (Electron `RemoteControlSetting.tsx`):
//! the switch that owns Claude Code's Remote Control server, the line that says where it stands, and what Claude Code
//! printed, as it printed it. The process is `locust_core::remote_control`'s; the switch is turned off the window's
//! thread, since ending the server waits for it to close.

use super::*;
use locust_core::remote_control::{NEEDS_SIGN_IN, ONLY_THE_START, Phase, REMOTE_CONTROL_LABEL, RemoteControl, says};
use locust_core::remote_control::RemoteControlState;
use std::{path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicU8, Ordering}}};

#[derive(Clone)]
struct Service {
    control: RemoteControl,
    folder: Arc<Mutex<PathBuf>>,
    pending: Arc<AtomicU8>,
    answer: Arc<Mutex<Option<RemoteControlState>>>,
}

#[cfg(not(test))]
static SERVICE: Mutex<Option<Service>> = Mutex::new(None);

#[cfg(test)]
thread_local! {
    static TEST_SERVICE: std::cell::RefCell<Option<Service>> = const { std::cell::RefCell::new(None) };
}

fn held_service() -> Option<Service> {
    #[cfg(test)]
    { TEST_SERVICE.with(|slot| slot.borrow().clone()) }
    #[cfg(not(test))]
    { SERVICE.lock().unwrap_or_else(|e| e.into_inner()).clone() }
}

fn launch_folder(s: &State) -> PathBuf {
    // Electron main/index.ts:6265 and claude-remote-control.ts:88 pick the current workspace, not the teammate's folder.
    s.home.folder_path.as_deref().map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// This computer's server, in the folder on screen when it starts. Tests never run Claude Code: without a stand-in of
/// their own there is no switch.
fn service(s: &State) -> Option<Service> {
    #[cfg(test)]
    { let _ = s; held_service() }
    #[cfg(not(test))]
    {
    let mut held = SERVICE.lock().unwrap_or_else(|e| e.into_inner());
    if held.is_none() {
        let folder = Arc::new(Mutex::new(launch_folder(s)));
        let on_launch = folder.clone();
        let control = RemoteControl::new(Arc::new(locust_core::remote_control::RealLauncher { store: s.data.clone() }),
            Box::new(move || on_launch.lock().unwrap_or_else(|e| e.into_inner()).clone()));
        *held = Some(Service { control, folder, pending: Arc::new(AtomicU8::new(0)), answer: Arc::new(Mutex::new(None)) });
    }
    held.clone()
    }
}

#[cfg(test)]
pub(super) fn use_service(service: RemoteControl) {
    TEST_SERVICE.with(|slot| slot.replace(Some(Service {
        control: service, folder: Arc::new(Mutex::new(PathBuf::new())), pending: Arc::new(AtomicU8::new(0)), answer: Arc::new(Mutex::new(None)),
    })));
}

/// Locust is quitting: the server ends with it, waited for.
pub(super) fn dispose() {
    // Window tests share one process and quit their own windows; a stand-in one test installed is not another
    // test's to end. Quitting is the core's to test (remote_control_tests).
    if cfg!(test) {
        return;
    }
    let held = held_service();
    if let Some(service) = held {
        service.control.dispose();
    }
}

/// The RemoteControlSetting mounts on the AI agents page only (Screens.tsx:2337–2345).
/// Its read is asynchronous and single-flight, including when the launch holds the core's
/// state lock. Never acquire that lock from the window's poll.
pub(crate) struct ServerRead {
    due: Option<f64>,
    mount_wake: bool,
    job: Latest<RemoteControlState>,
    wake: Option<Waker>,
}

impl Default for ServerRead {
    fn default() -> Self {
        Self { due: None, mount_wake: false, job: Latest::default().own_workers(), wake: None }
    }
}

pub(super) fn set_waker(s: &mut State, wake: Waker) {
    s.remote_control_read.job.set_waker(wake.clone());
    s.remote_control_read.wake = Some(wake);
}

fn mounted(s: &State, tx: &Tx) -> bool {
    tx.shown()
        && crate::pages::is(s, crate::pages::Page::Settings)
        && crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::Runtimes)
        && s.settings_panel.agents.as_ref().is_some_and(|found|
            found.iter().any(|agent| agent.id == "claude" && agent.installed))
}

/// RemoteControlSetting.tsx:13–24: read on mount, then once a second, with no
/// overlapping reads. An answer from a card that has gone away never lands.
pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    const EVERY: f64 = 1.0;
    if !mounted(s, tx) {
        if s.remote_control_read.due.take().is_some() {
            s.remote_control_read.job.cancel();
        }
        s.remote_control_read.mount_wake = false;
        return false;
    }
    let Some(service) = service(s) else { return false };
    let finished = service.pending.compare_exchange(2, 0, Ordering::AcqRel, Ordering::Acquire).is_ok();
    let read = &mut s.remote_control_read;
    let first = read.due.is_none();
    let due = read.due.is_none_or(|due| now >= due - 1e-6);
    if due {
        let next = read.due.map_or(now + EVERY, |due| due + (1.0 + ((now - due) / EVERY).max(0.0).floor()) * EVERY);
        read.due = Some(next);
        tx.wake_after(Duration::from_secs_f64((next - now).max(0.0)));
    }
    // The toggle's completed answer has priority over an older status read.
    if finished {
        read.job.cancel();
    }
    let mut changed = finished;
    if first {
        // The initial switch is unavailable until this mount has its answer.
        changed |= s.remote_control.take().is_some();
    }
    let answer = if finished {
        let answer = service.answer.lock().unwrap_or_else(|e| e.into_inner()).take();
        // A toggle that completed after its card unmounted still affected the
        // server, but this new mount asks afresh (React's effect in :13–24).
        if first { None } else { answer }
    } else {
        read.job.take()
    };
    if let Some(answer) = answer {
        if s.remote_control.as_ref() != Some(&answer) {
            s.remote_control = Some(answer);
            changed = true;
        }
    }
    if (due || finished && s.remote_control.is_none()) && !read.job.is_pending() {
        read.job.request(service.control, |control| control.snapshot());
    }
    changed
}

pub(super) fn toggle(s: &mut State) {
    let Some(service) = service(s) else { return };
    let Some(state) = &s.remote_control else { return };
    if state.phase == Phase::Stopping || managed() {
        return;
    }
    start_request(service, launch_folder(s), !state.enabled, s.remote_control_read.wake.clone());
}

// RemoteControlSetting.tsx:26–31,73: the window refuses another press until this request returns.
fn start_request(service: Service, folder: PathBuf, on: bool, wake: Option<Waker>) -> bool {
    if service.pending.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_err() { return false; }
    *service.folder.lock().unwrap_or_else(|e| e.into_inner()) = folder;
    std::thread::spawn(move || {
        let answer = service.control.set_enabled(on);
        *service.answer.lock().unwrap_or_else(|e| e.into_inner()) = Some(answer);
        service.pending.store(2, Ordering::Release);
        if let Some(wake) = wake { wake(); }
    });
    true
}

/// Shell.css:12607–12620 and 25781–25798: no inner box or hover; split exact, selectable output into <pre>-like
/// scroll areas. Each is capped independently, not the union of stdout and stderr.
fn printed(l: &crate::look::controls::Look, words: &str, key: &str, role: &'static str) -> El {
    let font = l.ty.mono.lh(l.ty.mono.size * type_::LEADING);
    let (viewport, content) = if role == "alert" {
        (format!("{key}-scroll"), key.to_owned())
    } else {
        (key.to_owned(), format!("{key}-text"))
    };
    col().w_full().max_h(240.0).key(viewport).scroll(rune::ScrollSpec { stick_bottom: false })
        .child(text(words.to_owned()).key(content).font(font).color(l.c("text-secondary"))
            .w_full().wrap_anywhere().selectable(true).role(role))
}

/// RemoteControlSetting.tsx:66–74. The UI and its native toggle must agree about restrictions.
fn managed() -> bool {
    let policy = locust_core::org_policy::current();
    locust_core::org_policy::feature_refusal(Some(&policy), "phone")
        .or_else(|| locust_core::org_policy::unmetered_refusal(Some(&policy), "claude", None, "auto", false, false))
        .is_some()
}

pub(super) fn section(s: &State, p: &Palette) -> Option<El> {
    let state = s.remote_control.as_ref();
    let l = crate::look::controls::Look::of(p);
    let managed = managed();
    let pending = held_service().as_ref()
        .is_some_and(|service| service.pending.load(Ordering::Acquire) != 0);
    let lede = state.map_or_else(|| NEEDS_SIGN_IN.to_owned(), |state| format!("{} {NEEDS_SIGN_IN}", says(state)));
    let note_font = type_::LABEL.lh(12.0 * 1.42);
    let note = |words: &str| text(words.to_owned()).font(note_font).color(l.c("text-secondary"))
        // 58ch is the unrounded advance of zero, not its whole-point measured box.
        .max_w(58.0 * rune::text::advance("0", note_font)).shrink().wrap();
    let switch = crate::look::controls::switch(
        &l, !managed && state.is_some_and(|state| state.enabled), REMOTE_CONTROL_LABEL,
        managed || pending || state.is_none_or(|state| state.phase == Phase::Stopping),
    ).key("remote-control-switch").on_press(toggle);
    // Screens.tsx:2337–2345 is the first, titled section of the AI agents pane. The first section gets a box of its own
    // around its setting rows (shell.css:25876–25892), not the older nested raised box.
    let mut out = col().w_full().px(16.0).py(2.0).radius(crate::look::shape::REMOTE_CONTROL_CARD_SECTION_REMOTE_CONTROL).key("remote-control")
        .fill(l.c("text-primary").alpha(0.035)).border(0.5, l.c("text-primary").alpha(0.07))
        .child(row().key("remote-control-row").w_full().gap(l.t.px("space-6")).min_h(44.0).py(11.0).center_y()
            .child(col().grow(1.0).shrink().min_w(0.0).gap(1.0)
                .child(text(REMOTE_CONTROL_LABEL).font(type_::REPLY_LIST).color(l.c("text-primary")))
                .children(managed.then(|| note("Set by your organization").key("remote-control-managed")))
                // The base paragraph's bottom margin still applies: .lc-settingrow is not .lc-settingline.
                .child(note(&lede).mb(l.t.px("space-4"))
                    .key("remote-control-lede").role(if state.is_some() { "status" } else { "text" })))
            .child(switch));
    // Poll runs before the navigation press in a frame. The real card's
    // first layout must ask for a data frame even on an otherwise idle page.
    if s.remote_control_read.due.is_none() && !s.remote_control_read.mount_wake {
        out = out.on_layout_tx(|s: &mut State, _, tx| {
            if mounted(s, tx) && s.remote_control_read.due.is_none() && !s.remote_control_read.mount_wake {
                s.remote_control_read.mount_wake = true;
                tx.wake_after(Duration::ZERO);
            }
            tx.live_only();
        });
    }
    if let Some(state) = state
        && (!state.stdout.is_empty() || !state.stderr.is_empty() || state.error.is_some() || state.truncated)
    {
        let label = |words| text(words).font(l.ty.mono.lh(l.ty.mono.size * type_::LEADING)).color(l.c("text-muted"));
        let mut output = col().key("remote-control-output-row").w_full().min_h(44.0).py(11.0).gap(l.t.px("space-2"));
        if !state.stdout.is_empty() {
            output = output.child(label("Claude Code output").key("remote-control-output-label"))
                .child(printed(&l, &state.stdout, "remote-control-output", "text"));
        }
        if !state.stderr.is_empty() {
            output = output.child(label("Claude Code errors").key("remote-control-errors-label"))
                .child(printed(&l, &state.stderr, "remote-control-errors", "text"));
        }
        if let Some(problem) = &state.error {
            output = output.child(printed(&l, problem, "remote-control-problem", "alert"));
        }
        if state.truncated {
            output = output.child(text(ONLY_THE_START).font(type_::BODY.lh(13.0 * 1.42))
                .color(l.c("text-primary")).wrap());
        }
        out = out.child(el().key("remote-control-output-rule").w_full().h(1.0).fill(l.c("text-primary").alpha(0.08)))
            .child(output);
    }
    Some(out)
}

#[cfg(test)]
pub(super) fn found_claude(installed: bool) -> locust_core::agents::Found {
    use locust_core::agents::{Auth, Found, Probe};
    Found {
        id: "claude".into(), display_name: "Claude Code".into(), installed, version: None,
        auth: Auth::Unknown, ready: false, status: if installed { Probe::Unknown } else { Probe::Missing },
        unsupported_note: None, through_cli: false, checking: false,
    }
}

#[cfg(test)]
#[path = "remote_control_card_tests.rs"]
mod tests;

#[cfg(all(test, not(target_os = "macos")))]
#[path = "remote_control_setup_approval_tests.rs"]
mod remote_control_setup_approval_tests;

#[cfg(test)]
#[path = "remote_control_settings_parity_tests.rs"]
mod settings_parity_tests;
