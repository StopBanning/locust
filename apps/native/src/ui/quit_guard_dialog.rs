//! Quit guard modal and Startup settings (`main/quit-guard.ts`, `main/login-item.ts`, `main/keep-running.ts`).

use locust_core::keep_awake;
use locust_core::login_item::{LoginItem, LoginItemWhy};
use locust_core::quit_guard::{self, CLOSE_BUTTONS, CloseMoment};
use rune::{El, Tx, col, el, row, text};

use crate::look::controls::{Look, button, ghost_button, primary_button, switch, Tone};
use crate::{Palette, State, type_};

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    pub message: String,
    pub detail: String,
    pub confirmed: bool,
    pub kept_in_background: bool,
    pub quit_requested: bool,
    pub(crate) close_waiting: bool,
    pub(crate) close_read: rune::Latest<(bool, Result<(usize, Vec<String>), String>)>,
    #[cfg(any(test, target_os = "macos"))]
    pub(crate) tray: Option<crate::menu_bar::window::WindowTray>,
}

/// The turns running now, from the engine itself: a turn the door, Quick Ask or a routine started runs there too,
/// and a teammate's busy mark can lag. Each is named by its owner, as Electron's question names them.
fn live_runs_and_names(store: Option<locust_core::store::Store>, roster: Vec<(String, String)>)
    -> Result<(usize, Vec<String>), String>
{
    let running = locust_core::engine_api::api().quit_running_now()?;
    let mut names = Vec::new();
    for mission in &running {
        let owner = store.as_ref().and_then(|store| locust_core::people::owner_of(store, mission));
        let name = owner.and_then(|id| roster.iter().find(|(key, _)| key == &id).map(|(_, name)| name.clone()))
            .unwrap_or_else(|| "A teammate".into());
        if !names.contains(&name) { names.push(name); }
    }
    Ok((running.len(), names))
}

pub(super) fn poll_close(s: &mut State, tx: &mut Tx) -> bool {
    if s.quit_guard.close_read.is_pending() { return false; }
    let Some((window_only, answer)) = s.quit_guard.close_read.take() else {
        if s.quit_guard.close_waiting {
            s.quit_guard.close_waiting = false;
            show_close_refusal(s, "Locust's engine did not answer.".into());
            return true;
        }
        return false;
    };
    s.quit_guard.close_waiting = false;
    match answer {
        Ok((mut live, mut names)) => {
            // A send still on its way may have joined after the press.
            if live == 0 && s.flight.is_some() {
                names.push(s.teammates.get(s.selected).map(|t| t.name.clone()).unwrap_or_else(|| "A teammate".into()));
                live = 1;
            }
            close_with(s, tx, window_only, live, names);
        }
        Err(why) => {
            // An unavailable engine is not an idle one. Leave the window open
            // and show the refusal, rather than silently skipping the question.
            show_close_refusal(s, why);
        }
    }
    true
}

fn show_close_refusal(s: &mut State, why: String) {
    s.status = why.clone();
    s.status_tone = crate::StatusTone::Amber;
    s.quit_guard.message = why;
    s.quit_guard.detail = "Locust could not check whether a teammate is still working. The window will stay open unless you choose to quit anyway.".into();
    s.quit_guard.open = true;
}

/// Quit, asked first when somebody is working.
pub(super) fn request_close(s: &mut State, tx: &mut Tx) {
    close(s, tx, false);
}

/// The window's own close: the red button and Command-W. A Mac app stays in the Dock with no window
/// (Electron main/index.ts:11497-11499), so its routines, rooms and background runs go on; only a quit ends them.
pub(super) fn request_window_close(s: &mut State, tx: &mut Tx) {
    close(s, tx, true);
}

fn close(s: &mut State, tx: &mut Tx, window_only: bool) {
    // An updater/app quit already under way must not be held behind an
    // obsolete question. Cancel only the read; it has no side effects.
    if s.quit_guard.quit_requested || s.quit_guard.confirmed {
        s.quit_guard.close_read.cancel();
        s.quit_guard.close_waiting = false;
        s.quit_guard.open = false;
        close_with(s, tx, window_only, 0, Vec::new());
        return;
    }
    if s.quit_guard.open || s.quit_guard.close_waiting { return; }
    let moment = CloseMoment {
        app_quitting: s.quit_guard.quit_requested,
        confirmed: s.quit_guard.confirmed,
        ..Default::default()
    };
    // These routes never end work or ask a question, regardless of the list.
    if moment.app_quitting || moment.confirmed || quit_guard::hide_to_tray_on_close(&moment, s.settings_panel.keep_running) {
        close_with(s, tx, window_only, 0, Vec::new());
        return;
    }
    let store = s.data.clone();
    let roster = s.teammates.iter().map(|t| (t.id.clone(), t.name.clone())).collect();
    s.quit_guard.close_waiting = true;
    s.quit_guard.close_read.request((store, roster, window_only), |(store, roster, window_only)| {
        (window_only, live_runs_and_names(store, roster))
    });
}

fn close_with(s: &mut State, tx: &mut Tx, window_only: bool, live_runs: usize, names: Vec<String>) {
    let moment = CloseMoment {
        live_runs,
        // A quit already under way (the updater installing, Quit anyway, the tray's Quit) is never stood in the way of.
        app_quitting: s.quit_guard.quit_requested,
        session_ending: false,
        confirmed: s.quit_guard.confirmed,
    };
    if quit_guard::hide_to_tray_on_close(&moment, s.settings_panel.keep_running) {
        keep_working(s, tx);
        return;
    }
    if quit_guard::should_ask_before_closing(&moment) {
        let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let q = quit_guard::close_question(&name_refs, live_runs);
        s.quit_guard.open = true;
        s.quit_guard.message = q.message;
        s.quit_guard.detail = q.detail;
        return;
    }
    #[cfg(any(test, target_os = "macos"))]
    if window_only && !moment.app_quitting && !moment.confirmed && crate::menu_bar::window::close_to_dock(s) {
        return;
    }
    #[cfg(not(any(test, target_os = "macos")))]
    let _ = window_only;
    s.quit_guard.quit_requested = true;
    tx.quit();
}

/// "Keep working in the background": the window closes to the tray and the run goes on.
fn keep_working(s: &mut State, tx: &mut Tx) {
    s.quit_guard.open = false;
    #[cfg(any(test, target_os = "macos"))]
    if s.quit_guard.tray.is_some() {
        crate::menu_bar::window::hide(s);
        return;
    }
    s.quit_guard.kept_in_background = true;
    tx.close_window();
}

/// The question's own keys (Electron's `defaultId: 0`): Return answers with its first button, keeping the work going.
/// Escape, its Cancel, is the window's (`on_key`).
pub(super) fn handle_key(s: &mut State, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if s.quit_guard.close_waiting && event.key == rune::Key::Escape {
        s.quit_guard.close_waiting = false;
        s.quit_guard.close_read.cancel();
        return true;
    }
    if !s.quit_guard.open || event.key != rune::Key::Enter || event.mods.shift || event.mods.alt {
        return false;
    }
    keep_working(s, tx);
    true
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let l = Look::of(p);
    col()
        .w(480.0)
        .gap(12.0)
        .padding(16.0)
        .fill(p.raised)
        .radius(crate::look::shape::QUIT_GUARD_DIALOG_CORNER)
        .child(
            text(s.quit_guard.message.clone())
                .font(type_::TITLE)
                .color(p.text),
        )
        .child(
            text(s.quit_guard.detail.clone())
                .font(type_::LABEL)
                .color(p.secondary)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    primary_button(&l, CLOSE_BUTTONS[0], false)
                        .key("quit-guard-keep")
                        .on_press_tx(keep_working),
                )
                .child(el().grow(1.0))
                .child(
                    ghost_button(&l, CLOSE_BUTTONS[1])
                        .key("quit-guard-quit")
                        .on_press_tx(|s: &mut State, tx| {
                            s.quit_guard.open = false;
                            s.quit_guard.confirmed = true;
                            s.quit_guard.quit_requested = true;
                            tx.quit();
                        }),
                )
                .child(
                    button(&l, CLOSE_BUTTONS[2], Tone::Neutral, false)
                        .key("quit-guard-cancel")
                        .on_press(|s: &mut State| {
                            s.quit_guard.open = false;
                        }),
                ),
        )
}

/// Screens.tsx:23–28,3563–3631. Startup follows the platform of this window, not the login item's availability.
pub(super) fn startup_section(s: &State, p: &Palette) -> El {
    let l = Look::of(p);
    let platform = s.settings_panel.voice.platform.unwrap_or_else(locust_core::machine_words::this_platform);
    let mac = platform == "darwin";
    let login = &s.settings_panel.login_item;
    let start = format!("Start Locust when you {}.", locust_core::machine_words::machine_words(Some(platform)).sign_in);
    let lede = if mac {
        "Routines run while Locust is open. Logging in can open it."
    } else {
        "Routines run while Locust is open. Signing in can open it in the tray, with no window, until you ask for one."
    };
    let unsupported = (!login.available).then(|| match login.why {
        Some(LoginItemWhy::Platform) => "Windows and Mac only for now.",
        _ if mac => "Only the installed app can open when you log in. A development copy would register Electron.",
        _ => "Only the installed app can sign in with Windows. A development copy would register Electron.",
    });
    let mut login_switch = switch(&l, login.open_at_login, &start, !login.available)
        .key("settings-login-item").on_press(toggle_login_item);
    if let Some(note) = unsupported {
        login_switch = login_switch.help(note);
    }
    let rows = col().w_full().key("settings-startup-rows")
        .child(startup_row(&l, "settings-startup-login-row", &start, true, login_switch))
        .child(startup_row(&l, "settings-startup-background-row", KEEP_RUNNING, false,
            switch(&l, s.settings_panel.keep_running, KEEP_RUNNING, false)
                .key("settings-keep-running").on_press(toggle_keep_running)))
        .child(startup_row(&l, "settings-startup-awake-row", STAY_AWAKE, false,
            switch(&l, s.settings_panel.stay_awake, STAY_AWAKE, false)
                .key("settings-stay-awake").on_press(toggle_stay_awake)));
    col().w_full()
        .child(text("Startup").role("heading").level(2).font(type_::TITLE.lh(type_::BODY.line_height))
            .color(p.text).mb(4.0))
        .child(crate::settings_panel::components::setting_lede(&l, "settings-startup-lede", lede).mb(10.0))
        .child(rows)
        // Paragraphs have no nested row or card; only the states that Electron shows are spoken.
        .children(s.settings_panel.stay_awake.then(|| startup_note(&l, STAY_AWAKE_LEAVES)))
        .children(unsupported.map(|note| startup_note(&l, note)))
        .children(login.approval.then(|| startup_note(&l, LOGIN_APPROVAL)))
}

const KEEP_RUNNING: &str = "Keep Locust running in the background when the window is closed.";
const LOGIN_APPROVAL: &str = "macOS is waiting for you to allow Locust in System Settings, under General, then Login Items.";

fn startup_note(l: &Look, note: &str) -> El {
    crate::settings_panel::components::note(l, note)
}

fn startup_row(l: &Look, key: &str, label: &str, first: bool, control: El) -> El {
    // shell.css:12584–12596,12851,12945–12952,25788–25812: rows sit inside the section's single box.
    let mut view = col().w_full().key(key.to_owned());
    if !first {
        view = view.child(el().w_full().h(1.0).fill(l.c("text-primary").alpha(0.08)));
    }
    let font = type_::BODY;
    let max = 58.0 * rune::text::advance("0", font);
    view.child(row().w_full().min_h(44.0 - if first { 0.0 } else { 1.0 }).center_y().justify_between().py(11.0)
        .gap(l.t.px("space-6"))
        .child(text(label.to_owned()).font(font).color(l.c("text-primary")).grow(1.0).shrink().min_w(0.0).max_w(max).wrap())
        .child(control))
}

fn toggle_login_item(s: &mut State) {
    // A press captured while available cannot overwrite a later unavailable/managed reading.
    if !s.settings_panel.login_item.available {
        return;
    }
    let next = !s.settings_panel.login_item.open_at_login;
    #[cfg(test)]
    let updated = s.settings_panel.set_login_item_for_test.unwrap_or(set_system_login_item)(next);
    #[cfg(not(test))]
    let updated = set_system_login_item(next);
    if updated.available {
        s.settings_panel.login_item = updated;
    }
}

fn set_system_login_item(next: bool) -> locust_core::login_item::LoginItemState {
    let mut item = LoginItem::new(
        crate::os_hosts::login_item(),
        crate::os_hosts::packaged(),
        std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
        locust_core::machine_words::this_platform(),
    );
    item.set(next)
}

fn toggle_keep_running(s: &mut State) {
    let next = !s.settings_panel.keep_running;
    s.settings_panel.keep_running = next;
    if let Some(store) = &s.data {
        // main/index.ts:9679–9683 rejects a failed save; App.tsx:9754–9756
        // restores the prior switch. Stay awake is deliberately different:
        // its handler keeps a failed save for this run (index.ts:3215–3224).
        if keep_awake::write_keep_running(&store.root().join(keep_awake::BACKGROUND_FILE), next).is_err() {
            s.settings_panel.keep_running = !next;
        }
    }
}

fn toggle_stay_awake(s: &mut State) {
    let next = !s.settings_panel.stay_awake;
    s.settings_panel.stay_awake = next;
    if let Some(store) = &s.data {
        let _ = keep_awake::write_stay_awake(&store.root().join(keep_awake::AWAKE_FILE), next);
    }
}

/// Screens.tsx, the stay-awake row under Startup: the note and the switch's name are one sentence.
pub(super) const STAY_AWAKE: &str = "Keep this computer awake while it is plugged in, so routines and Scout run on time.";
pub(super) const STAY_AWAKE_LEAVES: &str = "Only the sleep that comes when nobody uses it is held off, while Locust is open. The screen still turns off, and Sleep and closing the lid work as they always do. On battery it sleeps as usual.";

#[cfg(test)]
#[path = "stay_awake_tests.rs"]
mod stay_awake_tests;

#[cfg(test)]
#[path = "quit_guard_cases_tests.rs"]
mod quit_guard_cases_tests;

#[cfg(test)]
#[path = "quit_guard_parity_sweep_tests.rs"]
mod quit_guard_parity_sweep_tests;

#[cfg(test)]
#[path = "startup_settings_port_tests.rs"]
mod startup_settings_port_tests;

#[cfg(test)]
pub(crate) fn wait_for_close_test(rt: &mut rune::Runtime<State>) {
    rt.frame(0.0); // dispatch a queued real key before waiting for its receipt
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while rt.state.quit_guard.close_waiting {
        rt.update_if(poll_close);
        assert!(std::time::Instant::now() < deadline, "quit guard did not answer");
        std::thread::yield_now();
    }
}
