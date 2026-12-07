//! Settings › AI agents › "Let me start sessions on this computer from claude.ai" (Electron `RemoteControlSetting.tsx`):
//! the switch that owns Claude Code's Remote Control server, the line that says where it stands, and what Claude Code
//! printed, as it printed it. The process is `locust_core::remote_control`'s; the switch is turned off the window's
//! thread, since ending the server waits for it to close.

use super::*;
use locust_core::remote_control::{NEEDS_SIGN_IN, ONLY_THE_START, Phase, REMOTE_CONTROL_LABEL, RealLauncher, RemoteControl, says};
#[cfg(test)]
use locust_core::remote_control::RemoteControlState;
use std::{path::PathBuf, sync::{Arc, Mutex}};

static SERVICE: Mutex<Option<RemoteControl>> = Mutex::new(None);

/// This computer's server, in the folder on screen when it starts. Tests never run Claude Code: without a stand-in of
/// their own there is no switch.
fn service(s: &State) -> Option<RemoteControl> {
    let mut held = SERVICE.lock().unwrap_or_else(|e| e.into_inner());
    if cfg!(test) {
        return held.clone();
    }
    if held.is_none() {
        let folder = s.teammates.get(s.selected).and_then(|t| t.folder.clone()).map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir());
        *held = Some(RemoteControl::new(Arc::new(RealLauncher { store: s.data.clone() }), Box::new(move || folder.clone())));
    }
    held.clone()
}

#[cfg(test)]
pub(super) fn use_service(service: RemoteControl) {
    *SERVICE.lock().unwrap_or_else(|e| e.into_inner()) = Some(service);
}

/// Locust is quitting: the server ends with it, waited for.
pub(super) fn dispose() {
    // Window tests share one process and quit their own windows; a stand-in one test installed is not another
    // test's to end. Quitting is the core's to test (remote_control_tests).
    if cfg!(test) {
        return;
    }
    let held = SERVICE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(service) = held {
        service.dispose();
    }
}

/// What the server is doing, read while Settings is open (Electron reads it every second).
pub(super) fn poll(s: &mut State) -> bool {
    if !crate::pages::is(s, crate::pages::Page::Settings) {
        return false;
    }
    let Some(service) = service(s) else { return false };
    let now = service.snapshot();
    if s.remote_control.as_ref() == Some(&now) {
        return false;
    }
    s.remote_control = Some(now);
    true
}

pub(super) fn toggle(s: &mut State) {
    let Some(service) = service(s) else { return };
    let Some(state) = &s.remote_control else { return };
    if state.phase == Phase::Stopping || managed() {
        return;
    }
    let on = !state.enabled;
    std::thread::spawn(move || {
        service.set_enabled(on);
    });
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
    let l = crate::look::controls::Look::new(p.dark);
    let managed = managed();
    let lede = state.map_or_else(|| NEEDS_SIGN_IN.to_owned(), |state| format!("{} {NEEDS_SIGN_IN}", says(state)));
    let note_font = type_::LABEL.lh(12.0 * 1.42);
    let note = |words: &str| text(words.to_owned()).font(note_font).color(l.c("text-secondary"))
        // 58ch is the unrounded advance of zero, not its whole-point measured box.
        .max_w(58.0 * rune::text::advance("0", note_font)).shrink().wrap();
    let switch = crate::look::controls::switch(
        &l, !managed && state.is_some_and(|state| state.enabled), REMOTE_CONTROL_LABEL,
        managed || state.is_none_or(|state| state.phase == Phase::Stopping),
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
