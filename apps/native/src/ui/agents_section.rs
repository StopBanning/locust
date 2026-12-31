//! Settings › AI agents › "AI agents & accounts" (Electron `Screens.tsx`, the runtimes page): each AI agent this Mac
//! has, its tag, its version, and what to do when it is not ready. The words come from `locust_core::agents`, held to
//! Electron's own answers.
//!
//! A row npm installs carries Install, running the line it shows (runtime-installer.ts); a row to sign in carries Sign
//! in. Each line stays on the row with Copy, to run by hand.
//!
//! Codex and Copilot, which npm installs and never updates, are kept current (runtime-updates.ts, core
//! `agent_updates`): the row says a newer version is out and what it waits for, offers Update, and says how an update
//! ended; a switch below the rows turns updating on its own on or off. All of it runs in jobs off the window's thread:
//! drawing reads memory only.

use super::*;
use locust_core::agent_updates as updates;
use locust_core::agents::{self, Found, RowStatus};
use locust_core::discovery_service;
use locust_core::runtime_order::{RuntimeEntry, keep_what_was_known, runtime_list_order};

pub(super) const HEADING: &str = "AI agents & accounts";
/// The lede (Screens.tsx), naming this computer as the machine names itself.
fn lede() -> String {
    format!("Each AI agent starts with this {}'s sign-in.", locust_core::machine_words::this_machine().computer)
}
/// Electron's word for word: the row has its Install button now (`install_part`).
const NONE_INSTALLED: &str = "None of these are on this machine yet. The quickest start is OpenCode: press its Install, no account, and its free model runs as soon as it is there. The others below are worth adding when you want a stronger model, and each needs its own sign-in.";
fn checking() -> String {
    format!("Checking each AI agent on this {}…", locust_core::machine_words::this_machine().computer)
}

/// What an Agent Client Protocol agent said it can do, in Electron's words (`agentCapabilities.ts` `LINES`).
const ABILITY_LINES: [(&str, &str); 6] = [
    ("continuesSessions", "Can continue an earlier session"),
    ("images", "Takes pictures in a message"),
    ("audio", "Takes sound in a message"),
    ("embeddedContext", "Takes a file\u{2019}s contents in a message"),
    ("mcpOverHttp", "Connects to connectors over the web (HTTP)"),
    ("mcpOverSse", "Connects to connectors over SSE"),
];

/// `agentCapabilityLines`: each thing the agent said, as a plain yes or no.
pub(super) fn ability_lines(said: &serde_json::Value) -> Vec<String> {
    ABILITY_LINES.iter().map(|(key, label)| format!("{label}: {}", if said[*key] == true { "yes" } else { "no" })).collect()
}

/// `agentCapabilityHeading`: the agent's own word, and when it said it, in whole days since (`Date.parse` reads an
/// ISO time or a bare date, which is midnight UTC).
pub(super) fn ability_heading(name: &str, said: &serde_json::Value, now: chrono::DateTime<chrono::Utc>) -> String {
    let told = said["toldAt"].as_str().and_then(|t| {
        chrono::DateTime::parse_from_rfc3339(t)
            .map(|at| at.with_timezone(&chrono::Utc))
            .ok()
            .or_else(|| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)).map(|at| at.and_utc()))
    });
    let when = match told.map(|at| (now - at).num_milliseconds().div_euclid(86_400_000)) {
        None => "at its last run".to_owned(),
        Some(..=0) => "today".to_owned(),
        Some(1) => "yesterday".to_owned(),
        Some(days) => format!("{days} days ago"),
    };
    format!("What {name} said it can do ({when}):")
}

/// Ask every agent again, in the background. Tests never run real agents: they set the results themselves.
pub(super) fn request(s: &mut State) {
    if !s.limits_job.is_pending() && let Some(store) = &s.data {
        s.limits_job.request_opt(store.clone(), |store| {
            let limited = locust_core::limits::limited_runtimes(&store);
            (!limited.is_empty()
                || !cfg!(test)
                || store.root().join("mission-ledger").exists()
                || store.electron().join("mission-ledger").exists())
                .then_some(limited)
        });
    }
    let now = chrono::Utc::now().timestamp_millis();
    s.limited_runtimes.retain(|_, said| {
        !locust_core::limits::limit_has_reset(said, now)
    });
    let Some(service) = discovery() else { return };
    if !s.settings_panel.agents_job.is_pending() {
        s.settings_panel.agents_check_open = true;
        let first_start = opencode_first_start();
        s.settings_panel.agents_job.request((service, first_start), |(service, first_start)| {
            // Whether npm can run is asked with the agents, off the window's thread, and remembered (npm_check).
            #[cfg(not(test))]
            locust_core::npm_check::this_machine().present();
            let answer = service.get();
            // OpenCode's first-start set-up, as the window finds it ready, not when a turn starts (index.ts:4771).
            if let (Ok(found), Some(first_start)) = (&answer, &first_start) {
                locust_core::opencode_first_start::after_discovery(found, first_start);
            }
            answer
        });
    }
}

#[cfg(test)]
thread_local! {
    static DISCOVERY_STAND_IN: std::cell::Cell<Option<&'static discovery_service::DiscoveryService>> = const { std::cell::Cell::new(None) };
}

/// A window test's own discovery, on fakes, for this test's thread only. With none, a test asks no agent at all.
#[cfg(test)]
pub(super) fn use_discovery(service: discovery_service::DiscoveryService) -> &'static discovery_service::DiscoveryService {
    let service: &'static discovery_service::DiscoveryService = Box::leak(Box::new(service));
    DISCOVERY_STAND_IN.with(|c| c.set(Some(service)));
    service
}

#[cfg(test)]
thread_local! {
    static FIRST_START_STAND_IN: std::cell::RefCell<Option<std::sync::Arc<locust_core::opencode_first_start::OpenCodeFirstStart>>> = const { std::cell::RefCell::new(None) };
}

/// A window test's own OpenCode set-up, on fakes, for this test's thread only. With none, a test sets nothing up.
#[cfg(test)]
pub(super) fn use_opencode_first_start(first_start: locust_core::opencode_first_start::OpenCodeFirstStart) {
    FIRST_START_STAND_IN.with(|c| *c.borrow_mut() = Some(std::sync::Arc::new(first_start)));
}

/// OpenCode's first-start set-up (opencode-first-start.ts), which a discovery answer may start.
#[cfg(test)]
fn opencode_first_start() -> Option<std::sync::Arc<locust_core::opencode_first_start::OpenCodeFirstStart>> {
    FIRST_START_STAND_IN.with(|c| c.borrow().clone())
}

#[cfg(not(test))]
fn opencode_first_start() -> Option<std::sync::Arc<locust_core::opencode_first_start::OpenCodeFirstStart>> {
    Some(locust_core::opencode_first_start::shared())
}

/// The agents' answer as the window asks for it (runtime-discovery.ts): shared while a sweep runs, reused briefly.
#[cfg(test)]
fn discovery() -> Option<&'static discovery_service::DiscoveryService> {
    DISCOVERY_STAND_IN.with(|c| c.get())
}

#[cfg(not(test))]
fn discovery() -> Option<&'static discovery_service::DiscoveryService> {
    Some(discovery_service::shared())
}

/// Something changed on the machine: the next ask is a new sweep, not the short-lived answer.
fn invalidate() {
    if let Some(service) = discovery() {
        locust_core::runtime::apple::ask_again();
        service.invalidate();
    }
}

/// App.tsx `readAgainIfStale` and the late watch: an agent whose late check finished, still drawn as being checked,
/// is read back from the held answer -- once per finish, with no new check, and past giving up, since this answer is
/// exactly the end of that wait.
fn read_late_answers(s: &mut State) -> bool {
    let Some(service) = discovery() else { return false };
    s.settings_panel.agents_finished.extend(service.take_finished());
    let Some(list) = s.settings_panel.agents.as_deref() else { return false };
    let stale = agents::stale_checking(list, &s.settings_panel.agents_finished);
    if stale.is_empty() {
        return false;
    }
    for id in &stale {
        s.settings_panel.agents_finished.remove(id);
    }
    let Some(held) = service.held() else { return false };
    // Only the checks that finished late have new evidence. Other rows in this
    // sweep may predate a successful turn.
    let kept = keep_known(list, held.into_iter().filter(|row| stale.contains(&row.id)).collect());
    let kept = list.iter().map(|row| kept.iter().find(|fresh| fresh.id == row.id).unwrap_or(row).clone()).collect();
    land_discovery(s, kept);
    true
}

/// How long the window waits before asking agents again (App.tsx `RUNTIME_RECHECK_MS`).
pub(super) const RECHECK: std::time::Duration = std::time::Duration::from_secs(15);
/// Sweeps before the window stops asking an agent that will not answer (App.tsx `SWEEPS_BEFORE_GIVING_UP`).
pub(super) const SWEEPS_BEFORE_GIVING_UP: u8 = 4;

/// Check again: ask now, npm as well, with the give-up budget back in full (App.tsx `resetDiscoveryBudget`).
fn check_again(s: &mut State) {
    forget_npm();
    s.settings_panel.agent_sweeps = 0;
    s.settings_panel.agents_gave_up = false;
    s.settings_panel.agents_recheck.cancel();
    invalidate();
    request(s);
}

/// An installed agent whose check came back without an answer. One whose check is still RUNNING is not that (App.tsx,
/// 0.639): its own finish brings the answer, and counting it spent the give-up budget on a check that was only slow.
fn still_checking(agents: &[Found]) -> bool {
    agents.iter().any(|f| f.installed && !f.checking && matches!(f.status, agents::Probe::ProbeFailed | agents::Probe::Offline))
}

/// One sweep answered: ask again in a while while an agent is still unanswered, and stop after the budget, so the
/// screen stops saying "checking" and offers a way past an agent that will never answer.
fn after_a_sweep(s: &mut State) {
    let p = &mut s.settings_panel;
    p.agent_sweeps = p.agent_sweeps.saturating_add(1);
    if p.agents_gave_up || !still_checking(p.agents.as_deref().unwrap_or(&[])) {
        return;
    }
    if p.agent_sweeps >= SWEEPS_BEFORE_GIVING_UP {
        p.agents_gave_up = true;
        return;
    }
    arm_recheck(s);
}

#[cfg(test)]
thread_local! {
    static RECHECK_CLOCK: std::cell::RefCell<Option<Box<dyn FnOnce(std::time::Duration) + Send>>> =
        std::cell::RefCell::new(None);
}

fn arm_recheck(s: &mut State) {
    if s.settings_panel.agents_gave_up || s.settings_panel.agents_recheck.is_pending() {
        return;
    }
    #[cfg(not(test))]
    s.settings_panel.agents_recheck.request((), |()| std::thread::sleep(RECHECK));
    #[cfg(test)]
    if let Some(clock) = RECHECK_CLOCK.with(|clock| clock.borrow_mut().take()) {
        s.settings_panel.agents_recheck.request(RECHECK, clock);
    }
}

/// Composer.tsx:1195–1221. Only a successful discovery can say nothing
/// is installed; a failed or pending one retains its last known answer.
fn land_discovery(s: &mut State, found: Vec<Found>) {
    s.nothing_installed = !found.iter().any(|agent| agent.installed);
    if brings_models(s.settings_panel.agents.as_deref().unwrap_or(&[]), &found) {
        // Its models were read before it could list them, and are kept for ten minutes.
        locust_core::models::refresh_next_catalog_read();
        crate::settings_panel::own_agents_section::models_changed(s);
    }
    s.settings_panel.agents = Some(found);
}

/// Whether an agent that was known not to be connected now is, or runs another version than before: its models are not
/// the ones listed earlier.
fn brings_models(before: &[Found], now: &[Found]) -> bool {
    now.iter().filter(|f| agents::connected(f)).any(|f| before.iter().find(|old| old.id == f.id)
        .is_some_and(|old| !old.checking && (!agents::connected(old) || old.version != f.version)))
}

pub(super) fn completed_turn(s: &mut State, runtime: &str, route: &str, cloud: bool) -> bool {
    // A cloud computer, an added account or an added ACP agent cannot prove the local sign-in.
    if cloud || locust_core::agent_accounts::account_from_route(route).is_some()
        || agents::display_name_of(runtime).is_empty()
    {
        return false;
    }
    if s.settings_panel.agents_check_open {
        s.settings_panel.agents_completed_during_check.insert(runtime.to_owned());
    }
    s.agents_install.turned_since_asked.insert(runtime.to_owned());
    let list = s.settings_panel.agents.get_or_insert_with(Vec::new);
    let changed = mark_turn_ready(list, runtime);
    s.nothing_installed = false;
    changed
}

fn mark_turn_ready(list: &mut Vec<Found>, runtime: &str) -> bool {
    if let Some(row) = list.iter_mut().find(|row| row.id == runtime) {
        let before = row.clone();
        agents::ready_after_turn(row);
        return before != *row;
    }
    let mut row = agents::pending_found(runtime, agents::display_name_of(runtime));
    agents::ready_after_turn(&mut row);
    list.push(row);
    true
}

/// The background check's answer, when it lands; and an install's latest line and its end.
pub(super) fn poll(s: &mut State) -> bool {
    if s.settings_panel.agents_recheck.take().is_some() && !s.settings_panel.agents_gave_up {
        request(s);
    }
    let answer = s.settings_panel.agents_job.take();
    if answer.is_some() { s.settings_panel.agents_check_open = false; }
    let mut changed = match answer {
        Some(Ok(found)) => {
            s.settings_panel.agents_discovery_error = false;
            // A re-check does not make the list go backwards (App.tsx: `keepWhatWasKnown(held, response.runtimes)`).
            let mut kept = keep_known(s.settings_panel.agents.as_deref().unwrap_or(&[]), found);
            for runtime in s.settings_panel.agents_completed_during_check.drain() {
                mark_turn_ready(&mut kept, &runtime);
            }
            land_discovery(s, kept);
            note_signed_in(s);
            after_a_sweep(s);
            true
        }
        Some(Err(_)) => {
            // Keep prior readings and never pass internal error details to the box (Composer.tsx:1181–1182).
            s.settings_panel.agents_discovery_error = true;
            s.settings_panel.agents_completed_during_check.clear();
            arm_recheck(s);
            true
        }
        None => false,
    };
    changed |= poll_sign_in(s);
    changed |= poll_asked_alone(s);
    changed |= check_vendor_return(s);
    changed |= read_late_answers(s);
    changed |= crate::settings_panel::own_agents_section::poll(s);
    read_artifacts(s);
    if let Some(found) = s.settings_panel.artifacts_job.take() {
        s.settings_panel.artifacts = found;
        changed = true;
    }
    changed |= poll_setup_notes(s);
    if let Some((key, setup)) = s.settings_panel.setup_job.take()
        && setup_key(s).as_ref() == Some(&key) {
        s.settings_panel.setup = setup;
        s.settings_panel.setup_receipt_for = Some(key);
        changed = true;
    }
    read_setup(s);
    let latest = s.agents_install.line.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if latest != s.agents_install.shown {
        s.agents_install.shown = latest;
        changed = true;
    }
    {
        let log=s.agents_install.log.lock().unwrap_or_else(|e|e.into_inner());
        if log.revision!=s.agents_install.log_revision {
            s.agents_install.log_revision=log.revision;
            s.agents_install.shown_log=log.lines.iter().cloned().collect();
            changed=true;
        }
    }
    changed |= poll_updates(s);
    if s.agents_install.clock.take().is_some()
        && let Some(started) = s.agents_install.started
        && s.agents_install_job.is_pending()
    {
        s.agents_install.elapsed = started.elapsed().as_secs();
        s.agents_install.arm_clock();
        changed = true;
    }
    if let Some((id, outcome)) = s.agents_install_job.take() {
        let installed = outcome.is_ok();
        // An install finishing is the one moment npm's answer can have changed: the next sweep asks it again. One that
        // failed starts no sweep, and brought no npm: "not here", forgotten, sent the next Install to npm all the same.
        if installed || !npm_missing() { forget_npm(); }
        s.agents_install.clock.cancel();
        s.agents_install.started = None;
        s.agents_install.outcome = Some((id, outcome));
        // Installed: discovery looks again, and the row moves on to Sign in or ready.
        if installed {
            invalidate();
            request(s);
        }
        changed = true;
    }
    changed | crate::agent_accounts_card::reconcile_mounts(s)
}

#[cfg(test)]
thread_local! {
    static HOME_STAND_IN: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// A window test's own home folder, for this test's thread only. With none, a test reads no one's CLI folders.
#[cfg(test)]
pub(super) fn use_home(home: std::path::PathBuf) {
    HOME_STAND_IN.with(|c| *c.borrow_mut() = Some(home));
}

#[cfg(test)]
fn home() -> Option<std::path::PathBuf> {
    HOME_STAND_IN.with(|c| c.borrow().clone())
}

#[cfg(not(test))]
fn home() -> Option<std::path::PathBuf> {
    locust_core::home_folder::path()
}

/// What the agents have of their own (App.tsx's `listRuntimeArtifacts`), read again whenever which agents are ready or
/// signed out changes -- not on every sweep -- off the window's thread.
fn read_artifacts(s: &mut State) {
    let Some(found) = s.settings_panel.agents.as_deref() else { return };
    let listed = locust_core::runtime_artifacts::listed_runtimes(found);
    if s.settings_panel.artifacts_for.as_ref() == Some(&listed) || s.settings_panel.artifacts_job.is_pending() {
        return;
    }
    let Some(home) = home() else { return };
    s.settings_panel.artifacts_for = Some(listed.clone());
    s.settings_panel.artifacts_job.request((listed, home), |(listed, home)| {
        let installed: Vec<&str> = listed.iter().map(String::as_str).collect();
        locust_core::runtime_artifacts::read_runtime_artifacts(&installed, &home)
    });
}

type SetupNotes = std::collections::BTreeMap<String, Vec<String>>;
type SetupNotesKey = (std::path::PathBuf, std::path::PathBuf, u64);

#[derive(Default)]
pub(super) struct SetupNotesJob {
    pub(super) history: u64,
    job: Latest<(SetupNotesKey, SetupNotes)>,
    requested: Option<SetupNotesKey>,
    notes: SetupNotes,
    cache: std::sync::Arc<std::sync::Mutex<locust_core::setup_notes::LedgerNotes>>,
}

impl SetupNotesJob {
    pub(super) fn set_waker(&self, waker: rune::Waker) {
        self.job.set_waker(waker);
    }
}

fn poll_setup_notes(s: &mut State) -> bool {
    let current = s.data.as_ref().map(|store| (
        store.root().to_path_buf(), store.electron().to_path_buf(), s.agent_setup_notes.history,
    ));
    let showing = crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::Runtimes)
        && crate::pages::is(s, crate::pages::Page::Settings);
    let notes = &mut s.agent_setup_notes;
    let mut changed = false;
    if notes.requested.as_ref().map(|key| (&key.0, &key.1)) != current.as_ref().map(|key| (&key.0, &key.1)) {
        changed = !notes.notes.is_empty();
        notes.notes.clear();
    }
    if let Some((key, answer)) = notes.job.take()
        && Some(&key) == current.as_ref()
    {
        changed |= notes.notes != answer;
        notes.notes = answer;
    }
    if let (Some(key), Some(store)) = (current, s.data.as_ref())
        && notes.requested.as_ref() != Some(&key)
        && showing
    {
        let runs: Vec<_> = s.ledger_summaries.values()
            .map(|run| (run.mission_id.clone(), run.runtime.clone(), run.created_at.clone()))
            .collect();
        notes.requested = Some(key.clone());
        let cache = notes.cache.clone();
        notes.job.request((key, store.clone(), runs), move |(key, store, runs)| {
            let answer = locust_core::invariants::lock(&cache).read(&store, runs);
            (key, answer)
        });
    }
    changed
}

/// What each agent has set up for itself (App.tsx's `readRuntimeSetup`, with the project folder when one is chosen):
/// read again when the folder or the agents that are ready or signed out change, off the window's thread.
fn setup_key(s: &State) -> Option<(Option<String>, Vec<String>)> {
    let found = s.settings_panel.agents.as_deref()?;
    let listed = locust_core::runtime_artifacts::listed_runtimes(found);
    let folder = s.home.folder_path.as_deref().map(str::trim).filter(|p| !p.is_empty()).map(str::to_owned);
    Some((folder, listed))
}

fn read_setup(s: &mut State) {
    let Some(wanted) = setup_key(s) else { return };
    if s.settings_panel.setup_for.as_ref() == Some(&wanted) || s.settings_panel.setup_job.is_pending() {
        return;
    }
    let Some(home) = home() else { return };
    s.settings_panel.setup_for = Some(wanted.clone());
    s.settings_panel.setup_job.request((wanted, home), |(key, home)| {
        use locust_core::runtime_setup::{SetupOptions, list_from_disk, read_from_disk, read_runtime_setup};
        let result = read_runtime_setup(&SetupOptions { workspace: key.0.as_deref().map(std::path::PathBuf::from), home, read: &read_from_disk, list: &list_from_disk });
        (key, result)
    });
}

/// Screens.tsx's `RuntimeSetupLine` under one agent: its connectors, hooks, skills and agents, with each file read on
/// hover. Nothing for an agent the read does not cover.
fn setup_part(s: &State, l: &crate::look::controls::Look, f: &Found) -> Option<El> {
    use locust_core::runtime_setup::{setup_line, setup_title};
    let current = s.home.folder_path.as_deref().map(str::trim).filter(|p| !p.is_empty());
    let (folder, _) = s.settings_panel.setup_receipt_for.as_ref()?;
    if folder.as_deref() != current { return None; }
    let setup = s.settings_panel.setup.get(&f.id)?;
    Some(text(setup_line(setup)).font(l.ty.body).color(l.c("text-secondary")).wrap().key(format!("agents-setup-{}", f.id)).help(setup_title(setup)))
}

/// CliArtifacts.tsx under one agent: folded, with what is inside counted on the fold; open, the note and each one with
/// the tail of where it lives. Nothing when the agent has none.
fn artifacts_part(s: &State, l: &crate::look::controls::Look, f: &Found) -> Option<El> {
    use locust_core::runtime_artifacts::{LISTS_NOT_RUNS, fold_line, path_tail};
    let mine: Vec<&locust_core::runtime_artifacts::RuntimeArtifact> = s.settings_panel.artifacts.iter().filter(|a| a.runtime == f.id).collect();
    if mine.is_empty() {
        return None;
    }
    let open = s.settings_panel.artifacts_open.contains(&f.id);
    let id = f.id.clone();
    let keyboard_id = id.clone();
    let toggle = |s: &mut State, id: &str| {
        // A stale press after discovery withdrew the row must not mark an absent inventory open.
        if !s.settings_panel.artifacts.iter().any(|a| a.runtime == id) {
            return;
        }
        if !s.settings_panel.artifacts_open.remove(id) {
            s.settings_panel.artifacts_open.insert(id.to_owned());
        }
    };
    let words = fold_line(&mine);
    let secondary = l.c("text-secondary");
    let muted = l.c("text-muted");
    let section_label = type_::FACT_LABEL.lh(type_::FACT_LABEL.size * type_::LEADING);
    // The Settings scope wins on the fold's size (shell.css:13169–13175); the note and kind
    // use the later unscoped 12px rule. All three inherit the UI face and keep its 600 weight.
    let summary_font = type_::TITLE.lh(type_::TITLE.size * type_::LEADING);
    // CliArtifacts.tsx:39–55 and shell.css:25913–25953. The final declaration also makes the
    // original hover colour (shell.css:2958–2960) the resting colour, so there is no paint change on hover.
    let summary = row().gap(6.0).center_y().self_start().cursor(rune::Cursor::Pointer)
        .key(format!("agents-artifacts-fold-{}", f.id)).role("button").label(words.clone())
        .expanded(open).focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(text("›").font(summary_font).w(10.0).color(secondary)
            .key(format!("agents-artifacts-arrow-{}", f.id))
            .rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })
            .rotate_motion(rune::Curve::tween(crate::look::motion::CLI_ARTIFACTS_DISCLOSURE_SECONDS, rune::Easing::EASE))
            .a11y_hidden())
        .child(text(words).key("artifact-summary-words").font(summary_font).color(secondary))
        .on_press(move |s: &mut State| toggle(s, &id))
        .on_key(move |s: &mut State, event, tx| {
            if event.key != rune::Key::Enter || event.mods != rune::Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                toggle(s, &keyboard_id);
            }
            true
        });
    // The surrounding Native column already adds 4px; the details starts 8px below its previous line
    // and reserves 16px on the right (shell.css:2919–2926). Nothing may extend past this block.
    let row_pad = l.t.px("space-2");
    let row_gap = l.t.px("space-4");
    let part = col().w_full().min_w(0.0).mt(row_gap - row_pad).pr(l.t.px("space-6"))
        .layout_motion(rune::Curve::Instant)
        .clip_rounded(crate::look::shape::CLI_ARTIFACTS_OVERFLOW_CLIP).key(format!("agents-artifacts-{}", f.id)).child(summary);
    if !open {
        return Some(part);
    }
    // Opening <details> changes the rows at once; only the pseudo-element rotates (shell.css:2947–2956).
    let mut body = col().w_full().instant_changes().transition(rune::Transition::none())
        .key(format!("agents-artifacts-body-{}", f.id))
        .child(text(LISTS_NOT_RUNS).font(section_label).color(secondary).mb(row_pad)
        .key("artifact-note"));
    // CSS ch is the advance of a zero in the element's own font (shell.css:2978–2986,3008–3017).
    let kind_width = rune::text::measure("00000000", &[], section_label, None).0;
    let path_font = type_::CLI_ARTIFACT_PATH;
    let path_width = rune::text::measure("000000000000000000000000", &[], path_font, None).0;
    for (i, entry) in mine.into_iter().enumerate() {
        let mut line = row().w_full().gap(row_gap).py(row_pad).items_baseline().key(format!("artifact-row-{i}"))
            .child(text(entry.kind).font(section_label).color(secondary).min_w(kind_width).key("artifact-kind"))
            .child(text(entry.name.clone()).font(l.ty.control.lh(l.ty.control.size * type_::LEADING))
                .color(secondary).key("artifact-name"));
        if let Some(description) = &entry.description {
            line = line.child(text(description.clone()).font(type_::BODY).color(muted)
                .grow(1.0).shrink().truncate().key("artifact-description"));
        }
        body = body.child(line.child(text(path_tail(&entry.path)).font(path_font).color(muted).opacity(0.75)
            .max_w(path_width).align(rune::Align::End).truncate().shrink_weight(0.0).key("artifact-path")
            .help(entry.path.display().to_string())));
    }
    Some(part.child(body))
}

/// What the keeping-current service is doing, as the window last saw it.
pub(super) struct Keeping {
    /// The service: None in a copy that never updates the machine's agents, and before the first poll decides.
    service: Option<std::sync::Arc<updates::Updates>>,
    /// Decided once: whether this launch may change the machine's agents (Electron's `heldHere`).
    decided: bool,
    pub held_here: bool,
    /// The saved file has been read: before that the switch does not know which way it is.
    read: bool,
    pub state: updates::State,
    /// Each kept agent's one line, worded when the state changed, so drawing never asks the clock.
    pub lines: std::collections::BTreeMap<String, String>,
    launched: std::time::Instant,
    last_tick: Option<std::time::Instant>,
}

impl Default for Keeping {
    fn default() -> Self {
        Keeping { service: None, decided: false, held_here: false, read: false, state: updates::State::default(), lines: Default::default(), launched: std::time::Instant::now(), last_tick: None }
    }
}

/// The service's answer to a job.
pub(super) type UpdatesAnswer = updates::State;

#[derive(Clone)]
enum Job {
    /// Read the saved file.
    Read,
    /// Look if a look is due, then update what is behind and not in use.
    Tick,
    /// The person pressed Update on this agent's row.
    Press(String),
    /// The person turned the switch.
    Automatic(bool),
}

#[cfg(test)]
thread_local! {
    static UPDATES_STAND_IN: std::cell::RefCell<Option<std::sync::Arc<updates::Updates>>> = const { std::cell::RefCell::new(None) };
}

/// A window test's own service, on fakes, for this test's thread only: no other window test sees it, and with none the
/// window has no service at all and no process or network is touched.
#[cfg(test)]
pub(super) fn use_updates(service: std::sync::Arc<updates::Updates>) {
    UPDATES_STAND_IN.with(|c| *c.borrow_mut() = Some(service));
}

#[cfg(test)]
fn make_service(_s: &State) -> Option<std::sync::Arc<updates::Updates>> {
    UPDATES_STAND_IN.with(|c| c.borrow().clone())
}

#[cfg(not(test))]
fn make_service(s: &State) -> Option<std::sync::Arc<updates::Updates>> {
    let root = s.data.as_ref()?.root().to_path_buf();
    Some(std::sync::Arc::new(updates::Updates::new(Box::new(updates::Machine::new(&root)))))
}

/// Whether this launch may change the machine's agents (mayUpdateAgents): the installed app only, never a scripted
/// launch. In a test, only with a stand-in service.
fn may_update() -> bool {
    if cfg!(test) {
        return true;
    }
    let args: Vec<String> = std::env::args().collect();
    updates::may_update_agents(&args, &|k| std::env::var(k).ok(), crate::os_hosts::packaged())
}

/// The first look waits until the app has been up a while, never on the way up.
fn first_look_after() -> std::time::Duration {
    if cfg!(test) { std::time::Duration::ZERO } else { std::time::Duration::from_millis(updates::FIRST_LOOK_AFTER_MS) }
}

fn word_lines(k: &mut Keeping) {
    let now = chrono::Local::now();
    k.lines = k.state.agents.iter().filter_map(|v| updates::update_line(Some(v), now).map(|line| (v.runtime.clone(), line))).collect();
}

fn start(s: &mut State, job: Job) {
    let Some(service) = s.agent_updates.service.clone() else { return };
    if s.agent_updates_job.is_pending() {
        return;
    }
    s.agent_updates_job.request((service, job), |(service, job)| match job {
        Job::Read => service.state(),
        Job::Tick => {
            service.tick();
            service.state()
        }
        Job::Press(id) => service.update_now(&id),
        Job::Automatic(on) => service.set_automatic(on),
    });
}

/// The service's answers and its clock: the first look 45 s after launch, then each hour (a look goes to the network only
/// when six hours have passed). Memory only; every read, process and install is in a job.
fn poll_updates(s: &mut State) -> bool {
    let decided_now = !s.agent_updates.decided;
    if decided_now {
        s.agent_updates.decided = true;
        if may_update() {
            s.agent_updates.service = make_service(s);
        }
        s.agent_updates.held_here = s.agent_updates.service.is_none();
    }
    let Some(service) = s.agent_updates.service.clone() else {
        // A visible Settings section needs to repaint; other pages will draw the held note when opened.
        return decided_now
            && crate::pages::is(s, crate::pages::Page::Settings)
            && s.settings_panel.page == crate::settings_pages::SettingsPageId::from_str("runtimes")
            && s.settings_panel.agents.is_some();
    };
    let mut changed = false;
    if let Some(state) = s.agent_updates_job.take() {
        s.agent_updates.read = true;
        s.agent_updates.state = state;
        word_lines(&mut s.agent_updates);
        // An agent was updated: the machine is asked again, so the row's version and the models move on.
        if service.take_updated() {
            invalidate();
            request(s);
        }
        changed = true;
    } else if s.agent_updates_job.is_pending() {
        // What the service shows meanwhile ("Updating to ..."), from its memory.
        let seen = service.peek();
        if seen != s.agent_updates.state {
            s.agent_updates.state = seen;
            word_lines(&mut s.agent_updates);
            changed = true;
        }
    }
    if !s.agent_updates_job.is_pending() {
        let k = &s.agent_updates;
        let due = match k.last_tick {
            None => k.launched.elapsed() >= first_look_after(),
            Some(t) => t.elapsed().as_millis() as u64 >= updates::TICK_EVERY_MS,
        };
        if !k.read {
            start(s, Job::Read);
        } else if due {
            s.agent_updates.last_tick = Some(std::time::Instant::now());
            start(s, Job::Tick);
        }
    }
    changed
}

fn press_update(s: &mut State, id: String) {
    start(s, Job::Press(id));
}

fn turn_automatic(s: &mut State) {
    let on = !s.agent_updates.state.automatic;
    start(s, Job::Automatic(on));
}

/// The sole .lc-settingrow in each .lc-settingrows group (Screens.tsx:2514–2552,
/// shell.css:12584–12596,25775–25798). In the page's first section the group
/// gets the late inset-box treatment (25880–25895): 2px top/bottom, 16px sides,
/// 10px below. Leave the row's 44px minimum and 11px vertical padding inside.
fn agent_setting_receipt(l: &crate::look::controls::Look, key: &str, content: El) -> El {
    let row = row().key(key.to_owned()).w_full().min_h(44.0).py(11.0).center_y()
        // The area between the two 11px paddings is at least 22px high.
        // A zero-width strut keeps that measure even with a short line or switch;
        // the actual content can still grow when its words wrap.
        .child(el().size(0.0,22.0).a11y_hidden())
        .child(content.grow(1.0).shrink().min_w(0.0));
    crate::settings_panel::components::settings_box(l, &format!("{key}-box"), row).py(2.0).mb(10.0)
}

/// Below the rows: the switch with its sentence, or -- in a copy that is not the installed Locust -- why there is none.
fn keep_current(s: &State, l: &crate::look::controls::Look, for_home: bool) -> Option<El> {
    let k = &s.agent_updates;
    if !k.decided {
        return None;
    }
    if k.held_here {
        // The Native-only Home extension remains as drawn; the referee's
        // first-section Settings box rule does not apply there.
        if for_home {
            return Some(text(updates::HELD_HERE_NOTE.to_owned()).font(l.ty.body).color(l.c("text-secondary")).wrap().key("agents-held-here"));
        }
        return Some(agent_setting_receipt(l, "agents-held-row", row().gap(16.0).center_y()
            .child(text(updates::HELD_HERE_NOTE.to_owned()).font(type_::BODY.lh(type_::BODY.size * 1.42)).color(l.c("text-primary")).wrap().grow(1.0).shrink().key("agents-held-here"))));
    }
    if !k.read {
        return None;
    }
    let on = k.state.automatic;
    if for_home {
        return Some(row().w_full().gap(12.0).center_y()
            .child(text(updates::keep_current_note(on).to_owned()).font(l.ty.body).color(l.c("text-secondary")).wrap().grow(1.0).shrink().key("agents-keep-current-note"))
            .child(crate::look::controls::switch(l, on, "Update Codex CLI and Copilot CLI on their own", s.agent_updates_job.is_pending()).key("agents-keep-current").on_press(turn_automatic)));
    }
    Some(
        agent_setting_receipt(l, "agents-keep-current-row", row().gap(16.0).center_y()
            .child(text(updates::keep_current_note(on).to_owned()).font(type_::BODY.lh(type_::BODY.size * 1.42)).color(l.c("text-primary")).wrap().grow(1.0).shrink().key("agents-keep-current-note"))
            .child(crate::look::controls::switch(l, on, "Update Codex CLI and Copilot CLI on their own", s.agent_updates_job.is_pending()).key("agents-keep-current").on_press(turn_automatic))),
    )
}

/// The agent being installed from its row (Electron's InstallButton state).
#[derive(Default)]
pub(super) struct Installing {
    pub id: Option<String>,
    /// npm's latest line, written by the install's thread.
    pub line: std::sync::Arc<std::sync::Mutex<String>>,
    /// The line as last drawn.
    pub shown: String,
    // The already-delivered installer lines, never persisted or sent.
    log: std::sync::Arc<std::sync::Mutex<InstallLog>>,
    log_revision:u64,
    shown_log:Vec<String>,
    output_open:bool,
    started: Option<std::time::Instant>,
    elapsed: u64,
    clock: Latest<()>,
    pub outcome: Option<InstallAnswer>,
    vendor_visit: VendorVisit,
    /// Independent results keep one agent's pending sign-in from replacing another's.
    sign_ins: std::collections::HashMap<String, Latest<Result<(), String>>>,
    sign_in_threads: std::collections::HashMap<String, Vec<String>>,
    /// Failed turns whose agent the person has gone to sign in, and is back from: the check that follows says if it took.
    back_from_sign_in: std::collections::HashMap<String, Vec<String>>,
    /// Failed turns whose agent has been signed in since.
    signed_in_since: std::collections::HashSet<String>,
    /// Agents asked alone: while a sign-in is under way, and those not ready when the person comes back.
    asked_alone: Latest<Vec<Found>>,
    asked_on_return: Option<std::time::Instant>,
    /// Agents whose turn went through since those were asked: an answer read before it says nothing about after.
    turned_since_asked: std::collections::HashSet<String>,
    #[cfg(test)]
    sign_in_fixture: Option<SignInFixture>,
}

/// App.tsx:857,2527: keep the last 500 lines. Also bound the retained
/// bytes by the existing runtime-installer.ts:120 output ceiling, so a
/// single unbroken child line cannot turn the window into a terminal.
#[derive(Default)]
struct InstallLog {
    lines:std::collections::VecDeque<String>,
    bytes:usize,
    revision:u64,
}
impl InstallLog {
    fn push(&mut self,line:&str){
        const MAX_LINES:usize=500;
        const MAX_BYTES:usize=64*1024;
        let mut from=line.len().saturating_sub(MAX_BYTES-1);
        while !line.is_char_boundary(from){from+=1;}
        let line=&line[from..];
        while self.lines.len()>=MAX_LINES || self.bytes+line.len()+1>MAX_BYTES {
            let Some(first)=self.lines.pop_front()else{break;};
            self.bytes-=first.len()+1;
        }
        self.lines.push_back(line.to_owned());
        self.bytes+=line.len()+1;
        self.revision=self.revision.wrapping_add(1);
    }
}

impl Installing {
    fn arm_clock(&self) {
        self.clock.request((), |()| std::thread::sleep(std::time::Duration::from_secs(1)));
    }

    pub(super) fn set_waker(&self, waker: rune::Waker) {
        self.clock.set_waker(waker.clone());
        self.asked_alone.set_waker(waker);
    }

    fn progress(&self) -> String {
        let line = if self.shown.is_empty() { "checking for npm…" } else { &self.shown };
        format!("{}s · {line}", self.elapsed)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum VendorVisit {
    #[default]
    Idle,
    Opened,
    Returned,
}

pub(super) type InstallAnswer = (String, locust_core::agent_install::Outcome);

#[cfg(test)]
thread_local! {
    static INSTALL_STAND_IN: std::cell::Cell<Option<&'static locust_core::agent_install::Installer>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(super) fn use_installer(installer: &'static locust_core::agent_install::Installer) {
    INSTALL_STAND_IN.with(|c| c.set(Some(installer)));
}

/// Install from the row (runtime-installer.ts): the row's own line, off the window's thread, one at a time. The window's
/// tests never run npm: without a stand-in of their own, nothing is installed.
fn install(s: &mut State, id: String, name: String) {
    // A greyed button still takes a press: while npm cannot be run, Install starts nothing.
    if s.agents_install.started.is_some() || s.agents_install_job.is_pending() || agents::waits_for_npm(&id, !npm_missing()) {
        return;
    }
    #[cfg(test)]
    let installer = INSTALL_STAND_IN.with(|c| c.get());
    #[cfg(not(test))]
    let installer = Some(locust_core::agent_install::for_this_machine());
    // As the button said when it was pressed.
    let by_maker = npm_missing();
    let first = if by_maker { "fetching the installer\u{2026}" } else { "" };
    let line = std::sync::Arc::new(std::sync::Mutex::new(first.to_owned()));
    s.agents_install.id = Some(id.clone());
    s.agents_install.line = line.clone();
    let log=std::sync::Arc::new(std::sync::Mutex::new(InstallLog::default()));
    s.agents_install.log=log.clone();
    s.agents_install.log_revision=0;
    s.agents_install.shown_log.clear();
    s.agents_install.output_open=false;
    s.agents_install.shown = first.to_owned();
    s.agents_install.started = Some(std::time::Instant::now());
    s.agents_install.elapsed = 0;
    s.agents_install.arm_clock();
    s.agents_install.outcome = None;
    s.agents_install_job.request((id, name, line, installer), move |(id, name, line, installer)| {
        let Some(installer) = installer else {
            return (id, Err(locust_core::agent_install::Failure { what: "No install runs in a test.".into(), next: "Nothing was changed.".into(), restart: false, command: None }));
        };
        // A fault is an answer too: without one the row would say Installing for good.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // Pressed while npm was still being asked: its answer comes first (it is kept, so mostly at once).
            #[cfg(not(test))]
            let by_maker = by_maker || (agents::maker_line(&id).is_some() && !locust_core::npm_check::this_machine().present());
            let mut said = |said: &str| {
                *line.lock().unwrap_or_else(|e| e.into_inner()) = said.to_owned();
                log.lock().unwrap_or_else(|e|e.into_inner()).push(said);
            };
            if by_maker { installer.install_by_maker(&id, &name, &mut said) } else { installer.install(&id, &name, None, &mut said) }
        }))
        .unwrap_or_else(|_| Err(locust_core::agent_install::Failure {
            what: format!("{name} was not installed."),
            next: "The install stopped on a fault in Locust. Try again.".into(),
            restart: false,
            command: None,
        }));
        (id, outcome)
    });
}

#[cfg(test)]
thread_local! {
    /// A window test's answer for npm, in place of this machine's: the tests never ask npm.
    static NPM_STAND_IN: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(super) fn set_npm_stand_in(present: Option<bool>) {
    NPM_STAND_IN.with(|c| c.set(present));
}

/// Whether npm was asked and cannot be run (Electron's `npmMissing`). Never asked counts as there.
pub(super) fn npm_missing() -> bool {
    #[cfg(test)]
    if let Some(present) = NPM_STAND_IN.with(|c| c.get()) {
        return !present;
    }
    locust_core::npm_check::this_machine().seen() == Some(false)
}

/// Whether Home defers agents that are not installed and not the free-start runtime (FirstLaunch.tsx `deferOthers`).
pub(super) fn home_should_defer(found: &[Found], installing: bool, others_open: bool) -> bool {
    let connected = agents::connected_count(found);
    let checking_any = found.iter().any(|f| f.installed && f.checking);
    connected == 0 && !checking_any && !installing && !others_open
}

/// Whether a row stays visible when Home defers the rest: the free-start runtime or anything already on this machine.
fn home_kept_when_deferred(f: &Found) -> bool {
    f.id == agents::FREE_START_RUNTIME || f.installed
}

/// The short account/free-start note shown on a not-installed Home row (FirstLaunch.tsx `need.detail`).
fn home_need_detail(f: &Found) -> Option<String> {
    if f.installed {
        return None;
    }
    let facts = agents::runtime_install_facts(&f.id)?;
    if let Some(account) = facts.account {
        return Some(format!("needs {account}"));
    }
    match facts.install {
        agents::RuntimeInstall::Npm(_) => Some("no account needed".to_owned()),
        agents::RuntimeInstall::Vendor(url) => url::Url::parse(url).ok().and_then(|url| url.host_str().map(|host| format!("from {host}"))),
    }
}

/// Panel-level explanation when Node.js is missing, shown regardless of whether another runtime is connected
/// (FirstLaunch.tsx `lc-installnote`: "Node.js is not on this machine, so the Install buttons cannot run." + Get Node.js).
///
/// Native's own words: Electron's npm of its own runs every Install (main/bundled-npm.ts); here only the agents `waiting`
/// for one cannot be.
fn nodejs_missing_note(l: &crate::look::controls::Look, waiting: &[String]) -> El {
    row()
        .key("agents-nodejs-missing")
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .child(
            text(format!("Node.js is not on this machine. {} need{} it to install.", crate::compare_view::joined_names(waiting), if waiting.len() == 1 { "s" } else { "" }))
                .font(l.ty.body)
                .color(l.c("amber-text"))
                .wrap(),
        )
        .child(
            text("Get Node.js \u{2197}")
                .font(l.ty.label)
                .color(l.c("text-primary"))
                .px(6.0)
                .py(2.0)
                .radius(crate::look::shape::AGENTS_SECTION_NODEJS_MISSING_NOTE_CORNER)
                .hover(l.c("hover-surface"))
                .key("agents-get-nodejs")
                .role("button")
                .label("Get Node.js")
                // Coming back from its page asks again, npm too, as for an agent's own page.
                .on_press(|s: &mut State| open_vendor(s, locust_core::published_links::NODE_LINK)),
        )
}

/// Drop npm's remembered answer (index.ts `npmSeen = undefined`).
fn forget_npm() {
    #[cfg(test)]
    NPM_STAND_IN.with(|c| c.set(None));
    locust_core::npm_check::this_machine().forget();
}

/// What a NOT INSTALLED row npm installs offers: Install, npm's latest line while it runs, and how it ended. While npm
/// cannot be run, Install is off and the row says why; its line stays there to run by hand.
fn install_action(s: &State, l: &crate::look::controls::Look, f: &Found, for_home: bool) -> El {
    let mine = s.agents_install.id.as_deref() == Some(f.id.as_str());
    let running = s.agents_install.started.is_some() || s.agents_install_job.is_pending();
    let npm = !npm_missing();
    let npm_missing = agents::waits_for_npm(&f.id, npm);
    let (id, name) = (f.id.clone(), f.display_name.clone());
    let label = if running && mine { "Installing\u{2026}" } else { "Install" };
    let key = format!("agents-install-{}", f.id);
    let disabled = running || npm_missing;
    if for_home && running && mine {
        // FirstLaunch.tsx:786–787 gives the active install a plain status in the cell.
        return text(label).key(key).font(type_::RUNTIME_INSTALL_TAG)
            .color(l.c("text-muted")).single_line().role("status");
    }
    let recommended = for_home && f.id == agents::FREE_START_RUNTIME;
    let mut button = if for_home && !recommended {
        home_quiet_action(s, l, key, label, disabled)
    } else {
        runtime_install_button(s, l, key, label, disabled, recommended)
    }.label(format!("Install {}", f.display_name));
    // Screens.tsx:2495–2501 and FirstLaunch.tsx:811–816.
    if npm_missing {
        button = button.help("Node.js is not on this machine, and this installs through npm.");
    } else if running && !mine && let Some(installing) = &s.agents_install.id {
        button = button.help(format!("Waiting for the {installing} install to finish"));
    } else if !npm && !running && let Some(line) = agents::install_line(&f.id, npm) {
        // Not npm's this time, so the line is shown before it runs.
        button = button.help(format!("Runs {}\u{2019}s own installer: {line}", f.display_name));
    } else if for_home && !running {
        button = button.help(agents::install_sentence(&f.id, &f.display_name));
    }
    button.on_press(move |s: &mut State| install(s, id.clone(), name.clone()))
}

/// Another page's word that it needs an agent that is not here, with the same Install its own row has. None while the
/// agent is here, or nobody has looked yet.
pub(super) fn install_offer(s: &State, l: &crate::look::controls::Look, id: &str, why: &str) -> Option<El> {
    let f = s.settings_panel.agents.as_ref()?.iter().find(|f| f.id == id && !f.installed && !f.checking)?;
    let command = agents::install_command(id)?;
    let mine = s.agents_install.id.as_deref() == Some(id);
    let going = s.agents_install.started.is_some() || s.agents_install_job.is_pending();
    let failed = matches!(&s.agents_install.outcome, Some((of, Err(_))) if of == id);
    let mut words = col().grow(1.0).min_w(0.0).gap(6.0)
        .child(text(why.to_owned()).font(l.ty.body).color(l.c("amber-text")).wrap());
    if failed || mine && going || agents::waits_for_npm(id, !npm_missing()) {
        words = words.child(install_detail(s, l, f, command, true));
    }
    Some(row().key(format!("needs-{id}")).w_full().gap(l.t.px("space-3")).items_start()
        .child(words).child(install_action(s, l, f, false)))
}

fn install_output_button(s:&State,l:&crate::look::controls::Look,id:&str)->El {
    let open=s.agents_install.output_open;
    let id=id.to_owned();
    let drawn_log=s.agents_install.log.clone();
    crate::look::controls::ghost_button(l,if open{"Hide output"}else{"Show output"})
        .key(format!("agents-install-output-toggle-{id}")).expanded(open).shrink_weight(0.0)
        .on_press(move|s:&mut State|{
            if s.agents_install.id.as_deref()==Some(id.as_str()) && std::sync::Arc::ptr_eq(&s.agents_install.log,&drawn_log) && !s.agents_install.shown_log.is_empty(){
                s.agents_install.output_open=!s.agents_install.output_open;
            }
        })
}

fn install_detail(s: &State, l: &crate::look::controls::Look, f: &Found, command: String, for_home: bool) -> El {
    let mine = s.agents_install.id.as_deref() == Some(f.id.as_str());
    let running = s.agents_install.started.is_some() || s.agents_install_job.is_pending();
    let npm_missing = agents::waits_for_npm(&f.id, !npm_missing());
    let mut part = col().gap(6.0);
    if npm_missing {
        part = part.child(text(locust_core::npm_check::NPM_MISSING.to_owned()).font(l.ty.body).color(l.c("amber-text")).wrap().key(format!("agents-install-npm-{}", f.id)));
    }
    let output=|| install_output_button(s,l,&f.id);
    if mine && running {
        let progress=text(s.agents_install.progress()).font(l.ty.mono).color(l.c("text-muted")).wrap_anywhere().key(format!("agents-install-line-{}", f.id));
        part=part.child(if for_home && !s.agents_install.shown_log.is_empty() {
            row().w_full().items_baseline().justify_between().gap(l.t.px("space-4"))
                .child(progress.shrink().min_w(0.0).truncate()).child(output())
        }else{progress});
    }
    let failed = match &s.agents_install.outcome {
        Some((id, Err(failure))) if for_home && mine && id == &f.id && !running => Some(failure),
        _ => None,
    };
    // Screens.tsx:2434–2440: a working Install already does this. Keep the manual line
    // when npm cannot run, or an explicit recovery command supplied by the failed install.
    let shown_command = failed.and_then(|f| f.command.clone()).or_else(|| npm_missing.then_some(command));
    if let Some(failure) = failed {
        part = part
            .child(text(failure.what.clone()).font(l.ty.body).color(l.c("amber-text")).wrap().key(format!("agents-install-what-{}", f.id)))
            .child(text(failure.next.clone()).font(l.ty.body).color(l.c("text-secondary")).wrap());
        if !s.agents_install.shown_log.is_empty() {part=part.child(output());}
    }
    if for_home && mine && (running || failed.is_some()) && s.agents_install.output_open && !s.agents_install.shown_log.is_empty() {
        // FirstLaunch.tsx:1150,1219; shell.css:6251–6263.
        part=part.child(col().key(format!("agents-install-output-{}",f.id)).w_full().max_h(200.0)
            .scroll(ScrollSpec{stick_bottom:false}).mt(l.t.px("space-3")).padding(l.t.px("space-4"))
            .radius(l.t.px("radius-card")).fill(l.c("diff-surface"))
            .child(text(s.agents_install.shown_log.join("\n")).font(type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size*1.55))
                .color(l.c("text-muted")).w_full().wrap_anywhere().selectable(true)));
    }
    part.children(shown_command.map(|command| copy_line(s, l, format!("agents-copy-install-{}", f.id), command)))
}

/// PublicRuntimeStatus's `status` word for a probe: the two rules read only "probe-failed" and "offline" as no answer.
fn status_word(p: agents::Probe) -> &'static str {
    use agents::Probe::*;
    match p {
        Ready => "ready",
        AuthRequired => "auth-required",
        Unsupported => "unsupported",
        Offline => "offline",
        ProbeFailed => "probe-failed",
        Missing => "not-installed",
        Unknown => "unknown",
    }
}

fn entry(f: &Found) -> RuntimeEntry {
    RuntimeEntry { id: f.id.clone(), display_name: f.display_name.clone(), installed: f.installed, version: f.version.clone(), status: status_word(f.status).to_owned() }
}

/// `keep_what_was_known` over discovery's answers: a runtime whose new answer is silence keeps the row it had, whole;
/// one that answered without a version keeps the version it printed before; every definite answer is taken.
fn keep_known(previous: &[Found], next: Vec<Found>) -> Vec<Found> {
    let before: Vec<RuntimeEntry> = previous.iter().map(entry).collect();
    let after: Vec<RuntimeEntry> = next.iter().map(entry).collect();
    keep_what_was_known(&before, &after)
        .into_iter()
        .zip(next)
        .map(|(kept, new)| {
            if kept.status != status_word(new.status) {
                return previous.iter().find(|p| p.id == kept.id).cloned().unwrap_or(new);
            }
            Found { version: kept.version, ..new }
        })
        .collect()
}

pub(super) fn ordered(found: &[Found], limited: &std::collections::HashMap<String, String>) -> Vec<(Found, RowStatus)> {
    let mut rows: Vec<(Found, RowStatus)> = found
        .iter()
        .map(|f| {
            (
                f.clone(),
                agents::row_status(
                    f,
                    agents::integration_of(&f.id),
                    false,
                    limited.get(&f.id).map(String::as_str),
                ),
            )
        })
        .collect();
    if found.iter().any(|f| f.installed) {
        // What can be used first, what is planned last, by name inside a band (Screens.tsx: runtimeListOrder).
        let tags: std::collections::HashMap<String, &'static str> = rows.iter().map(|(f, r)| (f.id.clone(), r.tag)).collect();
        let entries: Vec<RuntimeEntry> = rows.iter().map(|(f, _)| entry(f)).collect();
        let order = runtime_list_order(&entries, |e| tags.get(&e.id).copied().unwrap_or("NOT INSTALLED").to_owned());
        let mut by_id: std::collections::HashMap<String, (Found, RowStatus)> = rows.into_iter().map(|r| (r.0.id.clone(), r)).collect();
        rows = order.iter().filter_map(|e| by_id.remove(&e.id)).collect();
    } else {
        // Nothing installed: OpenCode, the free start, first.
        rows.sort_by_key(|(f, _)| f.id != agents::FREE_START_RUNTIME);
    }
    rows
}

/// FirstLaunch.tsx:269–297: Home first partitions by connected (stable
/// discovery order), excludes planned, and leads with the free start if
/// none can run. Settings keeps runtimeListOrder instead (Screens.tsx:2380–2390).
fn home_ordered(found: &[Found], limited: &std::collections::HashMap<String, String>) -> Vec<(Found, RowStatus)> {
    let mut rows: Vec<_> = found.iter().filter(|f| agents::integration_of(&f.id) != agents::Integration::Planned)
        .map(|f| (f.clone(), agents::row_status(f, agents::integration_of(&f.id), false,
            limited.get(&f.id).map(String::as_str)))).collect();
    rows.sort_by_key(|(f, _)| !agents::connected(f));
    if !rows.iter().any(|(f, _)| agents::connected(f)) {
        rows.sort_by_key(|(f, _)| f.id != agents::FREE_START_RUNTIME);
    }
    rows
}

/// The row's sentence. Electron's NOT INSTALLED sentence says "Press Install" because its row has an Install button
/// that runs npm; this window shows the line instead, so it says to run it. Everything else is Electron's word for word.
fn shown_detail(_f: &Found, status: &RowStatus) -> String {
    // Electron's own words: the row has Install now, so "Press Install" names a button that is there.
    status.detail.clone()
}

/// A line to run, with Copy (Electron's InstallCommand).
/// A line to run in a terminal was copied: the agents are asked again when Locust's window is back in front.
fn copy_to_run(s: &mut State, line: String, tx: &mut rune::Tx) {
    crate::reply_actions::request_copy(tx, line);
    s.agents_install.vendor_visit = VendorVisit::Opened;
}

fn copy_line(s: &State, l: &crate::look::controls::Look, key: String, line: String) -> El {
    let copied = line.clone();
    let word = crate::reply_actions::copy_label(s.copy_feedback.as_ref(), &line, std::time::Instant::now());
    row()
        .gap(8.0)
        .center_y()
        .child(text(line).font(l.ty.mono).color(l.c("text-primary")))
        .child(
            text(word)
                .font(l.ty.label)
                .color(l.c("text-secondary"))
                .px(6.0)
                .py(2.0)
                .radius(crate::look::shape::AGENTS_SECTION_COPY_LINE_CORNER)
                .hover(l.c("hover-surface"))
                .key(key)
                .role("button")
                .label(format!("{word}: {copied}"))
                .on_press_tx(move |s: &mut State, tx| copy_to_run(s, copied.clone(), tx)),
        )
}

/// Where a row's sign-in button stands (SignInButton). Idle is no entry at all.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SignInRow {
    /// Sign in again was pressed: the row says it can leave the agent signed out, with Open it and Cancel.
    Confirm,
    /// The host hasn't answered yet. Only this runtime's control is disabled.
    Opening { again: bool },
    /// The host refused; the row shows the runtime's command with the reason on hover.
    Failed { again: bool, why: String },
    /// The window is open: the row says to finish there, until Locust's window is back in front.
    Opened { again: bool, at: std::time::Instant },
}

#[cfg(test)]
type SignInFixture = std::sync::Arc<dyn Fn(&str, &[String]) -> Result<(), String> + Send + Sync>;

#[cfg(test)]
pub(super) fn sign_in_test_opener(s: &mut State, open: SignInFixture) {
    s.agents_install.sign_in_fixture = Some(open);
}

/// Sign in from a button (SignInButton.tsx:63–74): only the command discovered by the
/// runtime facts is allowed, and the host opens it without blocking the window.
fn sign_in(s: &mut State, id: &str, state_key: &str, again: bool, mission: Option<&str>) {
    if matches!(s.agents_sign_in_rows.get(state_key), Some(SignInRow::Opening { .. })) {
        return;
    }
    if again && !matches!(s.agents_sign_in_rows.get(state_key), Some(SignInRow::Confirm)) {
        return;
    }
    let Some(line) = agents::sign_in_command(id, again) else { return };
    let Some(args) = agents::sign_in_args(id, again) else { return };
    let Some(program) = line.strip_prefix("run ").unwrap_or(&line).split([',', ' ']).next().map(str::to_owned) else { return };

    if let Some(mission) = mission {
        // Every turn that asked is answered by the one sign-in; the last to ask shows how it goes.
        let asked = s.agents_install.sign_in_threads.entry(id.to_owned()).or_default();
        asked.retain(|one| one != mission);
        asked.push(mission.to_owned());
    }
    // Existing window test drivers don't open a real terminal. A test which needs the job
    // and its pending state supplies an instance-local opener and drives the same poll.
    #[cfg(test)]
    let fixture = s.agents_install.sign_in_fixture.clone();
    #[cfg(test)]
    if fixture.is_none() {
        s.agents_signed_in.push(format!("{program} {}", args.join(" ")).trim().to_owned());
        finish_sign_in(s, state_key, again, Ok(()));
        return;
    }

    s.agents_sign_in_rows.insert(state_key.to_owned(), SignInRow::Opening { again });
    s.agents_sign_in_said = None;
    let job = s.settings_panel.agents_job.sibling();
    let store = s.data.clone();
    job.request((program, args, store), move |(program, args, store)| {
        #[cfg(test)]
        if let Some(fixture) = fixture { return fixture(&program, &args); }
        open_sign_in(&program, |p| crate::runtime::find_executable(p).ok(), |path| {
            let store = store.ok_or("Locust could not open its data folder.")?;
            let home = locust_core::home_folder::path().ok_or("Locust could not find your home folder.")?;
            let script = store.attachments_dir().map_err(|e| e.to_string())?.join(format!("sign-in-{}.command", locust_core::invariants::unique_nanos()));
            locust_core::runtime_terminal::open(path, &args, &home, &script, &store)
                .map_err(|_| if cfg!(windows) {
                    "The sign-in window could not be opened. Run the command shown in a terminal.".to_owned()
                } else {
                    "Terminal could not be opened for the sign-in. Run the command shown in a terminal.".to_owned()
                })
        })
    });
    s.agents_install.sign_ins.insert(state_key.to_owned(), job);
}

fn finish_sign_in(s: &mut State, id: &str, again: bool, result: Result<(), String>) {
    s.agents_sign_in_said = None;
    let row = match result {
        Ok(()) => SignInRow::Opened { again, at: std::time::Instant::now() },
        Err(why) => SignInRow::Failed { again, why },
    };
    s.agents_sign_in_rows.insert(id.to_owned(), row);
    watch_sign_ins(s);
}

/// How often an agent is asked while its sign-in is under way, and for how long after its window opened.
const SIGN_IN_LOOK: std::time::Duration = std::time::Duration::from_secs(5);
const SIGN_IN_WATCHED: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// Coming back to Locust asks the agents that are not ready, at most this often.
const RETURN_LOOK: std::time::Duration = std::time::Duration::from_secs(15);

#[cfg(test)]
type AskAlone = std::sync::Arc<dyn Fn(&str, std::time::Duration) -> Option<Found> + Send + Sync>;
#[cfg(test)]
thread_local! {
    static ASK_ALONE: std::cell::RefCell<Option<AskAlone>> = const { std::cell::RefCell::new(None) };
}
/// A window test's own answers for agents asked alone. With none, a test asks no agent.
#[cfg(test)]
pub(super) fn use_ask_alone(ask: AskAlone) {
    ASK_ALONE.with(|c| *c.borrow_mut() = Some(ask));
}

fn ask_alone(s: &mut State, ids: Vec<String>, after: std::time::Duration) -> bool {
    if ids.is_empty() || s.agents_install.asked_alone.is_pending() {
        return false;
    }
    s.agents_install.turned_since_asked.clear();
    #[cfg(not(test))]
    s.agents_install.asked_alone.request(ids, move |ids| {
        std::thread::sleep(after);
        ids.iter().filter_map(|id| agents::ask_again(id)).collect()
    });
    #[cfg(test)]
    if let Some(ask) = ASK_ALONE.with(|c| c.borrow().clone()) {
        s.agents_install.asked_alone.request(ids, move |ids| ids.iter().filter_map(|id| ask(id, after)).collect());
    }
    true
}

/// The agent a sign-in row belongs to: Settings keeps it under the agent's id, Home and a failed turn with a word before.
fn agent_of_row(key: &str) -> &str {
    key.rsplit_once(':').map_or(key, |(_, id)| id)
}

/// The agent of a sign-in row under a failed turn.
fn failure_row(key: &str) -> Option<&str> {
    key.strip_prefix("failure:")
}

/// Whether the agent of this failed turn has been signed in since, from the button under it.
pub(super) fn signed_in_since(s: &State, mission: &str) -> bool {
    s.agents_install.signed_in_since.contains(mission)
}

/// The turns whose sign-in window was dealt with, once their agent answers signed in. One that does not yet is asked
/// again on the next return, and its turn still waits for the word.
fn note_signed_in(s: &mut State) {
    for (id, missions) in std::mem::take(&mut s.agents_install.back_from_sign_in) {
        if is_connected(s, &id) {
            s.agents_install.signed_in_since.extend(missions);
        } else {
            s.agents_install.back_from_sign_in.insert(id, missions);
        }
    }
}

pub(super) fn is_connected(s: &State, id: &str) -> bool {
    s.settings_panel.agents.as_deref().is_some_and(|list| list.iter().any(|f| f.id == id && agents::connected(f)))
}

/// A sign-in under way is looked at until it lands, so the row turns ready without a click back into Locust.
fn watch_sign_ins(s: &mut State) {
    let mut ids: Vec<String> = s.agents_sign_in_rows.iter()
        .filter(|(_, row)| matches!(row, SignInRow::Opened { again: false, at } if at.elapsed() < SIGN_IN_WATCHED))
        .map(|(key, _)| agent_of_row(key).to_owned())
        .filter(|id| !is_connected(s, id))
        .collect();
    ids.sort();
    ids.dedup();
    ask_alone(s, ids, SIGN_IN_LOOK);
}

fn poll_asked_alone(s: &mut State) -> bool {
    let Some(answers) = s.agents_install.asked_alone.take() else { return false };
    let mut list = s.settings_panel.agents.clone().unwrap_or_default();
    let before = list.clone();
    for answer in answers {
        let id = answer.id.clone();
        if s.agents_install.turned_since_asked.contains(&id) && !agents::connected(&answer) { continue; }
        let Some(kept) = keep_known(&list, vec![answer]).pop() else { continue };
        match list.iter_mut().find(|row| row.id == id) {
            Some(row) => *row = kept,
            None => list.push(kept),
        }
    }
    let changed = list != before;
    if changed {
        land_discovery(s, list);
        note_signed_in(s);
        let State { agents_sign_in_rows: rows, settings_panel, agents_install, .. } = s;
        let ready = settings_panel.agents.as_deref().unwrap_or(&[]);
        rows.retain(|key, row| {
            let id = agent_of_row(key);
            let done = matches!(row, SignInRow::Opened { again: false, .. }) && ready.iter().any(|f| f.id == id && agents::connected(f));
            if done && let Some(missions) = failure_row(key).and_then(|id| agents_install.sign_in_threads.remove(id)) {
                agents_install.signed_in_since.extend(missions);
            }
            !done
        });
    }
    watch_sign_ins(s);
    changed
}

/// Back in Locust: an agent that was not ready may be now (signed in elsewhere, a macOS question answered), and
/// nothing else would ask it again once the start's few tries are spent.
fn ask_those_not_ready(s: &mut State, now: std::time::Instant) {
    if s.settings_panel.agents_job.is_pending()
        || s.agents_install.asked_on_return.is_some_and(|at| now.saturating_duration_since(at) < RETURN_LOOK)
    {
        return;
    }
    let ids = s.settings_panel.agents.as_deref().unwrap_or(&[]).iter()
        .filter(|f| f.installed && !f.checking && !agents::connected(f) && f.status != agents::Probe::Unsupported
            && agents::integration_of(&f.id) != agents::Integration::Planned)
        .map(|f| f.id.clone())
        .collect();
    if ask_alone(s, ids, std::time::Duration::ZERO) {
        s.agents_install.asked_on_return = Some(now);
    }
}

fn poll_sign_in(s: &mut State) -> bool {
    let answers: Vec<_> = s.agents_install.sign_ins.iter()
        .filter_map(|(id, job)| job.take().map(|answer| (id.clone(), answer)))
        .collect();
    let mut changed = false;
    for (id, answer) in answers {
        s.agents_install.sign_ins.remove(&id);
        if let Some(SignInRow::Opening { again }) = s.agents_sign_in_rows.get(&id) {
            finish_sign_in(s, &id, *again, answer);
            changed = true;
        }
    }
    changed
}

fn sign_in_title(command: &str, again: bool) -> String {
    let command = command.strip_prefix("run ").unwrap_or(command);
    if again {
        format!("Opens a window that runs: {command}. Sign in there as this account or another; the agent uses whichever signed in last.")
    } else {
        format!("Opens a window that runs: {command}")
    }
}

/// openSignIn's refusal: a program discovery did not find is never guessed at a path; the window opens only against
/// the one found.
fn open_sign_in(program: &str, find: impl Fn(&str) -> Option<std::path::PathBuf>, open: impl FnOnce(&std::path::Path) -> Result<(), String>) -> Result<(), String> {
    let path = find(program).ok_or_else(|| "Locust could not find this runtime on the machine. Install it first, then sign in.".to_owned())?;
    open(&path)
}

fn open_vendor(s: &mut State, url: &'static str) {
    crate::published_cards::open_outbound_link(s, url);
    s.agents_install.vendor_visit = VendorVisit::Opened;
}

/// Returning from a download asks everything again, including npm and previously missing agents.
fn check_vendor_return(s: &mut State) -> bool {
    if s.agents_install.vendor_visit != VendorVisit::Returned || s.settings_panel.agents_job.is_pending() {
        return false;
    }
    s.agents_install.vendor_visit = VendorVisit::Idle;
    check_again(s);
    true
}

/// Locust's window is back in front (SignInButton's focus listener, armed a second after the window opened): the
/// sign-in window was dealt with one way or the other, so each opened row offers its button again and every agent is
/// asked again, which turns a row that signed in ready by itself (App.tsx's SIGN_IN_OPENED_EVENT).
pub(super) fn window_focused(s: &mut State, now: std::time::Instant) {
    if s.agents_install.vendor_visit == VendorVisit::Opened {
        s.agents_install.vendor_visit = VendorVisit::Returned;
    }
    let before = s.agents_sign_in_rows.len();
    for (key, row) in &s.agents_sign_in_rows {
        if matches!(row, SignInRow::Opened { again: false, at } if now.saturating_duration_since(*at) >= std::time::Duration::from_secs(1))
            && let Some(id) = failure_row(key) && let Some(missions) = s.agents_install.sign_in_threads.get(id)
        {
            s.agents_install.back_from_sign_in.insert(id.to_owned(), missions.clone());
        }
    }
    // A refusal's words stay until the person has been away and back; then the button is offered again.
    s.agents_sign_in_rows.retain(|_, row| !matches!(row, SignInRow::Failed { .. })
        && !matches!(row, SignInRow::Opened { at, .. } if now.saturating_duration_since(*at) >= std::time::Duration::from_secs(1)));
    if !check_vendor_return(s) {
        if s.agents_sign_in_rows.len() < before { check_again(s) } else { ask_those_not_ready(s, now) }
    }
}

/// SignInButton.tsx:91–112 and shell.css:5858–5881: the Settings row's quiet action,
/// including the two choices after it asks, is text with a focus ring, not a filled button.
fn quiet_sign_in(s: &State, l: &crate::look::controls::Look, words: &'static str, key: String, disabled: bool) -> El {
    let hot = !disabled && s.hover.is_open(&key);
    let ink = l.c(if hot { "text-primary" } else { "text-muted" });
    let label = text(words).font(type_::BODY).color(ink)
        .spans(hot.then(|| rune::Span::new(0, words.len()).underline(ink)).into_iter().collect::<Vec<_>>());
    let hover_key = key.clone();
    let action = row().key(key).child(label).self_start()
        .px(l.t.px("space-3")).py(l.t.px("space-2"))
        .label(words).role("button").focusable(!disabled).disabled(disabled)
        .focus_ring(2.0, 2.0, l.c("focus-ring"));
    if disabled { action } else {
        action.cursor(rune::Cursor::Pointer)
            .on_hover_change(move |s: &mut State, on, _| s.hover.set(&hover_key, on))
    }
}

/// FirstLaunch's text-only actions (.lc-runtimecell__quiet).
fn home_quiet_action(s: &State, l: &crate::look::controls::Look, key: String, words: &'static str, disabled: bool) -> El {
    let hot = !disabled && s.hover.is_open(&key);
    let ink = if disabled { "text-muted" } else if hot { "text-name" } else { "text-control-fg" };
    let action = row().key(key.clone()).self_start().py(4.0)
        .label(words).role("button").focusable(!disabled).disabled(disabled)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(text(words).font(type_::BODY).color(l.c(ink)).single_line());
    if disabled { action } else {
        action.cursor(rune::Cursor::Pointer)
            .on_hover_change(move |s: &mut State, on, _| s.hover.set(&key, on))
    }
}

/// The framed .lc-runtimecell__install action (shell.css:5820–5842).
fn runtime_install_button(s: &State, l: &crate::look::controls::Look, key: String, words: &str, disabled: bool, recommended: bool) -> El {
    let hot = !disabled && s.hover.is_open(&key);
    let hover_key = key.clone();
    let (edge, ink) = if disabled { ("border-control", "text-muted") }
        else if hot { ("border-hover", "text-primary") }
        else if recommended { ("lime-border", "lime-text") }
        else { ("border-control", "text-control-fg") };
    let action = row().key(key).child(text(words.to_owned()).font(type_::BODY).color(l.c(ink)).single_line())
        .self_start().center_y().px(12.0).py(4.0)
        .radius(l.t.px("radius-control")).fill(l.c("bg-control"))
        .border(1.0, l.c(edge)).border_layout()
        .label(words.to_owned()).role("button").focusable(!disabled).disabled(disabled)
        .focus_ring(2.0, 2.0, l.c("focus-ring"));
    if disabled { action } else {
        action.cursor(rune::Cursor::Pointer)
            .on_hover_change(move |s: &mut State, on, _| s.hover.set(&hover_key, on))
    }
}

/// shell.css:6171–6175, and :5853–5856 for the one wrapping receipt (the warning).
fn sign_in_receipt(l: &crate::look::controls::Look, words: String, mono: bool, warning: bool) -> El {
    let size = l.t.px("text-mono-label");
    let ty = rune::TextStyle { size, line_height: size * type_::LEADING, ..type_::BODY };
    let e = text(words).font(if mono { ty.mono() } else { ty }).color(l.c("text-muted"));
    if warning { e.wrap().shrink().align(rune::Align::End) } else { e.single_line() }
}

/// SignInButton.tsx:51–112. Settings and Home supply a runtime row, and Thread
/// supplies its failure action slot. No runtime command means no button at all.
#[derive(Clone, Copy)]
pub(super) enum SignInSurface<'a> {
    Settings,
    Home,
    Failure(&'a str),
}

pub(super) fn sign_in_part(
    s: &State,
    l: &crate::look::controls::Look,
    runtime: &str,
    display_name: &str,
    again: bool,
    surface: SignInSurface<'_>,
) -> Option<El> {
    let command = agents::sign_in_command(runtime, again)?;
    let id = runtime.to_owned();
    let title = sign_in_title(&command, again);
    let thread = match surface {
        SignInSurface::Failure(mission) => Some(mission.to_owned()),
        _ => None,
    };
    let in_thread = thread.is_some();
    let state_key = match surface {
        SignInSurface::Settings => id.clone(),
        SignInSurface::Home => format!("home:{runtime}"),
        SignInSurface::Failure(_) => format!("failure:{runtime}"),
    };
    let key = if in_thread { "sign-in-action".to_owned() } else if again {
        format!("agents-sign-in-again-{id}")
    } else {
        format!("agents-sign-in-{id}")
    };
    let choice = |disabled| {
        if again { quiet_sign_in(s, l, "Sign in again", key.clone(), disabled) }
        else { runtime_install_button(s, l, key.clone(), "Sign in", disabled, false) }
    };
    let receipt_in_slot = |receipt: El| {
        if in_thread { row().grow(1.0).min_w(0.0).child(receipt) } else { receipt }
    };
    // A failure's button behaves like a mounted SignInButton: do not inherit
    // another conversation's receipt. Keep one in-thread receipt per runtime.
    let belongs_here = thread.as_deref().is_none_or(|mission| {
        s.agents_install.sign_in_threads.get(runtime).and_then(|asked| asked.last()).is_some_and(|owner| owner == mission)
    });
    // Opening for another turn: a press here would do nothing until it is open.
    if !belongs_here && matches!(s.agents_sign_in_rows.get(&state_key), Some(SignInRow::Opening { .. })) {
        return Some(choice(true).help(title));
    }
    Some(match s.agents_sign_in_rows.get(&state_key).filter(|_| belongs_here) {
        Some(SignInRow::Opening { .. }) => choice(true).help(title),
        Some(SignInRow::Failed { again: failed_again, why }) if *failed_again == again => {
            let receipt_key = if in_thread { format!("{key}-failed") } else { format!("agents-sign-in-failed-{id}") };
            receipt_in_slot(sign_in_receipt(l, command, true, false).key(receipt_key).help(why.clone()))
        }
        Some(SignInRow::Opened { again: opened_again, .. }) if *opened_again == again => {
            let receipt_key = if in_thread { format!("{key}-opened") } else { format!("agents-sign-in-opened-{id}") };
            receipt_in_slot(sign_in_receipt(l, agents::sign_in_opened_line(runtime, again), false, false).key(receipt_key))
        }
        Some(SignInRow::Confirm) if again => {
            let open = id.clone();
            let open_key = state_key.clone();
            let open_it = quiet_sign_in(s, l, "Open it", format!("agents-sign-in-again-open-{id}"), false)
                .on_press(move |s: &mut State| sign_in(s, &open, &open_key, true, None));
            let cancel = quiet_sign_in(s, l, "Cancel", format!("agents-sign-in-again-cancel-{id}"), false)
                .on_press(move |s: &mut State| {
                    if matches!(s.agents_sign_in_rows.get(&state_key), Some(SignInRow::Confirm)) {
                        s.agents_sign_in_rows.remove(&state_key);
                    }
                });
            let warning = sign_in_receipt(l, agents::sign_in_again_warning(runtime, display_name), false, true)
                .key(format!("agents-sign-in-warning-{id}"));
            // .lc-runtimecell__confirm, shell.css:5844–5856.
            const CONFIRM_MAX: f32 = 320.0;
            row().max_w(CONFIRM_MAX).min_w(0.0).shrink().center_y().justify_end().flex_wrap()
                .gaps(l.t.px("space-1"), l.t.px("space-2"))
                .child(warning).child(open_it).child(cancel)
                .key(format!("agents-sign-in-again-confirm-{id}"))
                .role("group").label(format!("Sign in to {display_name} again"))
        }
        _ if again => choice(false).help(title)
            .on_press(move |s: &mut State| {
                if !matches!(s.agents_sign_in_rows.get(&state_key), Some(SignInRow::Opening { .. } | SignInRow::Opened { again: true, .. })) {
                    s.agents_sign_in_rows.insert(state_key.clone(), SignInRow::Confirm);
                }
            }),
        _ => choice(false).help(title)
            .on_press(move |s: &mut State| sign_in(s, &id, &state_key, false, thread.as_deref())),
    })
}

/// FirstLaunch.tsx:309,782–789. Only Home presents the shortened version in its Ready slot.
fn home_ready(l: &crate::look::controls::Look, version: Option<&str>) -> El {
    let name = version.map(|v| {
        let short = v.rsplit_once('-')
            .filter(|(_, suffix)| suffix.len() >= 6 && suffix.bytes().all(|b| b.is_ascii_hexdigit()))
            .map_or(v, |(head, _)| head);
        format!("Ready · {short}")
    }).unwrap_or_else(|| "Ready".to_owned());
    // .lc-runtimecell__version, shell.css:6404–6408; the ready cell lifts the ink (:7637–7639).
    text(name).font(type_::HOME_RUNTIME_VERSION).color(l.c("green-text")).single_line()
}

/// What a row discovery gave up on says (FirstLaunch.tsx's `need.detail`).
const STUCK: &str = "did not answer its version check";

/// The title on that row's Check again, Electron's word for word: its "5 seconds" is Electron's own text (both apps
/// give a check ten, `PROBE_TIMEOUT`), kept so the two say the same.
fn stuck_title(name: &str) -> String {
    format!("{name} is on this machine but did not answer its version check in 5 seconds, four times. Check again asks once more.")
}

/// FirstLaunch.tsx's head note, for the two states an agent not answering is in: being asked, said once with a count
/// of what is on this machine; and given up on, with none of them answering.
fn head_note(checking_any: bool, none_answering: bool, on_this_machine: usize) -> Option<String> {
    if checking_any {
        Some(format!("checking {on_this_machine} on this machine"))
    } else if none_answering {
        Some(format!("{on_this_machine} on this machine \u{b7} none answering"))
    } else {
        None
    }
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    section_inner(s, p, false, Some(crate::settings_panel::components::section_more(s, &l, "agents")))
}

/// Home's expanded agents panel (FirstLaunch.tsx): defers unowned, uninstalled agents behind a press while nothing is
/// connected, uses "ready to install" instead of "NOT INSTALLED", and explains missing Node.js under the list.
pub(super) fn home_section(s: &State, p: &Palette) -> El {
    section_inner(s, p, true, None)
}

fn section_inner(s: &State, p: &Palette, for_home: bool, more: Option<El>) -> El {
    let l = crate::look::controls::Look::of(p);
    // Screens.tsx:2337–2346 is Settings alone. Home's label and held
    // count are the one baseline row in FirstLaunch.tsx:702–704.
    let mut body = col().key("agents-section").gap(if for_home { l.t.px("space-3") } else { 0.0 });
    if !for_home {
        body = body.child(crate::settings_panel::first_section_heading(HEADING, p));
        if s.settings_panel.agents.as_ref().is_some_and(|found|
            found.iter().any(|agent| agent.id == "claude" && agent.installed))
        {
            body = body.children(crate::remote_control_card::section(s, p));
        }
        let mut intro = lede();
        intro.push_str(" Claude Code and Codex can also use accounts you add here.");
        body = body.child(crate::settings_panel::components::setting_lede(&l, "agents-lede", intro).self_start().mb(10.0));
    }
    let Some(found) = &s.settings_panel.agents else {
        return body.children(more).child(text(checking()).font(l.ty.body).color(l.c("text-muted")));
    };
    if !for_home && !found.is_empty() && !found.iter().any(|f| f.installed) {
        body = body.child(text(NONE_INSTALLED.to_owned()).font(l.ty.body).color(l.c("text-secondary")).wrap());
    }
    let rows = if for_home { home_ordered(found, &s.limited_runtimes) } else { ordered(found, &s.limited_runtimes) };
    let gave_up = s.settings_panel.agents_gave_up;
    // FirstLaunch.tsx: while discovery is still asking, an installed agent not answering is a moment -- the head says it
    // once, with a count -- and after it has given up, a verdict, said on the row with the one repair the app can do.
    let waiting = |f: &Found, status: &RowStatus| f.installed && status.tag == "CHECKING";
    let checking_any = !gave_up && rows.iter().any(|(f, st)| waiting(f, st));
    let stuck_any = gave_up && rows.iter().any(|(f, st)| waiting(f, st));
    let ready_any = rows.iter().any(|(_, st)| st.selectable);
    let on_this_machine = rows.iter().filter(|(f, _)| f.installed).count();
    if for_home {
        // FirstLaunch.tsx:517–548,702–704; shell.css:6467–6496,26060–26063:
        // the count's own ink, baseline gap9, top space3, UI13 heading,
        // mono11 note. No second Settings heading or explanation.
        let connected = rows.iter().filter(|(f, _)| agents::connected(f)).count();
        let installing = s.agents_install.started.is_some() || s.agents_install_job.is_pending();
        let installing_name = installing.then(|| s.agents_install.id.as_deref()).flatten()
            .map(|id| rows.iter().find(|(f, _)| f.id == id).map(|(f, _)| f.display_name.as_str()).unwrap_or(id));
        let note = if let Some(name) = installing_name {
            format!("installing {name}…")
        } else if checking_any {
            format!("checking {on_this_machine} on this machine")
        } else if connected > 0 {
            format!("{connected} ready")
        } else if stuck_any {
            format!("{on_this_machine} on this machine · none answering")
        } else if on_this_machine > 0 {
            format!("{on_this_machine} on this machine · none ready")
        } else {
            format!("{} known · none installed yet", rows.len())
        };
        body = body.child(row().key("home-agents-expanded-head").w_full().items_baseline()
            .gap(9.0).mt(l.t.px("space-3"))
            .child(text("Connected accounts").key("home-agents-expanded-title").font(type_::HOME_SECTION_HEAD.lh(type_::HOME_SECTION_HEAD.size * type_::LEADING)).color(l.c("text-secondary")))
            .child(text(note).key("agents-head-note").font(type_::HOME_ACCOUNTS_NOTE)
                .color(l.c(if connected > 0 && !checking_any { "green-text" } else { "text-muted" }))));
    } else if let Some(note) = head_note(checking_any, stuck_any && !ready_any, on_this_machine) {
        body = body.child(text(note).font(l.ty.label).color(l.c("text-muted")).key("agents-head-note"));
    }
    // Screens.tsx:2364–2371: the disclosure precedes the installed rows.
    // The pane's disclosure has its own margin (shell.css:25757–25759).
    // Leave visible room after the closed summary before the card.
    body = body.children(more.map(|more| more.mb(l.t.px("space-3"))));
    let defer = for_home && home_should_defer(found, s.agents_install.started.is_some() || s.agents_install_job.is_pending(),
        s.home.others_open || checking_any);
    let (drawn, deferred): (Vec<_>, Vec<_>) = if defer {
        rows.into_iter().partition(|(f, _)| home_kept_when_deferred(f))
    } else {
        (rows, Vec::new())
    };
    use crate::look::shape::{
        HOME_RUNTIME_CELL_EDGE, HOME_RUNTIME_CELL_GAP, HOME_RUNTIME_CELL_HEIGHT, HOME_RUNTIME_CELL_X,
        HOME_RUNTIME_CELL_Y, HOME_RUNTIME_DOT, HOME_RUNTIME_NAME_WIDTH, HOME_RUNTIME_PANEL_EDGE,
        HOME_RUNTIME_PANEL_RADIUS_TOKEN,
    };
    let mut list = if for_home {
        // FirstLaunch's .lc-runtimepanel, shell.css:6323–6343: one raised
        // clipped card around the grid; the cells own only their separators.
        let radius = l.t.px(HOME_RUNTIME_PANEL_RADIUS_TOKEN);
        col().key("home-agents-card").w_full().radius(radius).clip_rounded(radius)
            .fill(l.c("bg-raised")).border(HOME_RUNTIME_PANEL_EDGE, l.c("border-card")).border_layout()
    } else {
        // Screens.tsx:2371; shell.css:25890–25906. The Settings list has an inset shell,
        // not the raised card used on Home.
        col().key("agents-settings-list").w_full().px(16.0).py(2.0).radius(crate::look::shape::AGENTS_SECTION_SECTION_INNER_AGENTS_SETTINGS_LIST)
            .fill(l.c("text-primary").alpha(0.035)).box_shadow(rune::Shadow {
                inset: true, spread: 0.5, color: l.c("text-primary").alpha(0.07), ..Default::default()
            })
    };
    let npm = !npm_missing();
    let wait_for_npm: Vec<String> = drawn.iter().filter(|(f, status)| status.tag == "NOT INSTALLED" && agents::waits_for_npm(&f.id, npm))
        .map(|(f, _)| f.display_name.clone()).collect();
    let mut home_first_cell = None;
    for (i, (f, status)) in drawn.into_iter().enumerate() {
        let stuck = gave_up && waiting(&f, &status);
        let ready_on_home = for_home && agents::connected(&f);
        let sign_in_on_home = for_home && !ready_on_home && status.tag == "SIGN IN";
        let asking_on_home = for_home && !gave_up && waiting(&f, &status);
        let missing_on_home = for_home && status.tag == "NOT INSTALLED";
        let mut name = row().gap(8.0).center_y()
            .child(text(f.display_name.clone()).font(l.ty.control).color(l.c("text-primary")));
        if ready_on_home || sign_in_on_home || asking_on_home || missing_on_home {
            // FirstLaunch.tsx:729–789: the dot and marked name lead; the other
            // cell can read "not signed in" without making the ready pair taller.
            let ink = l.c(if ready_on_home { "text-name" } else { "text-secondary" });
            let named = row().w(HOME_RUNTIME_NAME_WIDTH).min_w(0.0).gap(6.0).center_y()
                .help(status.detail.clone())
                .children(crate::look::controls::runtime_mark(&l, &f.id, 13.0, ink, None, !ready_on_home))
                .child(text(f.display_name.clone()).font(type_::BODY).color(ink).single_line().truncate().min_w(0.0).shrink());
            let fact = if ready_on_home {
                Some(home_ready(&l, f.version.as_deref()).key(format!("agents-ready-version-{}", f.id)))
            } else if asking_on_home {
                None
            } else if missing_on_home {
                // FirstLaunch.tsx:729–748,758–779: state in the cell, account/vendor on hover;
                // only the free recommendation's detail is also shown.
                let detail = home_need_detail(&f).unwrap_or_default();
                let tip = if detail.is_empty() { "ready to install".into() } else { format!("ready to install · {detail}") };
                let free = detail == "no account needed";
                Some(row().key(format!("agents-home-need-{}", f.id)).min_w(0.0).shrink().grow(1.0).center_y()
                    .help(tip)
                    .child(text("ready to install").font(type_::BODY).color(l.c("text-secondary")).min_w(0.0).shrink().truncate())
                    .children(free.then(|| text(format!(" · {detail}")).font(type_::BODY).color(l.c("green-text"))
                        .min_w(0.0).shrink().truncate())))
            } else {
                // FirstLaunch.tsx:737–738,748,770–779; shell.css:7601–7620.
                let details = agents::runtime_install_facts(&f.id).and_then(|facts| facts.account)
                    .map_or_else(|| "not signed in · installed".to_owned(),
                        |account| format!("not signed in · installed; signs in with {account}"));
                Some(text("not signed in").font(type_::BODY).color(l.c("text-secondary"))
                    .single_line().truncate().min_w(0.0).shrink().help(details))
            };
            let on_ramp = missing_on_home && agents::connected_count(found) == 0 && f.id == agents::FREE_START_RUNTIME;
            let tone = if ready_on_home { "green" } else if sign_in_on_home { "red" } else if on_ramp { "lime" } else { "text-muted" };
            let kind = if ready_on_home { "ready" } else if sign_in_on_home { "sign-in" } else if asking_on_home { "checking" } else { "missing" };
            let dot = el().size(HOME_RUNTIME_DOT, HOME_RUNTIME_DOT)
                .radius(crate::look::shape::disc_radius(HOME_RUNTIME_DOT))
                .fill(l.c(tone)).a11y_hidden().key(format!("agents-{kind}-dot-{}", f.id));
            let dot = if asking_on_home && !s.reduced_motion.get() {
                dot.looping(rune::LoopSpec::shifted_cycle(rune::Cycle {
                    period: crate::look::motion::HOME_RUNTIME_CHECK_SECONDS, phase: 0.0,
                    stops: &[(0.0,1.0),(0.5,0.28),(1.0,1.0)], still: 1.0,
                    fps: crate::look::motion::HOME_RUNTIME_CHECK_FPS,
                }, &[(0.0,0.0),(1.0,0.0)], rune::Easing::EASE))
            } else { dot };
            name = row().gap(HOME_RUNTIME_CELL_GAP).center_y().min_w(0.0)
                .child(dot).child(named).children(fact);
        } else if let Some(v) = &f.version {
            name = name.child(text(v.clone()).font(l.ty.mono).color(l.c("text-muted")));
        }
        let mut words = col().gap(4.0).grow(1.0).shrink().min_w(0.0).child(name);
        // "Signed in on this machine" is said once, in the lede: a row speaks only when its state is not the ordinary one.
        // Words are for results: a row still being asked says nothing of its own; one discovery gave up on says what
        // was tried, and offers Check again -- not Install, for what is already there.
        if stuck {
            let name = f.display_name.clone();
            words = words.child(text(STUCK.to_owned()).font(l.ty.body).color(l.c("text-secondary")).wrap()).child(
                crate::look::controls::button(&l, "Check again", crate::look::controls::Tone::Neutral, false)
                    .key(format!("agents-row-check-again-{}", f.id))
                    .label(stuck_title(&name))
                    .help(stuck_title(&name))
                    .self_start()
                    .on_press(check_again),
            );
        } else if !sign_in_on_home && !missing_on_home && status.tag != "READY" && !waiting(&f, &status) {
            words = words.child(text(shown_detail(&f, &status)).font(l.ty.body).color(l.c("text-secondary")).wrap());
        }
        // Kept current (runtime-updates.ts): a newer version, an update under way, one that landed.
        if let Some(line) = s.agent_updates.lines.get(&f.id) {
            words = words.child(text(line.clone()).font(l.ty.body).color(l.c("text-secondary")).wrap().key(format!("agents-update-line-{}", f.id)));
        }
        // A newer version is out: the download is the person's to start (0.303).
        if updates::offers_update(s.agent_updates.state.view(&f.id)) {
            let id = f.id.clone();
            words = words.child(crate::look::controls::button(&l, "Update", crate::look::controls::Tone::Neutral, s.agent_updates_job.is_pending()).key(format!("agents-update-{}", f.id)).label(format!("Update {}", f.display_name)).self_start().on_press(move |s: &mut State| press_update(s, id.clone())));
        }
        // Screens.tsx:2407–2411: the regular Settings row reads the current
        // runtime's own sign-in, not any account added under that row.
        if !for_home && let Some(said) = s.usage_readings.get(&f.id) {
            let now = s.scene_live_now_ms.and_then(chrono::DateTime::from_timestamp_millis)
                .unwrap_or_else(chrono::Utc::now);
            words = words.child(crate::agent_card_ui::settings_meters(&l, said, now)
                .key(format!("agents-inline-usage-{}", f.id)));
        }
        if !for_home && let Some(notes) = s.agent_setup_notes.notes.get(&f.id) {
            // Screens.tsx:2418–2422; shell.css:8589–8607.
            for (index, line) in locust_core::setup_notes::row_lines(&f.display_name, notes).into_iter().enumerate() {
                words = words.child(text(line).font(type_::BODY).color(l.c("text-muted")).wrap_anywhere()
                    .key(format!("agents-setup-note-{}-{index}", f.id)));
            }
        }
        // What an Agent Client Protocol agent told Locust it can do, at its last run (W12): read as the row is drawn,
        // never by asking the CLI again. Settings only, as Electron has it (Screens.tsx:2424; FirstLaunch.tsx has none).
        if !for_home && let Some(said) = locust_core::acp_capabilities::said_by(&f.id) {
            let mut abilities = col()
                .gap(2.0)
                .key(format!("agents-abilities-{}", f.id))
                .child(text(ability_heading(&f.display_name, &said, chrono::Utc::now())).font(l.ty.body).color(l.c("text-secondary")).wrap());
            for line in ability_lines(&said) {
                abilities = abilities.child(text(line).font(l.ty.body).color(l.c("text-secondary")).wrap().pl(12.0));
            }
            words = words.child(abilities);
        }
        let mut row_action = None;
        if status.tag == "NOT INSTALLED"
            && let Some(command) = agents::install_command(&f.id)
        {
            // The last cell of the row on both screens (FirstLaunch.tsx:808–826; shell.css:6345–6349): Home had it under
            // the name, a second line on every agent a new person could add.
            row_action = Some(install_action(s, &l, &f, for_home));
            let failed = for_home && matches!(&s.agents_install.outcome, Some((id, Err(_))) if *id == f.id);
            if failed || agents::waits_for_npm(&f.id, !npm_missing()) || (s.agents_install.started.is_some() || s.agents_install_job.is_pending())
                && s.agents_install.id.as_deref() == Some(f.id.as_str()) {
                words = words.child(install_detail(s, &l, &f, command, for_home));
            }
        } else if status.tag == "NOT INSTALLED" && let Some(line) = agents::by_hand_line(&f.id) {
            let key = format!("agents-copy-line-{}", f.id);
            if for_home {
                // One line high like every row there: the line itself is in the hint, and in Settings.
                let word = crate::reply_actions::copy_label(s.copy_feedback.as_ref(), line, std::time::Instant::now());
                row_action = Some(home_quiet_action(s, &l, key, if word == "Copy" { "Copy install line" } else { word }, false)
                    .help(format!("Paste it in a terminal: {line}"))
                    .on_press_tx(move |s: &mut State, tx| copy_to_run(s, line.to_owned(), tx)));
            } else {
                words = words.child(copy_line(s, &l, key, line.to_owned()));
            }
        } else if for_home && status.tag == "NOT INSTALLED"
            && let Some(agents::RuntimeInstallFacts { install: agents::RuntimeInstall::Vendor(url), .. }) =
                agents::runtime_install_facts(&f.id)
        {
            row_action = Some(
                home_quiet_action(s, &l, format!("agents-get-it-{}", f.id), "Get it ↗", false)
                    .help(format!("Open {url} in your browser"))
                    .on_press(move |s: &mut State| open_vendor(s, url)),
            );
            if let Some((refused, why)) = &s.link_refusal
                && refused == url
            {
                words = words.child(text(why.clone()).role("alert").font(l.ty.body).color(l.c("amber-text")).wrap());
            }
        }
        // FirstLaunch.tsx:782–789; Screens.tsx:2481–2483. Home offers first
        // sign-in only. The re-sign-in action belongs to the Settings status slot.
        // At its limit too: that is when a person changes to another account.
        let again = !for_home && matches!(status.tag, "READY" | "ACTIVE" | "AT LIMIT") && f.auth == agents::Auth::Authenticated;
        let sign_in = status.tag == "SIGN IN" || again;
        if let Some(setup) = setup_part(s, &l, &f) {
            words = words.child(setup);
        }
        // Screens.tsx:2444–2452: each installed runtime's accounts sit after
        // its setup line, before its artifacts. Home does not have Settings accounts.
        let account_rows = (!for_home && f.installed)
            .then(|| crate::agent_accounts_card::for_runtime(s, p, &f.id)).flatten();
        if !for_home {
            words = words.key(format!("agents-text-{}", f.id));
        }
        words = words.children(account_rows).children(artifacts_part(s, &l, &f));
        let tag_words = if for_home && status.tag == "NOT INSTALLED" { crate::boot_view::READY_TO_INSTALL } else { status.tag };
        let tag = if for_home {
            text(tag_words.to_owned())
                .font(l.ty.label)
                .color(if status.selectable { l.c("text-primary") } else { l.c("text-secondary") })
                .px(8.0)
                .py(2.0)
                .radius(crate::look::shape::AGENTS_SECTION_SECTION_INNER_PILL)
                .border(1.0, l.c("border-card"))
                .self_start()
        } else {
            let tag = settings_runtime_tag(&l, &f.id, tag_words);
            // CSS 7693–7702 starts siblings at the top of a tall runtime
            // row. Its short status/action pair must nevertheless share
            // their optical centre. Do not centre either against meters.
            let control_h = if again { type_::BODY.line_px() + 8.0 }
                else if sign_in || row_action.is_some() { type_::BODY.line_px() + 10.0 }
                else { crate::look::controls::status_tag_style().line_px() };
            tag.mt((control_h - crate::look::controls::status_tag_style().line_px()) / 2.0)
        };
        let mut sign_in_action = sign_in.then(|| sign_in_part(s, &l, &f.id, &f.display_name, again, if for_home { SignInSurface::Home } else { SignInSurface::Settings })).flatten();
        // On Home's narrow cell the words after a press go under the row: beside it they cut "not signed in" short.
        if for_home && matches!(s.agents_sign_in_rows.get(&format!("home:{}", f.id)), Some(SignInRow::Opened { .. } | SignInRow::Failed { .. })) {
            words = words.children(sign_in_action.take());
        }
        let runtime_row = row().gap(l.t.px("space-5")).w_full().child(words).children((!ready_on_home && !sign_in_on_home && !asking_on_home && !missing_on_home).then_some(tag))
            .children(sign_in_action)
            .children(row_action)
            .key(format!("agents-row-{}", f.id));
        if for_home {
            // The first pair has no top stroke. Later pairs (and an odd
            // last cell) have one; only a right-hand cell has a left stroke.
            let top = if i >= 2 { HOME_RUNTIME_CELL_EDGE } else { 0.0 };
            let left = if i % 2 != 0 { HOME_RUNTIME_CELL_EDGE } else { 0.0 };
            let cell = runtime_row.min_w(0.0).min_h(HOME_RUNTIME_CELL_HEIGHT)
                .px(HOME_RUNTIME_CELL_X).py(HOME_RUNTIME_CELL_Y).center_y()
                .border_sides([top, 0.0, 0.0, left], l.c("border-hairline")).border_layout();
            if let Some(first) = home_first_cell.take() {
                list = list.child(el().w_full().equal_columns(2).child(first).child(cell));
            } else {
                home_first_cell = Some(cell);
            }
        } else {
            // shell.css:7693–7717 and 25795–25806. The status is a sibling of the
            // text column, never at the right of the account controls.
            if i > 0 {
                list = list.child(el().w_full().h(1.0).fill(l.c("text-primary").alpha(0.08)).a11y_hidden());
            }
            list = list.child(runtime_row.items_start().py(11.0));
        }
    }
    if let Some(odd) = home_first_cell {
        list = list.child(odd);
    }
    if let Some(said) = &s.agents_sign_in_said {
        body = body.child(text(said.clone()).font(l.ty.body).color(l.c("amber-text")).wrap());
    }
    body = body.child(list);
    if !for_home && s.agents_install.started.is_none() && !s.agents_install_job.is_pending()
        && let Some((id, Err(failure))) = &s.agents_install.outcome
    {
        body = body.child(agent_setting_receipt(&l, "agents-refusal-row", col().w_full().gap(l.t.px("space-2"))
            .child(text(format!("{} {}", failure.what, failure.next))
                .font(type_::BODY.lh(type_::BODY.size * 1.42)).color(l.c("text-primary")).wrap_anywhere()
                .role("alert").key("agents-install-refusal"))
            .children(failure.command.clone().map(|command| copy_line(s, &l, format!("agents-copy-install-{id}"), command)))));
    }
    if !deferred.is_empty() {
        let flags: Vec<bool> = deferred.iter().map(|(f, _)| agents::install_command(&f.id).is_some()).collect();
        let sentence = crate::boot_view::deferred_others_sentence(&flags);
        body = body.child(
            text(sentence)
                .font(l.ty.label)
                .color(l.c("text-secondary"))
                .px(8.0)
                .py(4.0)
                .radius(crate::look::shape::AGENTS_SECTION_SECTION_INNER_CORNER)
                .hover(l.c("hover-surface"))
                .key("home-agents-others")
                .role("button")
                .on_press(|s: &mut State| s.home.others_open = true),
        );
    }
    if !wait_for_npm.is_empty() {
        body = body.child(nodejs_missing_note(&l, &wait_for_npm));
    }
    if let Some(keep) = keep_current(s, &l, for_home) {
        body = body.child(keep);
    }
    // FirstLaunch.tsx:790–804,845–865 has a Check again only on
    // a stuck row. Settings' general discovery control still belongs there.
    if for_home { return body; }
    body.child(
        text("Check again")
            .mt(l.t.px("space-3"))
            .font(type_::BODY)
            .color(l.c("text-secondary"))
            .px(6.0)
            .py(2.0)
            .radius(crate::look::shape::AGENTS_SECTION_SECTION_INNER_CORNER_DETAIL)
            .hover(l.c("hover-surface"))
            .key("agents-check-again")
            .role("button")
            .on_press(check_again),
    )
}

/// Screens.tsx:2456–2472 picks the tone; shell.css:26156–26189 replaces the old
/// boxed tag with interface text, sentence case, and a dot behind the 12px leading inset.
fn settings_runtime_tag(l: &crate::look::controls::Look, id: &str, tag: &str) -> El {
    let ink = l.c(match tag {
        "READY" | "ACTIVE" => "green-text",
        "SIGN IN" => "red-text",
        "PREVIEW" | "EXPERIMENTAL" | "AT LIMIT" => "amber-text",
        _ => "text-muted",
    });
    let mut word = tag.to_ascii_lowercase();
    if let Some(first) = word.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    crate::look::controls::status_tag(&word, ink, format!("agents-status-dot-{id}"), format!("agents-status-text-{id}"))
        .key(format!("agents-status-{id}")).self_start()
}

#[cfg(any(test, feature = "tooling"))]
/// Settings › AI agents with made-up discovery results, one of each kind of row: for `--snap` frames.
pub(super) fn scene(s: &mut State) {
    use locust_core::agents::{Auth, Probe};
    crate::settings_panel::scene(s);
    s.settings_panel.page = crate::settings_pages::SettingsPageId::from_str("runtimes");
    let agent = |id: &str, name: &str, version: Option<&str>, auth: Auth, status: Probe| Found {
        id: id.into(),
        display_name: name.into(),
        installed: status != Probe::Missing,
        version: version.map(str::to_owned),
        auth,
        ready: status == Probe::Ready,
        status,
        unsupported_note: None,
        through_cli: id == "antigravity",
        checking: false,
    };
    s.settings_panel.agents = Some(vec![
        agent("codex", "Codex CLI", Some("0.167.2"), Auth::Authenticated, Probe::Ready),
        agent("claude", "Claude Code", Some("2.1.322"), Auth::Unauthenticated, Probe::AuthRequired),
        agent("cursor", "Cursor Agent", Some("2026.11.10-731fb78"), Auth::Authenticated, Probe::Ready),
        agent("antigravity", "Antigravity", Some("1.2.14"), Auth::Authenticated, Probe::Ready),
        agent("opencode", "OpenCode", None, Auth::NotApplicable, Probe::Missing),
        agent("kilo", "Kilo", Some("7.8.18"), Auth::NotApplicable, Probe::Ready),
        agent("muse", "Muse Code", None, Auth::Unknown, Probe::Missing),
        agent("gemini", "Gemini CLI", Some("0.66.0"), Auth::Authenticated, Probe::Ready),
        agent("apple", "Apple Intelligence", None, Auth::NotApplicable, Probe::Ready),
    ]);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}

#[cfg(test)]
#[path = "agents_recheck_tests.rs"]
mod agents_recheck_tests;

#[cfg(test)]
#[path = "agents_probe_tests.rs"]
mod agents_probe_tests;

#[cfg(test)]
#[path = "agents_abilities_tests.rs"]
mod agents_abilities_tests;

#[cfg(test)]
#[path = "agents_opencode_first_start_tests.rs"]
mod agents_opencode_first_start_tests;

#[cfg(test)]
#[path = "agents_artifacts_fold_tests.rs"]
mod agents_artifacts_fold_tests;

#[cfg(test)]
#[path = "cli_artifacts_port_tests.rs"]
mod cli_artifacts_port_tests;

#[cfg(test)]
#[path = "agents_setup_tests.rs"]
mod agents_setup_tests;

#[cfg(test)]
#[path = "signing_in_is_a_button_tests.rs"]
mod signing_in_is_a_button_tests;

#[cfg(test)]
#[path = "npm_missing_install_tests.rs"]
mod npm_missing_install_tests;

#[cfg(test)]
#[path = "install_buttons_say_why_tests.rs"]
mod install_buttons_say_why_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use locust_core::agents::{Auth, Probe};
    use serde_json::json;

    fn found_agent(id: &str, name: &str) -> Found {
        Found {
            id: id.into(),
            display_name: name.into(),
            installed: true,
            version: Some("1.2.14".into()),
            auth: Auth::Authenticated,
            ready: true,
            status: Probe::Ready,
            unsupported_note: None,
            through_cli: id == "antigravity",
            checking: false,
        }
    }

    #[test]
    fn completed_local_turn_repairs_the_shared_window_readiness() {
        let mut s = State::default();
        let mut claude = found_agent("claude", "Claude Code");
        claude.status = agents::Probe::ProbeFailed;
        claude.ready = false;
        s.settings_panel.agents = Some(vec![claude, found_agent("codex", "Codex CLI")]);
        assert!(!completed_turn(&mut s, "claude", "claude-account:default", true));
        assert!(!s.settings_panel.agents.as_ref().unwrap()[0].ready);
        assert!(completed_turn(&mut s, "claude", "claude-account:default", false));
        assert!(s.settings_panel.agents.as_ref().unwrap().iter().all(crate::composer_wiring::usable));
        assert!(!s.settings_panel.agents_job.is_pending());
        assert!(!completed_turn(&mut s, "claude", "claude-account:default", false));
    }

    #[test]
    fn another_agents_late_probe_cannot_put_back_a_completed_turns_stale_status() {
        let mut s = State::default();
        let mut claude = found_agent("claude", "Claude Code");
        claude.status = agents::Probe::ProbeFailed;
        claude.ready = false;
        s.settings_panel.agents = Some(vec![claude.clone(), agents::pending_found("codex", "Codex CLI")]);
        assert!(completed_turn(&mut s, "claude", "claude-account:default", false));
        let held = vec![claude, found_agent("codex", "Codex CLI")];
        let service = use_discovery(discovery_service::DiscoveryService::new(discovery_service::Seams {
            probe: Box::new(|| panic!("a late answer must not start a probe")),
            now: Box::new(|| 0), ttl_ms: 0,
            held: Box::new(move || Some(held.clone())),
        }));
        service.answered_late("codex");
        assert!(read_late_answers(&mut s));
        assert!(s.settings_panel.agents.as_ref().unwrap().iter().all(crate::composer_wiring::usable));
    }

    #[test]
    fn a_sweep_waiting_in_the_window_cannot_replace_a_newer_completion() {
        let mut s = State::default();
        let mut claude = found_agent("claude", "Claude Code");
        claude.status = agents::Probe::AuthRequired;
        claude.ready = false;
        s.settings_panel.agents_check_open = true;
        let (wake, woke) = std::sync::mpsc::channel();
        s.settings_panel.agents_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
        s.settings_panel.agents_job.request((), move |()| Ok(vec![claude]));
        woke.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert!(!s.settings_panel.agents_job.is_pending());
        assert!(completed_turn(&mut s, "claude", "claude-account:default", false));
        assert!(poll(&mut s));
        assert!(crate::composer_wiring::usable(&s.settings_panel.agents.as_ref().unwrap()[0]));
    }

    #[test]
    fn ordered_marks_a_limited_agent_at_limit_with_its_words_and_places_it_in_band_two() {
        let out = "Antigravity's quota is used up · resets 2099-11-22T05:28:22Z";
        let limited: std::collections::HashMap<String, String> = [("antigravity".to_owned(), out.to_owned())].into_iter().collect();
        let found = vec![
            found_agent("antigravity", "Antigravity"),
            found_agent("codex", "Codex CLI"),
        ];
        let rows = ordered(&found, &limited);
        assert_eq!(rows[0].0.id, "codex");
        assert_eq!(rows[0].1.tag, "READY");
        assert_eq!(rows[1].0.id, "antigravity");
        assert_eq!(rows[1].1.tag, "AT LIMIT");
        assert_eq!(
            rows[1].1.detail,
            format!("Signed in, but the last run on it ended on your account's usage limit: {out}")
        );
    }

    #[test]
    fn section_draws_at_limit_from_the_ledger_and_lifts_it_once_the_reset_passes() {
        let root = std::env::temp_dir().join(format!(
            "locust-agents-section-limits-{}-{}",
            std::process::id(),
            locust_core::invariants::unique_nanos()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let ledger = store.root().join("mission-ledger");
        std::fs::create_dir_all(&ledger).unwrap();
        let future_out = "Antigravity's quota is used up · resets 2099-11-22T05:28:22Z";
        let write_out = |message: &str| {
            let lines = [
                json!({
                    "schemaVersion": 27,
                    "recordType": "mission.created",
                    "metadata": {
                        "missionId": "mission_out",
                        "runtime": "antigravity",
                        "resolvedRouteId": "antigravity-account:default"
                    }
                }),
                json!({
                    "schemaVersion": 27,
                    "recordType": "mission.event",
                    "event": {
                        "id": "e0",
                        "sequence": 1,
                        "type": "route.limit_detected",
                        "occurredAt": "2026-11-16T04:29:59.050Z",
                        "sourceAdapter": "antigravity",
                        "payload": { "kind": "quota-exhausted", "message": message }
                    }
                }),
            ];
            std::fs::write(
                ledger.join("mission_out.jsonl"),
                lines.iter().map(|r| format!("{r}\n")).collect::<String>(),
            )
            .unwrap();
        };
        write_out(future_out);

        let mut s = State::default();
        s.demo = true;
        s.data = Some(store);
        let (wake, woke) = std::sync::mpsc::channel();
        s.limits_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
        crate::home_panel::open_home(&mut s);
        assert!(crate::pages::is(&s, crate::pages::Page::Home), "the Home press selects its page immediately");
        assert!(s.limited_runtimes.is_empty(), "the Home press completed a quota ledger read on the window thread");
        s.settings_panel.agents = Some(vec![found_agent("antigravity", "Antigravity")]);

        let mut rt = rune::Runtime::new(s, |s, _| section(s, &Palette::new(true)), (1100.0, 780.0), rune::Env::new(true, 1.0));
        rt.poll = Some(|s, _, _| crate::take_limits(s));
        woke.recv_timeout(std::time::Duration::from_secs(20)).expect("the quota read wakes the window");
        rt.frame(0.0);
        let texts = |rt: &rune::Runtime<State>| -> String {
            rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join(" | ")
        };
        let drawn = texts(&rt);
        assert!(drawn.contains("At limit"), "{drawn}");
        assert!(drawn.contains(future_out), "{drawn}");

        // Once the reset time the limit named is in the past, refreshing lifts AT LIMIT back to READY.
        write_out("Antigravity's quota is used up · resets 2020-11-22T05:28:22Z");
        rt.update(|s, _| request(s));
        woke.recv_timeout(std::time::Duration::from_secs(20)).expect("the refreshed quota read wakes the window");
        rt.frame(0.05);
        let drawn = texts(&rt);
        assert!(!drawn.contains("At limit"), "{drawn}");
        assert!(drawn.contains("Ready"), "{drawn}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_agents_refresh_keeps_the_pending_quota_read() {
        let root = std::env::temp_dir().join(format!("locust-agents-limit-pending-{}", locust_core::invariants::unique_nanos()));
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store.ledger_dir().unwrap();
        let mut s = State::default();
        s.data = Some(store);
        let (wake, woke) = std::sync::mpsc::channel();
        s.limits_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
        let (release, wait) = std::sync::mpsc::channel();
        s.limits_job.request((), move |()| {
            wait.recv().unwrap();
            HashMap::from([("codex".into(), "Account usage limit".into())])
        });
        request(&mut s);
        release.send(()).unwrap();
        woke.recv_timeout(std::time::Duration::from_secs(20)).expect("the original quota read wakes the window");
        assert!(crate::take_limits(&mut s));
        assert_eq!(s.limited_runtimes.get("codex").map(String::as_str), Some("Account usage limit"));
        let _ = std::fs::remove_dir_all(&root);
    }

    // `the-frame-pass.test.ts`, drawn: the window's own list, through `ordered` and `poll`.
    fn agent(id: &str, name: &str, version: Option<&str>, auth: Auth, status: Probe) -> Found {
        Found {
            id: id.into(),
            display_name: name.into(),
            installed: status != Probe::Missing,
            version: version.map(Into::into),
            auth,
            ready: status == Probe::Ready,
            status,
            unsupported_note: None,
            // Antigravity through its own CLI is READY; through the app it is EXPERIMENTAL, the band under test.
            through_cli: false,
            checking: false,
        }
    }
    fn window(agents: Vec<Found>) -> rune::Runtime<State> {
        let mut s = State::default();
        s.settings_panel.agents = Some(agents);
        let mut rt = rune::Runtime::new(s, |s, _| section(s, &Palette::new(true)), (1100.0, 1400.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }
    /// A re-check lands as discovery's answer does: through the job, then the window's poll.
    fn recheck(rt: &mut rune::Runtime<State>, answer: Vec<Found>) {
        rt.update(move |s, _| s.settings_panel.agents_job.request((), move |()| Ok(answer)));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut landed = false;
        while !landed && std::time::Instant::now() < until {
            rt.update(|s, _| landed = poll(s));
            if !landed {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        assert!(landed, "the re-check never landed");
        rt.frame(0.05);
    }
    /// The drawn rows, top to bottom.
    fn drawn_order(rt: &rune::Runtime<State>) -> Vec<String> {
        let mut rows: Vec<(f32, String)> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key.and_then(|k| k.strip_prefix("agents-row-").map(str::to_owned)).map(|id| (e.rect[1], id)))
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, id)| id).collect()
    }
    /// Every word drawn inside one agent's row.
    fn row_words(rt: &rune::Runtime<State>, id: &str) -> String {
        let all = rt.elements();
        let key = format!("agents-row-{id}");
        let Some(row) = all.iter().position(|e| e.key.as_deref() == Some(key.as_str())) else { return String::new() };
        let inside = |mut i: usize| loop {
            if i == row {
                return true;
            }
            match all[i].parent {
                Some(p) => i = p,
                None => return false,
            }
        };
        (0..all.len()).filter(|&i| !all[i].exiting && inside(i)).filter_map(|i| all[i].text.clone()).collect::<Vec<_>>().join(" | ")
    }

    // case: bands them ready, experimental, sign-in, not installed, planned
    // case: never leaves something that does not exist above something that does
    #[test]
    fn the_window_draws_what_can_be_used_first_and_what_does_not_exist_last() {
        let rt = window(vec![
            agent("gemini", "Gemini CLI", Some("0.66.0"), Auth::Authenticated, Probe::Ready),
            agent("codex", "Codex CLI", Some("0.167.2"), Auth::Authenticated, Probe::Ready),
            agent("antigravity", "Antigravity", Some("1.2.14"), Auth::Authenticated, Probe::Ready),
            agent("muse", "Muse Code", None, Auth::Unknown, Probe::Missing),
            agent("claude", "Claude Code", Some("2.1.322"), Auth::Unauthenticated, Probe::AuthRequired),
            agent("omniroute", "OmniRoute", Some("1.0"), Auth::Authenticated, Probe::Ready),
        ]);
        assert_eq!(drawn_order(&rt), ["codex", "antigravity", "claude", "muse", "gemini", "omniroute"]);
        let tags: Vec<String> = drawn_order(&rt).iter().map(|id| row_words(&rt, id)).collect();
        // Screens.tsx:2472–2483: READY precedes the signed-in action in Settings.
        // Rows without that action still end with the tag.
        for (words, suffix) in tags.iter().zip(["Ready | Sign in again", "Experimental", "Sign in", "Not installed", "Planned", "Planned"]) {
            assert!(words.ends_with(suffix), "{words} should end with {suffix}");
        }
    }

    // case: is stable between launches, so the list does not shuffle
    #[test]
    fn the_window_draws_one_band_by_name_whatever_order_discovery_answered_in() {
        let ready = |id: &str, name: &str| agent(id, name, Some("1.0"), Auth::Authenticated, Probe::Ready);
        let first = window(vec![ready("cursor", "Cursor Agent"), ready("claude", "Claude Code"), ready("codex", "Codex CLI")]);
        let again = window(vec![ready("codex", "Codex CLI"), ready("cursor", "Cursor Agent"), ready("claude", "Claude Code")]);
        assert_eq!(drawn_order(&first), ["claude", "codex", "cursor"]);
        assert_eq!(drawn_order(&again), drawn_order(&first));
    }

    // case: keeps a known result while the next probe is still out
    // case: keeps a version the new answer simply did not print
    #[test]
    fn a_recheck_still_out_keeps_the_row_it_had_and_a_version_not_printed_again() {
        let mut rt = window(vec![
            agent("claude", "Claude Code", Some("2.1.270"), Auth::Authenticated, Probe::Ready),
            agent("codex", "Codex CLI", Some("0.153.0"), Auth::Authenticated, Probe::Ready),
        ]);
        recheck(&mut rt, vec![agents::pending_found("claude", "Claude Code"), agent("codex", "Codex CLI", None, Auth::Authenticated, Probe::Ready)]);
        let claude = row_words(&rt, "claude");
        // Screens.tsx:2472–2483: a signed-in row's tag comes before Sign in again.
        assert_eq!(claude, "Claude Code | 2.1.270 | Ready | Sign in again");
        assert_eq!(row_words(&rt, "codex"), "Codex CLI | 0.153.0 | Ready | Sign in again");
    }

    // case: takes every DEFINITE answer at once, including the unwelcome ones
    // case: lets a runtime that was out come back when it answers
    // case: passes through a runtime it has never seen
    #[test]
    fn a_recheck_draws_every_definite_answer_at_once_and_rows_it_never_saw() {
        let mut rt = window(vec![
            agent("claude", "Claude Code", Some("2.1.270"), Auth::Authenticated, Probe::Ready),
            agent("cursor", "Cursor Agent", Some("1.0"), Auth::Authenticated, Probe::Ready),
            agents::pending_found("opencode", "OpenCode"),
        ]);
        recheck(&mut rt, vec![
            agent("claude", "Claude Code", Some("2.1.270"), Auth::Unauthenticated, Probe::AuthRequired),
            agent("cursor", "Cursor Agent", None, Auth::Unknown, Probe::Missing),
            agent("opencode", "OpenCode", Some("1.18.27"), Auth::NotApplicable, Probe::Ready),
            agent("codex", "Codex CLI", Some("0.58.0"), Auth::Authenticated, Probe::Ready),
        ]);
        assert!(row_words(&rt, "claude").ends_with("Sign in"), "{}", row_words(&rt, "claude"));
        assert!(row_words(&rt, "cursor").ends_with("Not installed"), "{}", row_words(&rt, "cursor"));
        assert!(!row_words(&rt, "cursor").contains("1.0"), "{}", row_words(&rt, "cursor"));
        assert_eq!(row_words(&rt, "opencode"), "OpenCode | 1.18.27 | Ready");
        assert_eq!(row_words(&rt, "codex"), "Codex CLI | 0.58.0 | Ready | Sign in again");
    }
}

#[cfg(test)]
#[path = "agent_update_copy_parity_tests.rs"]
mod agent_update_copy_parity_tests;

#[cfg(test)]
#[path = "agents_vendor_return_tests.rs"]
mod agents_vendor_return_tests;

#[cfg(test)]
#[path = "agents_first_hour_updates_tests.rs"]
mod agents_first_hour_updates_tests;


#[cfg(test)]
#[path = "agent_runtime_tag_geometry_tests.rs"]
mod agent_runtime_tag_geometry_tests;

#[cfg(test)]
#[path = "agents_inline_usage_tests.rs"]
mod agents_inline_usage_tests;

#[cfg(test)]
#[path = "agents_regular_account_tests.rs"]
mod agents_regular_account_tests;
