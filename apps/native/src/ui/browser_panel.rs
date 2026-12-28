use super::*;
use crate::browser::{Command, Host, Profile, Shared};
use std::sync::{Arc, Mutex};
pub(super) struct Panel {
    pub host: Shared,
    pub address: TextEdit,
    /// The address field keeps the person’s draft while focused (BrowserPanel.tsx:52–56, 382–384).
    editing_address: bool,
    pub menu: bool,
    pub initialized: bool,
    pub profile_refresh: Option<std::time::Instant>,
    /// The selected teammate and its folder when the browser's folder was last looked up: another one is looked up at
    /// once, the same one again with the sign-ins list.
    pub workspace_for: Option<(String, Option<String>)>,
    /// How soon the last poll asked to look again ([`BUSY`] or [`RESTING`]).
    pub look_again: Duration,
    activity_revision: u64,
    /// The panel's own refusal (BrowserPanel.tsx `localError`): an address that did not open. A press on a tab or on +
    /// clears it; the browser's own error stays.
    pub local_error: Option<String>,
    /// Each teammate with its own sign-ins and its hue, read with the sign-ins list (App.tsx:11149 `hue: mate.hue`).
    pub hues: Vec<(String, String)>,
    /// A single outstanding wake on the window's logical clock (only a Mac has a browser view to wake for).
    #[cfg(any(target_os = "macos", test))]
    look_at: Option<f64>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            host: Arc::new(Mutex::new(Host::default())),
            address: TextEdit::default(),
            editing_address: false,
            menu: false,
            initialized: false,
            profile_refresh: None,
            workspace_for: None,
            look_again: Duration::ZERO,
            activity_revision: 0,
            local_error: None,
            hues: Vec::new(),
            #[cfg(any(target_os = "macos", test))]
            look_at: None,
        }
    }
}
fn add(s: &mut State, profile: Profile) {
    let result = crate::invariants::lock(&s.browser.host).add(profile);
    match result {
        Ok(_) => s.browser.address.clear(),
        Err(e) => crate::invariants::lock(&s.browser.host).error = Some(e),
    }
    s.browser.menu = false;
}
/// BrowserToggle.tsx: the globe in the toolbar.
pub(super) fn toggle(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let refusal = locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "browser");
    let open = crate::invariants::lock(&s.browser.host).open && refusal.is_none();
    let label = match refusal {
        Some(_) => "Browser, set by your organization".to_owned(),
        None => "Browser".to_owned(),
    };
    let help = refusal.clone().unwrap_or_else(|| "Browser".to_owned());
    // M3: the header icons' one look, fade and press (look::controls::head_glyph), as the terminal's beside it.
    let button = crate::look::controls::head_glyph(&l, &crate::look::icons::GLOBE, label, help, open, refusal.is_some())
        .key("browser-toggle")
        .checked(open);
    if refusal.is_some() {
        return button;
    }
    button.on_press(|s: &mut State| {
        crate::changes_panel::close(s);
        {
            let mut h = crate::invariants::lock(&s.browser.host);
            h.open = !h.open;
        }
        let need = {
            let h = crate::invariants::lock(&s.browser.host);
            h.open && h.tabs.is_empty()
        };
        if need {
            add(s, Profile(None));
        }
    })
}
/// Go, or Enter in the address (BrowserPanel.tsx:169-187): the address as typed, trimmed, in the tab shown; nothing
/// when it is empty. Only this press sends an address to a site.
fn submit(s: &mut State) {
    if !shown(s) {
        return;
    }
    s.browser.menu = false;
    let trimmed = s.browser.address.text.trim().to_owned();
    if trimmed.is_empty() {
        return;
    }
    s.browser.local_error = None;
    s.browser.editing_address = false;
    let id = crate::invariants::lock(&s.browser.host).active;
    if let Some(id) = id {
        let result = crate::invariants::lock(&s.browser.host).navigate(id, &trimmed, true);
        match result {
            Ok(()) => crate::invariants::lock(&s.browser.host).error = None,
            Err(e) => s.browser.local_error = Some(e),
        }
    }
}
/// Back or Forward on the tab shown, only while it can go that way: a press drawn before it could not does nothing.
fn go(s: &mut State, cmd: Command) {
    if !shown(s) {
        return;
    }
    s.browser.menu = false;
    let can = {
        let h = crate::invariants::lock(&s.browser.host);
        h.tabs.iter().find(|t| Some(t.id) == h.active).is_some_and(|t| match &cmd {
            Command::Back => t.back,
            Command::Forward => t.forward,
            _ => false,
        })
    };
    if can {
        command(s, cmd);
    }
}
fn command(s: &mut State, cmd: Command) {
    let mut h = crate::invariants::lock(&s.browser.host);
    let active = h.active;
    if let Some(t) = h.tabs.iter_mut().find(|t| Some(t.id) == active) {
        t.commands.push_back(cmd);
    }
}
/// A test in another module says its window is there. On macOS `poll` returns at once without one, so the folders a
/// page may read from are never handed over (28 Nov: four page tests written on Linux failed here for that).
#[cfg(test)]
pub(crate) fn attach_in_tests() {
    TEST_ATTACHED.with(|a| a.set(true));
}
/// Whether the browser's views have a window to live in: a test may say so without one.
#[cfg(target_os = "macos")]
fn attached() -> bool {
    #[cfg(test)]
    if TEST_ATTACHED.with(std::cell::Cell::get) {
        return true;
    }
    crate::browser_mac::is_attached()
}

pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    #[cfg(target_os = "macos")]
    if !attached() {
        return false;
    }
    if !s.browser.initialized {
        // Its one installation must know whether to offer the shared
        // callback: the first prejoin frame is not a local-owner choice.
        if crate::startup_engine_waiting(s) { return false; }
        let path = std::path::Path::new(if cfg!(target_os = "macos") {
            "/Library/Application Support/Locust/policy.json"
        } else {
            "/etc/locust/policy.json"
        });
        let refusal = match std::fs::read(path) {
            Ok(body) => match serde_json::from_slice(&body) {
                Ok(policy) => crate::browser::policy_refusal(&policy, path),
                Err(e) => Some(format!(
                    "Organization policy could not be read: {e}. Nothing was started."
                )),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => Some(format!(
                "Organization policy could not be read ({}): {e}. Nothing was started.",
                path.display()
            )),
        };
        crate::invariants::lock(&s.browser.host).refusal = refusal;
        // Chosen for the whole process (`browser_tools::install`): a test window that chose itself put the browser's tools
        // in every other test's Codex turn, which the fake agent refuses outside read-only. On a Mac a test has no
        // browser view and never gets here (`attached`); elsewhere it would.
        if cfg!(any(not(test), target_os = "macos")) {
            crate::browser_tools::install_for_window(s.browser.host.clone(), s.data.as_ref());
        }
        s.browser.initialized = true;
        #[cfg(target_os = "macos")]
        {
            crate::invariants::lock(&s.browser.host).temporary =
                !crate::browser_mac::persistent_available();
        }
    }
    // A page reads its folder and sign-ins from the host, so they are kept up to date everywhere. Only a Mac has a
    // browser view to follow, so only there does the browser ask to look again: elsewhere a look each second woke the
    // window for nothing (a resting window framed 122 times a minute on Linux, Speed 3's minute test, PR #13), and
    // leaving out keep_up with the wake left every page outside its folder (four page tests, PR #13's second run).
    #[cfg(target_os = "macos")]
    plan_next_look(s, tx);
    #[cfg(not(target_os = "macos"))]
    {
        s.browser.look_again = keep_up(s);
        let _ = tx;
    }
    let activity_revision = crate::invariants::lock(&s.browser.host).activity_revision;
    let activity_changed = std::mem::replace(&mut s.browser.activity_revision, activity_revision) != activity_revision;
    #[cfg(target_os = "macos")]
    {
        crate::invariants::lock(&s.browser.host).zoom = tx.view_zoom();
        let changed = match crate::browser_mac::sync(&s.browser.host) {
            Ok(changed) => changed,
            Err(e) => {
                let mut h = crate::invariants::lock(&s.browser.host);
                let changed = h.error.as_ref() != Some(&e);
                h.error = Some(e);
                changed
            }
        };
        follow_address(s) || changed || activity_changed
    }
    #[cfg(not(target_os = "macos"))]
    {
        activity_changed
    }
}
/// The browser's next look: how soon it must look again, and one wake for it. A Mac's `poll` calls it (elsewhere there
/// is no view to wake for, and `poll` only keeps the host up to date); a window test never reaches it there (no browser
/// view is attached headless), so the browser's own wake test calls it directly, on every platform.
#[cfg(any(target_os = "macos", test))]
pub(super) fn plan_next_look(s: &mut State, tx: &mut Tx) {
    s.browser.look_again = keep_up(s);
    if crate::invariants::lock(&s.browser.host).tabs.is_empty() {
        s.browser.look_at = None;
        return;
    }
    schedule_look(s, tx);
}

#[cfg(any(target_os = "macos", test))]
fn schedule_look(s: &mut State, tx: &mut Tx) {
    let now = s.frame_clock;
    let next = now + s.browser.look_again.as_secs_f64();
    // A face or any other animation may bring us here much sooner. Keep the existing
    // wake unless it is due, or the browser just became busy and needs an earlier one.
    if s.browser.look_at.is_none_or(|at| at <= now || next < at) {
        s.browser.look_at = Some(next);
        tx.wake_after(s.browser.look_again);
    }
}

/// How soon the browser looks again while it shows or one of its tabs is at work: often enough to follow its pages.
pub(super) const BUSY: Duration = Duration::from_millis(100);
/// Host refresh cadence hint when there is nothing to follow, not an idle wake.
const RESTING: Duration = Duration::from_secs(1);

#[cfg(test)]
thread_local! {
    /// Disk lookups `keep_up` made on this thread: the sign-ins list and the folder.
    static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// A test's window, for `attached`.
    static TEST_ATTACHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn occluded(s: &State) -> bool {
    s.pending_approvals.first().is_some()
        || crate::page_card_ui::dialog_open(s, &Palette::new(true))
        || crate::pages::is(s, crate::pages::Page::Settings)
        || crate::pages::is(s, crate::pages::Page::Team)
}

/// A teammate was removed, or its own sign-ins switched off: they are cleared now, whether or not the browser was open
/// in this run (index.ts TEAMMATE_REMOVE_CHANNEL and TEAMMATE_OWN_BROWSER_CHANNEL, `browserHost.forgetProfile`).
pub(super) fn forget_sign_ins(s: &State, id: &str) {
    let mut h = crate::invariants::lock(&s.browser.host);
    // Which store is theirs is named by the data folder, which a browser never opened has not been told.
    if let Some(store) = &s.data {
        h.namespace = store.root().to_string_lossy().into_owned();
    }
    h.profiles.retain(|(teammate, _)| teammate != id);
    h.forget(Profile(Some(id.to_owned())));
}

/// Keeps the browser's folder, sign-ins list and occlusion up to date, and says when to look again.
fn keep_up(s: &mut State) -> Duration {
    let mut h = crate::invariants::lock(&s.browser.host);
    // Closed with no tabs, with no sign-ins list to keep up with: no page needs the folder or the sign-ins, so a resting
    // window reads nothing for the browser. A first tab wakes the window on arrival.
    if !h.open && h.tabs.is_empty() && h.profiles.is_empty() {
        return RESTING;
    }
    {
        let mut previous = h.profiles.clone();
        // A missing store is not a new profile. Retain the previously
        // identified namespace so an unconfirmed read cannot sign anyone out.
        let changed_namespace = s.data.as_ref().is_some_and(|store| {
            h.data_root.as_deref() != Some(store.root()) || h.namespace != store.root().to_string_lossy()
        });
        if let Some(store) = &s.data {
            h.data_root = Some(store.root().to_path_buf());
            h.namespace = store.root().to_string_lossy().into_owned();
        }
        // The previously listed ids belong to their own namespace. A fresh
        // list for another Store cannot revoke (and delete cookies for) them.
        if changed_namespace {
            previous.clear();
            h.profiles.clear();
            s.browser.hues.clear();
        }
        h.occluded = occluded(s);
        let due = changed_namespace || s.browser.profile_refresh.is_none_or(|t| t.elapsed() > Duration::from_secs(1));
        if due {
            #[cfg(test)]
            READS.with(|n| n.set(n.get() + 1));
            let result = s
                .data
                .as_ref()
                .map(|store| {
                    store.seeded_json(
                        "teammates.json",
                        serde_json::json!({"schemaVersion":1,"teammates":[]}),
                    )
                })
                .transpose();
            match result {
                Ok(Some(record)) if record["teammates"].is_array() => {
                    s.browser.hues = record["teammates"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|t| t["ownBrowser"] == true)
                        .filter_map(|t| Some((t["teammateId"].as_str()?.to_owned(), t["hue"].as_str()?.to_owned())))
                        .collect();
                    h.profiles = record["teammates"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|t| t["ownBrowser"] == true)
                        .filter_map(|t| {
                            Some((
                                t["teammateId"].as_str()?.to_owned(),
                                t["name"].as_str()?.to_owned(),
                            ))
                        })
                        .collect()
                }
                Ok(None) => previous.clear(),
                Ok(Some(_)) => previous.clear(),
                // A roster that cannot be read says nothing about who has sign-ins: the list stays as it was. Cleared, every
                // teammate below counted as switched off, and forgetting deletes their cookies for good.
                Err(e) => {
                    h.error = Some(e);
                    previous.clear();
                }
            }
            s.browser.profile_refresh = Some(std::time::Instant::now());
        }
        // Runtime's cwd resolution includes workspace.json fallback.
        for (id, _) in previous {
            if !h.profiles.iter().any(|(p, _)| p == &id) {
                h.forget(Profile(Some(id)));
            }
        }
        // The folder a page may read from: looked up for a newly selected teammate at once, else with the sign-ins.
        // Falls back to the home folder when comparing without a selected teammate (compare_view::active_folder).
        let key = selected_conversation(s)
            .map(|(t, _)| (t.id.clone(), crate::thread_view::recorded_workspace(s, None).or_else(|| t.folder.clone())))
            .or_else(|| {
                s.home
                    .folder_path
                    .as_ref()
                    .filter(|f| !f.is_empty())
                    .map(|f| (String::new(), Some(f.clone())))
            });
        if due || key != s.browser.workspace_for {
            #[cfg(test)]
            READS.with(|n| n.set(n.get() + 1));
            h.workspace = crate::thread_view::conversation_folder(s);
            s.browser.workspace_for = key;
        }
    }
    // Closed, its tabs are followed closely only while one loads, has something still to be told, or a teammate works in
    // it: left behind, they had the window look ten times a second all day.
    let followed = h.open || !h.activities.is_empty() || h.tabs.iter().any(|t| t.loading || !t.commands.is_empty());
    if followed { BUSY } else { RESTING }
}
/// `.lc-viewer__action` / `.lc-viewer__close` (shell.css:21173-21190 at 3f8b2e0b2): a `size` glyph in 3 of padding with
/// the control radius, transparent in muted ink; under the pointer, primary ink on the control fill. The rule has no
/// `:not(:disabled)`, so a disabled one (Back with nothing behind it) looks the same and only refuses the press.
pub(super) fn viewer_action(l: &crate::look::controls::Look, icon: &'static rune::Icon, key: &str, name: &str, help: &str, disabled: bool) -> El {
    viewer_action_active(l, icon, key, name, help, disabled, false)
}

/// shell.css:21236–21239 also lifts the pressed FileViewer Point button's resting ink.
pub(super) fn viewer_action_active(l: &crate::look::controls::Look, icon: &'static rune::Icon, key: &str, name: &str, help: &str, disabled: bool, active: bool) -> El {
    let ink = l.c(if active { "text-primary" } else { "text-muted" });
    let mut button = row()
        .key(key.to_owned())
        .padding(3.)
        .radius(l.t.px("radius-control"))
        .hover(l.c("bg-control"))
        .hover_group()
        .cursor(rune::Cursor::Pointer)
        .child(crate::look::controls::glyph(l, icon, 13., Some(ink)).group_color(l.c("text-primary")))
        .role("button")
        .label(name.to_owned())
        .help(help.to_owned())
        .focusable(!disabled)
        .disabled(disabled);
    if active { button = button.fill(l.c("bg-control")); }
    button
}

/// `.lc-viewer` (shell.css:20883-20903 at 3f8b2e0b2): `--lc-viewer-width`, clamp(420px, 44vw, 520px) (tokens.css:655),
/// held, a column on the chrome ground with a hairline on its left. This also serves the beside-conversation frame;
/// the main window places the Browser itself at the viewport's .has-changes width and floats it in compact.
pub(super) fn viewer_pane(l: &crate::look::controls::Look, compact: bool) -> El {
    let pane = col().w_frac(0.44).max_w(520.);
    let pane = if compact { pane.min_w(240.).shrink() } else { pane.min_w(420.) };
    pane.h_full().fill(l.c("bg-chrome")).border_sides([0., 0., 0., 1.], l.c("border-hairline")).border_layout()
}

/// `.lc-viewer__head` (shell.css:21152-21159 at 3f8b2e0b2): 6 between, 8 by 12 of padding, a hairline under it.
pub(super) fn viewer_head(l: &crate::look::controls::Look, key: &str) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .center_y()
        .gap(l.t.px("space-3"))
        .py(l.t.px("space-4"))
        .px(l.t.px("space-5"))
        .border_sides([0., 0., 1., 0.], l.c("border-hairline")).border_layout()
}

/// `.lc-viewer__name` (shell.css:21161-21167): primary at the body size, on the body's line, one line.
pub(super) fn viewer_name(l: &crate::look::controls::Look, words: String) -> El {
    text(words).font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING)).color(l.c("text-primary")).truncate()
}

/// 13 (`--lc-text-description`) on the body's line height, which a `font: inherit` button or input keeps.
fn description(l: &crate::look::controls::Look) -> rune::TextStyle {
    let size = l.t.px("text-description");
    rune::TextStyle { size, ..type_::BODY }.lh(size * type_::LEADING)
}

/// A teammate's hue as `--lc-tab-hue` (BrowserPanel.tsx:208, 266, 294): one of the eleven, else the panel's own value
/// before one is set, `--lc-text-muted` (shell.css:24681 at 3f8b2e0b2).
fn tab_hue(l: &crate::look::controls::Look, hues: &[(String, String)], id: &str) -> Color {
    hues.iter()
        .find(|(who, _)| who == id)
        .map(|(_, hue)| hue.as_str())
        .filter(|hue| locust_core::bot_spec::HUES.contains(hue))
        .map_or_else(|| l.c("text-muted"), |hue| l.c(&format!("hue-{hue}")))
}

/// `.lc-browser__hue` (shell.css:24689) and `.lc-browser__partition.is-own::before` (24684): a 6 dot in the hue.
fn hue_dot(hue: Color, key: String) -> El {
    el().key(key).w(6.).h(6.).radius(crate::look::shape::BROWSER_PANEL_HUE_DOT_CORNER).fill(hue).a11y_hidden()
}

/// `browserRuntimeUnsupportedNote` (shared/browser.ts:155-159 at 3f8b2e0b2), which the panel shows for the conversation's
/// runtime (App.tsx:11148): the runtimes Locust hands its browser tools to (`BROWSER_MCP_RUNTIMES`, :135) say nothing.
pub(super) fn runtime_note(runtime: &str) -> Option<String> {
    if ["claude", "codex", "opencode", "copilot", "acp"].contains(&runtime) {
        return None;
    }
    let label = match runtime {
        "cursor" => "Cursor Agent",
        "antigravity" => "Antigravity",
        "muse" => "Muse",
        "gemini" => "Gemini CLI",
        "omniroute" => "OmniRoute",
        other => other,
    };
    Some(format!("{label} does not accept per-run MCP tools, and Locust never edits your global agent settings. You can still browse here yourself, or switch this conversation to Claude Code, Codex, OpenCode, Copilot CLI, or an ACP agent when a teammate needs the browser."))
}

/// The conversation's runtime (App.tsx:11148 `liveRun?.data?.runtime ?? composerRoute.runtime`): the one picked for
/// this turn, else the teammate's.
fn conversation_runtime(s: &State) -> Option<String> {
    selected_conversation(s).and_then(|(t, _)| s.picks.get(&t.id).and_then(|p| p.runtime.clone()).or_else(|| t.runtime.clone()))
}

/// BrowserPanel.tsx:49, 52–56: reflect the current page when the person is not editing.
/// Same tab closing as the person's browser-tab button, but only
/// exact local copy capabilities which must release their directory.
pub(super) fn close_copy_pages(s: &mut State, roots: &[std::path::PathBuf]) {
    let active_closed = {
        let mut host = crate::invariants::lock(&s.browser.host);
        let active = host.active;
        let closed = host.close_pages_in_roots(roots);
        active.is_some_and(|id| closed.contains(&id))
    };
    if active_closed {
        s.browser.local_error = None;
        s.browser.menu = false;
        follow_address(s);
    }
}

fn follow_address(s: &mut State) -> bool {
    if s.browser.editing_address || !shown(s) {
        return false;
    }
    let h = crate::invariants::lock(&s.browser.host);
    let url = h.tabs.iter().find(|t| Some(t.id) == h.active).or(h.tabs.first()).map_or("", |t| t.url.as_str());
    if s.browser.address.text == url {
        return false;
    }
    s.browser.address.text = url.to_owned();
    true
}

/// Whether the panel is still open: a press queued on it before it closed does nothing (the panel is `hidden`).
fn shown(s: &State) -> bool {
    crate::invariants::lock(&s.browser.host).open
}

/// `.lc-browser__point` (shell.css:24903-24907 at 3f8b2e0b2) as BrowserPanel.tsx's BrowserPointButton (:440-468): a 13
/// target, or the sentence when the control has one to say; its name and title as Electron writes them.
fn point_button(l: &crate::look::controls::Look, c: locust_core::browser_point::PointControl) -> El {
    use locust_core::browser_point::{BROWSER_POINT_KEYS, BROWSER_POINT_SHORTCUT};
    let name = if c.sentence {
        c.label.clone()
    } else if c.pressed {
        "Stop pointing".to_owned()
    } else if c.label == "Open a page to point at it." {
        c.label.clone()
    } else {
        "Point at a part of the page".to_owned()
    };
    let title = if c.disabled { name.clone() } else { format!("{name} ({BROWSER_POINT_SHORTCUT})") };
    let on = if c.pressed { l.c("text-primary") } else { l.c("text-muted") };
    let mut button = row()
        .key("browser-point")
        .center()
        .radius(l.t.px("radius-control"))
        .cursor(if c.disabled { rune::Cursor::Default } else { rune::Cursor::Pointer })
        .role("button")
        .label(name.clone())
        .help(title)
        .shortcut_hint(BROWSER_POINT_KEYS)
        .focusable(!c.disabled)
        .disabled(c.disabled);
    if c.sentence {
        // `.is-sentence`: the words at 11.5 in the window's own face, 4 by 8, no wider than 280, one line, cut short.
        let size = l.t.px("text-mono-caption");
        button = button.px(8.).py(4.).max_w(280.).min_w(0.).child(
            text(c.label.clone()).key("browser-point-words").font(rune::TextStyle { size, ..type_::BODY }.lh(size * 1.3)).color(on).truncate(),
        );
    } else {
        let icon = crate::look::controls::glyph(l, &crate::look::icons::TARGET, 13., Some(on));
        button = button.padding(3.).child(if c.disabled { icon } else { icon.group_color(l.c("text-primary")) });
    }
    if c.pressed {
        // `.is-active`: primary on the control fill.
        button = button.fill(l.c("bg-control")).checked(true);
    }
    if c.disabled {
        button = button.opacity(0.72);
    } else {
        // shell.css:24903 and tokens.css:600,602 at 3f8b2e0b2: colour and ground ease on the hover clock.
        let ease = crate::look::press::ease(crate::look::motion::CONTROL_HOVER_SECONDS);
        button = button.hover(l.c("bg-control")).hover_group().hover_motion(ease, ease).on_press(|s: &mut State| {
            if !shown(s) {
                return;
            }
            s.browser.menu = false;
            crate::page_points_ui::toggle(s);
        });
    }
    button
}

/// BrowserPanel.tsx in `.lc-viewer.lc-browser`: the head (Browser, whose sign-ins, New tab, Hide), the whose-tab row
/// when there are teammates with their own sign-ins and it was asked for, the tab strip, the address bar, the notes,
/// the error, the pointing hint, and the page's place.
pub(super) fn view(s: &State,p: &Palette)->Option<El>{view_with_width(s,p,None)}

pub(super) fn view_with_width(s: &State, p: &Palette, width: Option<f32>) -> Option<El> {
    let h = crate::invariants::lock(&s.browser.host);
    if !h.open {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let active = h.tabs.iter().find(|t| Some(t.id) == h.active).or(h.tabs.first());
    let own = active.and_then(|t| t.profile.0.as_ref()).and_then(|id| h.profiles.iter().find(|(p, _)| p == id));

    // `.lc-viewer__head` with `.lc-viewer__name`, `.lc-browser__partition`, the spacer, + and × (BrowserPanel.tsx:203-255).
    let mono_caption = rune::TextStyle { size: l.t.px("text-mono-caption"), ..type_::BODY }.mono();
    let mono_caption = mono_caption.lh(mono_caption.size * type_::LEADING);
    let partition = match own {
        None => row()
            .key("browser-partition")
            .ml(8.)
            .help("Isolated Chromium session (persist:locust-browser). Separate from your Chrome profile and cookies.")
            .child(text("Isolated session").font(mono_caption).color(l.c("text-muted")).truncate()),
        Some((id, name)) => row()
            .key("browser-partition")
            .ml(8.)
            .center_y()
            .gap(6.)
            .help(format!("{name}'s own sign-ins, apart from yours and every other teammate's."))
            .child(hue_dot(tab_hue(&l, &s.browser.hues, id), "browser-partition-hue".into()))
            .child(text(format!("{name}'s sign-ins")).font(mono_caption).color(l.c("text-secondary")).truncate()),
    };
    let partition = if width.is_some_and(|w|w<360.0) { partition.min_w(0.0).shrink() } else { partition };
    let profiles = !h.profiles.is_empty();
    let mut plus = viewer_action(&l, &crate::look::icons::PLUS, "browser-new-tab", "New browser tab", "New tab", false).on_press(|s: &mut State| {
        if !shown(s) {
            return;
        }
        s.browser.local_error = None;
        // With a teammate that signs in on its own, + asks whose tab it is.
        let profiles = !crate::invariants::lock(&s.browser.host).profiles.is_empty();
        if profiles {
            s.browser.menu = !s.browser.menu;
            return;
        }
        s.browser.menu = false;
        add(s, Profile(None));
    });
    if profiles {
        plus = plus.expanded(s.browser.menu);
    }
    let head = viewer_head(&l, "browser-head")
        .child(viewer_name(&l, "Browser".into()))
        .child(partition)
        .child(rune::spacer())
        .child(plus)
        .child(
            viewer_action(&l, &crate::look::icons::CLOSE, "browser-hide", "Hide browser", "Hide browser (tabs stay open)", false)
                .on_press(|s: &mut State| {
                    s.browser.menu = false;
                    s.browser.editing_address = false;
                    crate::invariants::lock(&s.browser.host).open = false;
                }),
        );

    let mut out = viewer_pane(&l, s.layout_compact.get())
        .key("browser-panel")
        .role("complementary")
        .label("Browser panel")
        .on_key(|s: &mut State, event, _| {
            if event.key == Key::Escape && s.browser.menu {
                s.browser.menu = false;
                return true;
            }
            false
        })
        .child(head);

    // Whose tab, a row of its own (BrowserPanel.tsx:257-287; `.lc-browser__newtabmenu`, shell.css:24686-24688).
    if s.browser.menu && profiles {
        let item = |key: String, words: String, dot: Option<Color>| {
            let mut button = row()
                .key(key)
                .center_y()
                .gap(6.)
                .py(4.)
                .px(8.)
                .radius(l.t.px("radius-control"))
                .border(1., l.c("border-control")).border_layout()
                .hover(l.c("bg-selected"))
                .cursor(rune::Cursor::Pointer)
                .role("menuitem")
                .label(words.clone())
                .focusable(true);
            if let Some(hue) = dot {
                button = button.child(hue_dot(hue, String::new()));
            }
            button.child(text(words).font(description(&l)).color(l.c("text-primary")))
        };
        let mut menu = row()
            .key("browser-new-tab-menu")
            .w_full()
            .flex_wrap()
            .gap(4.)
            .py(6.)
            .px(10.)
            .fill(l.c("bg-raised"))
            .border_sides([0., 0., 1., 0.], l.c("border-hairline")).border_layout()
            .role("menu")
            .label("New tab")
            // BrowserPanel.tsx:33–45: the capture-phase outside press leaves
            // the pressed control's own action alive. The + itself toggles.
            .on_press_outside(|s: &mut State, target, _| {
                if !target.is_some_and(|path| path.split('/').any(|part| part == "browser-new-tab")) {
                    s.browser.menu = false;
                }
            })
            .child(item("browser-new-tab-shared".into(), "New tab".into(), None).on_press(|s: &mut State| {
                if !shown(s) || !s.browser.menu {
                    return;
                }
                s.browser.menu = false;
                add(s, Profile(None));
            }));
        for (id, name) in &h.profiles {
            let who = id.clone();
            menu = menu.child(
                item(format!("browser-new-tab-as-{id}"), format!("As {name}"), Some(tab_hue(&l, &s.browser.hues, id))).on_press(move |s: &mut State| {
                    if !shown(s) || !s.browser.menu {
                        return;
                    }
                    s.browser.menu = false;
                    add(s, Profile(Some(who.clone())));
                }),
            );
        }
        out = out.child(menu);
    }

    // `.lc-browser__tabs` (shell.css:24674-24682; BrowserPanel.tsx:289-327): a strip that scrolls sideways, a hairline
    // under it; each tab 6 by 8 at 13, the chosen one on `--lc-bg-selected` in primary, a teammate's underlined 2 in its
    // hue; the title cut at 200 with an ellipsis, "New Tab" for an untitled one; a 12 × to close it.
    let mut tabs = row()
        .key("browser-tabs")
        .w_full()
        .scroll_x()
        .border_sides([0., 0., 1., 0.], l.c("border-hairline")).border_layout()
        .role("tablist")
        .label("Browser tabs")
        .focus_group();
    for tab in &h.tabs {
        let id = tab.id;
        let on = active.is_some_and(|a| a.id == id);
        // The host seeds its blank tab with "New tab"; Electron's visible fallback is "New Tab" (:300, 309, 313).
        let untitled = tab.title.is_empty() || (tab.url.is_empty() && tab.title == "New tab");
        let title = if untitled { "New Tab".to_owned() } else { tab.title.clone() };
        let shown_as = if !tab.url.is_empty() { tab.url.clone() } else { title.clone() };
        let owner = tab.profile.0.as_ref().map(|who| (who.clone(), h.profiles.iter().find(|(p, _)| p == who).map(|(_, n)| n.clone()).unwrap_or_default()));
        let help = match &owner {
            None => shown_as,
            Some((_, name)) => format!("{name}'s sign-ins · {shown_as}"),
        };
        let mut pick = row()
            .key(format!("browser-tab-{id}"))
            .py(6.)
            .px(8.)
            .max_w(200.)
            .min_w(0.)
            .child(text(title.clone()).font(description(&l)).color(l.c(if on { "text-primary" } else { "text-muted" })).truncate())
            .role("tab")
            .label(title.clone())
            .help(help)
            .focus_selected(on)
            .focusable(true)
            .cursor(rune::Cursor::Pointer)
            .on_press(move |s: &mut State| {
                if !shown(s) {
                    return;
                }
                s.browser.local_error = None;
                s.browser.menu = false;
                // A tab closed since it was drawn is not chosen: the panel never points at a tab that is gone.
                let mut h = crate::invariants::lock(&s.browser.host);
                if h.tabs.iter().any(|t| t.id == id) {
                    h.active = Some(id);
                    drop(h);
                    follow_address(s); // The selected tab may have navigated since it was drawn.
                }
            });
        if on {
            pick = pick.fill(l.c("bg-selected"));
        }
        let close = row()
            .key(format!("browser-tab-close-{id}"))
            .py(6.)
            .px(8.)
            .cursor(rune::Cursor::Pointer)
            .child(crate::look::controls::glyph(&l, &crate::look::icons::CLOSE, 12., Some(l.c("text-muted"))))
            .role("button")
            .label(format!("Close {title} tab"))
            .help("Close tab")
            .focusable(true)
            .on_press(move |s: &mut State| {
                if !shown(s) {
                    return;
                }
                s.browser.local_error = None;
                s.browser.menu = false;
                let mut h = crate::invariants::lock(&s.browser.host);
                let was_active = h.active == Some(id);
                h.close(id);
                drop(h);
                if was_active {
                    follow_address(s);
                }
            });
        // `flex: none` (shell.css:24689): as wide as its two buttons. Alone in the strip, Rune would stretch it to the
        // strip's width and draw its owner's line under the empty part too.
        let mut strip = row().key(format!("browser-tab-row-{id}")).min_w(0.0).center_y().child(pick).child(close);
        if let Some((who, _)) = &owner {
            // `.lc-browser__tab.is-own { box-shadow: inset 0 -2px 0 var(--lc-tab-hue) }`: inside the tab, under it.
            // Paint the owner's underline *above* the selected pick fill and close
            // sibling, across the full tab. The old border painted beneath the pick.
            strip = strip.child(el().key(format!("browser-tab-underline-{id}"))
                .pin(Some(0.0), None, Some(0.0), Some(0.0)).h(2.0)
                .fill(tab_hue(&l, &s.browser.hues, who)).a11y_hidden());
        }
        tabs = tabs.child(strip);
    }
    out = out.child(tabs);

    // `.lc-browser__bar` (shell.css:24690-24692; BrowserPanel.tsx:329-390): Back, Forward, Reload or Stop, the point
    // button, then the address and Go, in one band 6 by 10 with a hairline under it.
    let loading = active.is_some_and(|t| t.loading);
    let mut back = viewer_action(&l, &crate::look::icons::ARROW_LEFT, "browser-back", "Back", "Back", !active.is_some_and(|t| t.back));
    if active.is_some_and(|t| t.back) {
        back = back.on_press(|s: &mut State| go(s, Command::Back));
    }
    let mut forward = viewer_action(&l, &crate::look::icons::ARROW_RIGHT, "browser-forward", "Forward", "Forward", !active.is_some_and(|t| t.forward));
    if active.is_some_and(|t| t.forward) {
        forward = forward.on_press(|s: &mut State| go(s, Command::Forward));
    }
    let (reload_icon, reload_name) = if loading { (&crate::look::icons::CLOSE, "Stop loading") } else { (&crate::look::icons::REFRESH, "Reload") };
    let reload = viewer_action(&l, reload_icon, "browser-reload", reload_name, reload_name, false).on_press(|s: &mut State| {
        if !shown(s) {
            return;
        }
        s.browser.menu = false;
        let loading = {
            let h = crate::invariants::lock(&s.browser.host);
            h.tabs.iter().any(|t| Some(t.id) == h.active && t.loading)
        };
        command(s, if loading { Command::Stop } else { Command::Reload });
    });
    let address = text_input(&s.browser.address, rune::TextStyle { size: l.t.px("text-description"), ..type_::BODY }.mono().lh(l.t.px("text-description") * type_::LEADING))
        .key("browser-address")
        .single_line() // BrowserPanel.tsx:365–384 renders an HTML input, not a textarea.
        .label("Browser address")
        .grow(1.)
        .min_w(0.)
        .color(l.c("text-primary"))
        .placeholder("https://example.com, localhost:3000, or ./index.html", l.c("text-muted"))
        .py(5.)
        .px(8.)
        .radius(l.t.px("radius-control"))
        .fill(l.c("bg-field"))
        .border(1., l.c("border-control")).border_layout()
        .on_edit(|s: &mut State| &mut s.browser.address)
        .on_focus_change_before_next_input(|s: &mut State, focused, _| {
            // A press on Go still needs the draft it was drawn beside. The host poll then reflects the URL.
            s.browser.editing_address = focused;
        })
        .on_input_key(|s: &mut State, key: &KeyEvent, _: &mut Tx| {
            if key.key == Key::Enter {
                submit(s);
                true
            } else {
                false
            }
        });
    let stacked_bar=width.is_some_and(|w|w<320.0);
    let bar = row()
        .key("browser-bar")
        .w_full()
        .center_y()
        .gap(6.)
        .py(6.)
        .px(10.)
        .border_sides([0., 0., 1., 0.], l.c("border-hairline")).border_layout()
        .child(back)
        .child(forward)
        .child(reload)
        .child(point_button(&l, crate::page_points_ui::control_of(&h, s)))
        .child(
            (if stacked_bar { row().w_full() } else { row() })
                .key("browser-form")
                .grow(1.)
                .min_w(0.)
                .gap(6.)
                .center_y()
                .child(address)
                .child(crate::look::controls::button(&l, "Go", crate::look::controls::Tone::Neutral, false).key("browser-go").on_press(submit)),
        );
    out = out.child(if stacked_bar {bar.flex_wrap()} else {bar});

    // BrowserPanel.tsx:392–400; shell.css:470–493,7632–7635,19011–19013,24693.
    if let Some((_, activity)) = h.activities.last_key_value() {
        let who = s.teammates.iter().find(|mate| mate.id == activity.teammate)
            .map_or("Teammate", |mate| mate.name.as_str());
        let mut words = format!("{who} · {}", activity.action);
        if let Some(detail) = activity.detail.as_deref().filter(|word| !word.is_empty()) {
            words.push_str(" — ");
            words.push_str(detail);
        }
        let dot_side = crate::look::shape::BROWSER_ACTIVITY_DOT;
        let mut dot = el().key("browser-activity-dot").size(dot_side, dot_side)
            .radius(crate::look::shape::disc_radius(dot_side))
            .fill(l.c("text-primary")).a11y_hidden();
        if !s.reduced_motion.get() {
            let opacity = rune::Cycle {
                period: crate::look::motion::EXCHANGE_STRIP_PULSE_SECONDS,
                phase: 0.0,
                stops: &[(0.0, 1.0), (0.5, 0.28), (1.0, 1.0)],
                still: 1.0,
                fps: crate::look::motion::EXCHANGE_STRIP_PULSE_FPS,
            };
            dot = dot.looping(rune::LoopSpec::shifted_cycle(
                opacity, &[(0.0, 0.0), (1.0, 0.0)], rune::Easing::EASE,
            ));
        }
        out = out.child(row().key("browser-activity").role("status").w_full()
            .live_region(rune::LiveRegion::Polite)
            .center_y().gap(l.t.px("space-4")).py(6.).px(l.t.px("space-5"))
            .fill(l.c("bg-raised"))
            .border_sides([0., 0., 1., 0.], l.c("border-hairline")).border_layout()
            .child(dot)
            .child(text(words).key("browser-activity-words").font(mono_caption)
                .color(l.c("text-secondary")).min_w(0.0).wrap()));
    }

    // `.lc-browser__note` (shell.css:24694): the conversation's runtime that takes no browser tools (BrowserPanel.tsx:404).
    let note = |key: &str, words: String| {
        let size = l.t.px("text-description");
        text(words)
            .key(key.to_owned())
            .font(rune::TextStyle { size, ..type_::BODY }.lh(size * 1.45))
            .color(l.c("text-muted"))
            .w_full()
            .wrap()
            .py(8.)
            .px(12.)
            .border_sides([0., 0., 1., 0.], l.c("border-hairline")).border_layout()
    };
    if let Some(words) = conversation_runtime(s).as_deref().and_then(runtime_note) {
        out = out.child(note("browser-runtime-note", words));
    }
    // Not in BrowserPanel.tsx: on a macOS with no lasting web stores a teammate's sign-ins end with Locust, where
    // Electron's partitions keep theirs, so the panel says so in the note's own band.
    if h.temporary {
        out = out.child(note("browser-temporary-note", crate::browser::TEMPORARY_SIGN_INS.to_owned()));
    }

    // `.lc-browser__error` (shell.css:24695; BrowserPanel.tsx:406-410): the panel's own refusal, else the browser's.
    if let Some(error) = s.browser.local_error.as_ref().or(h.error.as_ref()).or(h.refusal.as_ref()) {
        out = out.child(
            text(error.clone())
                .key("browser-error")
                .role("alert")
                .font(description(&l))
                .color(l.c("red-text"))
                .fill(l.c("red-tint"))
                .w_full()
                .wrap()
                .py(8.)
                .px(12.)
                .border_sides([0., 0., 1., 0.], l.c("border-hairline")).border_layout(),
        );
    }

    // `.lc-browser__hint` (shell.css:24908; BrowserPanel.tsx:411-413) while a part of the page is being chosen.
    if s.page_points.waiting.is_some() {
        out = out.child(
            text("Click a part of the page to ask about it. Esc stops.")
                .key("browser-hint")
                .role("status")
                .font(description(&l))
                .color(l.c("text-primary"))
                .fill(l.c("bg-raised"))
                .w_full()
                .wrap()
                .py(6.)
                .px(12.)
                .border_sides([0., 0., 1., 0.], l.c("border-hairline")).border_layout(),
        );
    }

    // `.lc-browser__viewport` (shell.css:24696): the page's place, at least 240 high, on the chrome ground, what it holds
    // centred; with no page, `.lc-browser__empty` (24698-24699; BrowserPanel.tsx:421-433).
    let mut viewport = col()
        .key("browser-viewport")
        .grow(1.)
        // At whole-window zoom the chrome can leave less than Electron's
        // 240pt minimum. The native page's actual rectangle must stay in
        // the workroom, not extend below the window.
        .min_h(if width.is_some() {0.0} else {240.0})
        .w_full()
        .center()
        .fill(l.c("bg-chrome"))
        .on_layout(|s: &mut State, r| crate::invariants::lock(&s.browser.host).rect = r);
    if width.is_some_and(|w|w<320.0) && (s.demo || active.is_none_or(|t|t.url.is_empty())) {
        // This is placeholder text only. Never scroll a native WebView
        // around a retained rectangle.
        viewport=viewport.justify_start().scroll(rune::ScrollSpec {stick_bottom:false});
    }
    if s.demo {
        viewport=viewport.padding(20.).gap(12.).child(text("Example Domain").color(p.text)).child(text("This region is reserved for the native web page. Headless scenes show panel chrome only.").font(type_::LABEL).color(p.muted).w_full().wrap());
    } else if active.is_none_or(|t| t.url.is_empty()) {
        let size = l.t.px("text-description");
        let words = rune::TextStyle { size, ..type_::BODY }.lh(size * 1.5);
        let said = |key: &str, parts: &[(&str, bool)]| {
            let mut line = String::new();
            let mut code = Vec::new();
            for (part, mono) in parts {
                if *mono {
                    code.push(rune::Span::new(line.len(), line.len() + part.len()).mono());
                }
                line.push_str(part);
            }
            rune::rich(line, code).key(key.to_owned()).font(words).color(l.c("text-muted")).w_full().wrap()
        };
        viewport = viewport.child(
            col()
                .key("browser-empty")
                .max_w(360.)
                .padding(20.)
                .gap(8.)
                .child(said("browser-empty-open", &[
                    ("Open any ", false), ("https:", true), (", ", false), ("http:", true), (", ", false), ("localhost", true),
                    (", or workspace ", false), ("file:", true), (" page above, or ask a teammate to use the browser.", false),
                ]))
                .child(said("browser-empty-apart", &[
                    ("This browser runs in Locust\u{2019}s own Chromium partition (", false), ("persist:locust-browser", true),
                    ("), separate from your Chrome profile and cookies. Before signing in, paying, sending, submitting a form, downloading, or leaving for a new site, teammates ask on an approval card in the conversation.", false),
                ])),
        );
    }
    Some(out.child(viewport))
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn scene(s: &mut State) {
    team_scene(s);
    s.browser.host = Arc::new(Mutex::new(Host::default()));
    let mut h = crate::invariants::lock(&s.browser.host);
    h.profiles = vec![("codec".into(), "Codec".into())];
    h.temporary = true;
    if let Ok(id) = h.add(Profile(Some("codec".into())))
        && let Some(t) = h.tabs.iter_mut().find(|t| t.id == id)
    {
        t.title = "Example Domain".into();
        t.url = "https://example.com/".into();
    }
    s.browser.address.text = "https://example.com/".into();
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}

#[cfg(test)]
#[path = "browser_rest_tests.rs"]
mod browser_rest_tests;

#[cfg(test)]
#[path = "browser_panel_parity_tests.rs"]
mod browser_panel_parity_tests;

#[cfg(test)]
#[path = "browser_panel_port_tests.rs"]
mod browser_panel_port_tests;

/// The frame last applied to one attached native view, in its parent's coordinates.
#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
pub(super) struct NativeFrame(Option<[f64; 4]>);

#[cfg(any(target_os = "macos", test))]
impl NativeFrame {
    pub(super) fn apply(&mut self, next: [f64; 4], set: impl FnOnce([f64; 4])) {
        if self.0 != Some(next) {
            set(next);
            self.0 = Some(next);
        }
    }
}
