use super::*;
use crate::browser::{Command, Host, Profile, Shared};
use std::sync::{Arc, Mutex};
pub(super) struct Panel {
    pub host: Shared,
    pub address: TextEdit,
    pub menu: bool,
    pub initialized: bool,
    pub profile_refresh: Option<std::time::Instant>,
    /// The selected teammate and its folder when the browser's folder was last looked up: another one is looked up at
    /// once, the same one again with the sign-ins list.
    pub workspace_for: Option<(String, Option<String>)>,
    /// How soon the last poll asked to look again ([`BUSY`] or [`RESTING`]).
    pub look_again: Duration,
    /// A single outstanding wake on the window's logical clock (only a Mac has a browser view to wake for).
    #[cfg(any(target_os = "macos", test))]
    look_at: Option<f64>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            host: Arc::new(Mutex::new(Host::default())),
            address: TextEdit::default(),
            menu: false,
            initialized: false,
            profile_refresh: None,
            workspace_for: None,
            look_again: Duration::ZERO,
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
    let l = crate::look::controls::Look::new(p.dark);
    let refusal = locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "browser");
    let open = crate::invariants::lock(&s.browser.host).open && refusal.is_none();
    crate::look::controls::head_toggle(&crate::look::icons::GLOBE, "Browser", "Browser", open, refusal.as_deref())
        .on_press(|s: &mut State| {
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
        .build(l.k)
        .key("browser-toggle")
        .checked(open)
}
fn submit(s: &mut State) {
    let id = crate::invariants::lock(&s.browser.host).active;
    if let Some(id) = id {
        let result =
            crate::invariants::lock(&s.browser.host).navigate(id, &s.browser.address.text, true);
        let mut h = crate::invariants::lock(&s.browser.host);
        h.error = result.err();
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
        crate::browser_tools::install(s.browser.host.clone());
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
    #[cfg(target_os = "macos")]
    match crate::browser_mac::sync(&s.browser.host) {
        Ok(changed) => changed,
        Err(e) => {
            let mut h = crate::invariants::lock(&s.browser.host);
            let changed = h.error.as_ref() != Some(&e);
            h.error = Some(e);
            changed
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}
/// The browser's next look: how soon it must look again, and one wake for it. A Mac's `poll` calls it (elsewhere there
/// is no view to wake for, and `poll` only keeps the host up to date); a window test never reaches it there (no browser
/// view is attached headless), so the browser's own wake test calls it directly, on every platform.
#[cfg(any(target_os = "macos", test))]
pub(super) fn plan_next_look(s: &mut State, tx: &mut Tx) {
    s.browser.look_again = keep_up(s);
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

/// How soon the browser looks again: while it shows or holds tabs, often enough to follow its pages.
const BUSY: Duration = Duration::from_millis(100);
/// Closed with no tabs: a tab an agent opens shows within a second.
const RESTING: Duration = Duration::from_secs(1);

#[cfg(test)]
thread_local! {
    /// Disk lookups `keep_up` made on this thread: the sign-ins list and the folder.
    static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// A test's window, for `attached`.
    static TEST_ATTACHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Keeps the browser's folder, sign-ins list and occlusion up to date, and says when to look again.
fn keep_up(s: &mut State) -> Duration {
    let mut h = crate::invariants::lock(&s.browser.host);
    // Closed with no tabs, with no sign-ins list to keep up with: no page needs the folder or the sign-ins, so a resting
    // window reads nothing for the browser, and looks again only once a second for a tab an agent opened (speed-1).
    if !h.open && h.tabs.is_empty() && h.profiles.is_empty() {
        return RESTING;
    }
    {
        let previous = h.profiles.clone();
        h.data_root = s.data.as_ref().map(|store| store.root().to_path_buf());
        h.namespace = s
            .data
            .as_ref()
            .map(|store| store.root().to_string_lossy().into_owned())
            .unwrap_or_default();
        h.occluded = s.pending_approval.is_some()
            || s.palette_open
            || s.keyboard_sheet.open
            || s.settings_panel.open
            || s.people_panel.open;
        let due = s.browser.profile_refresh.is_none_or(|t| t.elapsed() > Duration::from_secs(1));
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
                Ok(Some(record)) => {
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
                Ok(None) => h.profiles.clear(),
                Err(e) => {
                    h.error = Some(e);
                    h.profiles.clear();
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
            .map(|(t, _)| (t.id.clone(), t.folder.clone()))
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
            h.workspace = selected_conversation(s)
                .and_then(|(t, _)| {
                    s.data
                        .as_ref()
                        .and_then(|store| native::folder_for(t, store.electron()).ok())
                        .or_else(|| {
                            t.folder
                                .as_deref()
                                .filter(|f| !f.is_empty())
                                .map(std::path::PathBuf::from)
                        })
                })
                .or_else(|| {
                    s.home
                        .folder_path
                        .as_deref()
                        .filter(|f| !f.is_empty())
                        .map(std::path::PathBuf::from)
                });
            s.browser.workspace_for = key;
        }
    }
    if h.open || !h.tabs.is_empty() { BUSY } else { RESTING }
}
pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    let h = crate::invariants::lock(&s.browser.host);
    if !h.open {
        return None;
    }
    let active = h.tabs.iter().find(|t| Some(t.id) == h.active);
    let profile = active
        .and_then(|t| t.profile.0.as_ref())
        .and_then(|id| h.profiles.iter().find(|(p, _)| p == id))
        .map(|(_, name)| format!("{name}'s sign-ins"))
        .unwrap_or_else(|| "Isolated session".into());
    let mut out = col()
        .w(440.)
        .shrink()
        .min_w(240.)
        .h_full()
        .fill(p.field)
        .padding(10.)
        .gap(8.)
        .child(
            row()
                .gap(8.)
                .child(text("Browser").color(p.text))
                .child(text(profile).font(type_::LABEL).color(p.muted))
                .child(
                    text("+")
                        .color(p.secondary)
                        .on_press(|s: &mut State| s.browser.menu = !s.browser.menu),
                )
                .child(
                    text("Hide browser")
                        .font(type_::LABEL)
                        .color(p.secondary)
                        .on_press(|s: &mut State| {
                            crate::invariants::lock(&s.browser.host).open = false
                        }),
                ),
        );
    if h.temporary {
        out = out.child(
            text(crate::browser::TEMPORARY_SIGN_INS)
                .font(type_::LABEL)
                .color(p.amber)
                .w_full()
                .wrap(),
        );
    }
    if s.browser.menu {
        let mut menu = col().gap(6.).child(
            text("New tab")
                .color(p.secondary)
                .on_press(|s: &mut State| add(s, Profile(None))),
        );
        for (id, name) in &h.profiles {
            let id = id.clone();
            menu = menu.child(
                text(format!("New tab as {name}"))
                    .font(type_::LABEL)
                    .color(p.secondary)
                    .on_press(move |s: &mut State| add(s, Profile(Some(id.clone())))),
            );
        }
        for teammate in &s.teammates {
            let id = teammate.id.clone();
            let on = h.profiles.iter().any(|(p, _)| p == &id);
            menu = menu.child(
                text(format!(
                    "{} · Own browser sign-ins: {}",
                    teammate.name,
                    if on { "on" } else { "off" }
                ))
                .font(type_::LABEL)
                .color(p.secondary)
                .on_press(move |s: &mut State| {
                    let result = (|| -> Result<(), String> {
                        let store = s.data.as_ref().ok_or("Native data is not ready.")?;
                        let mut record = store.seeded_json(
                            "teammates.json",
                            serde_json::json!({"schemaVersion":1,"teammates":[]}),
                        )?;
                        let entry = record["teammates"]
                            .as_array_mut()
                            .and_then(|a| a.iter_mut().find(|t| t["teammateId"] == id))
                            .ok_or("That teammate is no longer there.")?;
                        if on {
                            if let Some(obj) = entry.as_object_mut() {
                                obj.remove("ownBrowser");
                            }
                        } else {
                            entry["ownBrowser"] = serde_json::json!(true);
                        }
                        store.save_json("teammates.json", &record)
                    })();
                    crate::invariants::lock(&s.browser.host).error = result.err();
                    s.browser.profile_refresh = None;
                }),
            );
        }
        out = out.child(menu);
    }
    let mut tabs = row().gap(8.);
    for tab in &h.tabs {
        let id = tab.id;
        let address = tab.url.clone();
        tabs = tabs.child(
            row()
                .gap(4.)
                .child(
                    text(if tab.loading {
                        "Loading…".into()
                    } else {
                        tab.title.chars().take(25).collect::<String>()
                    })
                    .font(type_::LABEL)
                    .color(if Some(id) == h.active {
                        p.text
                    } else {
                        p.muted
                    })
                    .on_press(move |s: &mut State| {
                        crate::invariants::lock(&s.browser.host).active = Some(id);
                        s.browser.address.text = address.clone();
                    }),
                )
                .child(text("×").color(p.muted).on_press(move |s: &mut State| {
                    crate::invariants::lock(&s.browser.host).close(id)
                })),
        );
    }
    if let Some(profile) = active.and_then(|t| t.profile.0.clone()) {
        out = out.child(
            text("Forget sign-ins")
                .font(type_::LABEL)
                .color(p.secondary)
                .on_press(move |s: &mut State| {
                    crate::invariants::lock(&s.browser.host).forget(Profile(Some(profile.clone())))
                }),
        );
    }
    out = out
        .child(tabs)
        .child(
            row()
                .gap(8.)
                .child(
                    text("Back")
                        .font(type_::LABEL)
                        .color(p.secondary)
                        .on_press(|s: &mut State| command(s, Command::Back)),
                )
                .child(
                    text("Forward")
                        .font(type_::LABEL)
                        .color(p.secondary)
                        .on_press(|s: &mut State| command(s, Command::Forward)),
                )
                .child(
                    text(if active.is_some_and(|t| t.loading) {
                        "Stop"
                    } else {
                        "Reload"
                    })
                    .font(type_::LABEL)
                    .color(p.secondary)
                    .on_press(|s: &mut State| {
                        let loading = {
                            let h = crate::invariants::lock(&s.browser.host);
                            h.tabs.iter().any(|t| Some(t.id) == h.active && t.loading)
                        };
                        command(
                            s,
                            if loading {
                                Command::Stop
                            } else {
                                Command::Reload
                            },
                        );
                    }),
                ),
        )
        .child(
            row()
                .gap(6.)
                .child(
                    text_input(&s.browser.address, type_::BODY)
                        .key("browser-address")
                        .grow(1.)
                        .color(p.text)
                        .placeholder("Enter a web address or localhost URL", p.muted)
                        .padding(8.)
                        .fill(p.raised)
                        .on_edit(|s: &mut State| &mut s.browser.address)
                        .on_input_key(|s: &mut State, key: &KeyEvent, _: &mut Tx| {
                            if key.key == Key::Enter {
                                submit(s);
                                true
                            } else {
                                false
                            }
                        }),
                )
                .child(
                    text("Go")
                        .font(type_::LABEL)
                        .color(p.secondary)
                        .on_press(submit),
                )
                .child(crate::page_points_ui::point_button(crate::page_points_ui::control_of(&h, s), p)),
        );
    if let Some(error) = h.error.as_ref().or(h.refusal.as_ref()) {
        out = out.child(
            text(error.clone())
                .color(p.red)
                .font(type_::LABEL)
                .w_full()
                .wrap(),
        );
    }
    if active.is_some_and(|t| t.url.starts_with("locust-page:")) {
        out = out.child(
            text("Local preview · web requests are blocked")
                .font(type_::LABEL)
                .color(p.muted),
        );
    }
    let mut viewport = col()
        .key("browser-viewport")
        .grow(1.)
        .w_full()
        .fill(p.bg)
        .on_layout(|s: &mut State, r| crate::invariants::lock(&s.browser.host).rect = r);
    if s.demo {
        viewport=viewport.padding(20.).gap(12.).child(text("Example Domain").color(p.text)).child(text("This region is reserved for the native web page. Headless scenes show panel chrome only.").font(type_::LABEL).color(p.muted).w_full().wrap());
    } else if active.is_none_or(|t| t.url.is_empty()) {
        viewport = viewport.padding(20.).child(
            text("Open a page to browse here.")
                .color(p.muted)
                .w_full()
                .wrap(),
        );
    }
    Some(out.child(viewport))
}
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
