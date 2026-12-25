//! Categorized Settings screen (Area 11).

use super::*;

#[path = "settings_components.rs"]
pub(crate) mod components;

#[path = "settings_chat_apps_lifecycle.rs"]
mod chat_apps_lifecycle;
#[path = "settings_memory.rs"]
mod memory_settings;
#[path = "project_folder_settings.rs"]
pub(crate) mod project_folder_settings;
#[path = "settings_updates_job.rs"]
mod settings_updates_job;
use crate::settings_pages::{
    self, RUNS_IN_LOCUST, SEARCH_EMPTY, SEARCH_PLACEHOLDER, SETTINGS_PAGES,
    SETTINGS_TITLE, SettingsGroup, SettingsPageId,
};
use crate::workspace_settings::{
    self, AppearancePrefs, GlassGround, LookChoice, PROJECT_FOLDER_LEDE, THEME_HEADING, ThemeChoice,
};

/// Whether the App section (Chat apps) is the page on screen: its rows follow the app's state only while mounted
/// (ChatAppRow.tsx:11-45 lives inside it).
pub(super) fn app_section_mounted(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings) && s.settings_panel.landed.0 == Some(SettingsPageId::App)
}

#[derive(Default)]
pub(super) struct Panel {
    /// Tracks the lifetime of Settings itself, even if search temporarily shows no section.
    needs_unmount: bool,
    /// Which "How it works" folds are open, by key.
    pub folds: crate::how_it_works::Folds,
    /// "What a face says": which face the legend shows, and since when.
    pub face_legend: locust_core::face_legend::LegendClock,
    pub page: Option<SettingsPageId>,
    #[cfg(test)]
    platform_for_test: Option<&'static str>,
    pub search: TextEdit,
    /// The page shown and the heading the search answered with, as the pane last landed on them (Screens.tsx:1979–1991,
    /// the effect on `[landOn, shownPage]`): the pane moves only when one of the two changes.
    landed: (Option<SettingsPageId>, Option<&'static str>),
    pub settings: workspace_settings::WorkspaceSettings,
    code_font_refresh: bool,
    pub theme: ThemeChoice,
    /// Where the theme segment's sliding thumb last came to rest, in window points (`components::sliding_segmented`).
    pub theme_thumb_rest: Option<[f32; 4]>,
    pub look: LookChoice,
    pub glass_ground: GlassGround,
    pub liquid_offered: bool,
    pub keep_running: bool,
    pub stay_awake: bool,
    pub login_item: locust_core::login_item::LoginItemState,
    #[cfg(test)]
    pub(super) set_login_item_for_test: Option<fn(bool) -> locust_core::login_item::LoginItemState>,
    pub data_folder: String,
    pub error: String,
    /// Locust's door, as its switches stand (None when this window has no door).
    pub door: Option<locust_core::door::State>,
    pub door_job: Latest<Result<locust_core::door::State, String>>,
    door_change: Option<(locust_core::engine_api::DoorChange, u64)>,
    door_failure: String,
    door_mount: u64,
    /// A remounted page reads after an accepted change, not a snapshot from before it.
    door_read_after_press: bool,
    /// "When an agent cannot go on": the person's pick, and the agents that can carry work on here.
    pub plan_runs_out: Option<locust_core::carry_on::PlanRunsOut>,
    pub carry_choices: Vec<String>,
    /// "AI agents & accounts": what discovery found (None until the first check lands), and the check itself.
    pub agents: Option<Vec<locust_core::agents::Found>>,
    pub agents_job: Latest<locust_core::discovery_service::Answered>,
    /// An actual discovery failure, distinct from a completed list with no usable agent.
    pub(crate) agents_discovery_error: bool,
    /// The re-asks after the first check (App.tsx's give-up budget): sweeps answered so far, whether the window has
    /// stopped asking an agent that will not answer, and the wait before the next ask.
    pub agent_sweeps: u8,
    pub agents_gave_up: bool,
    pub agents_recheck: Latest<()>,
    /// Agents whose late check has finished, by the host's word, not yet read back (App.tsx `finishedChecks`).
    pub agents_finished: std::collections::HashSet<String>,
    /// What each agent has of its own (runtime_artifacts.rs, CliArtifacts.tsx): the list, which agents it was read for,
    /// the read itself, and which agents' folds are open.
    pub artifacts: Vec<locust_core::runtime_artifacts::RuntimeArtifact>,
    pub artifacts_for: Option<Vec<String>>,
    pub artifacts_job: Latest<Vec<locust_core::runtime_artifacts::RuntimeArtifact>>,
    pub artifacts_open: std::collections::HashSet<String>,
    /// What each agent has set up for itself (runtime_setup.rs, Screens.tsx's RuntimeSetupLine): the setups by agent,
    /// which project folder and agents they were read for, and the read itself.
    pub setup: std::collections::BTreeMap<String, locust_core::runtime_setup::RuntimeSetup>,
    pub setup_for: Option<(Option<String>, Vec<String>)>,
    pub setup_job: Latest<std::collections::BTreeMap<String, locust_core::runtime_setup::RuntimeSetup>>,
    /// "OWN COPIES": the project folder's teammate copies, and what a Remove came back with.
    pub own_copies: Option<crate::own_copies::OwnCopies>,
    pub check_command: TextEdit,
    project_folder: project_folder_settings::ProjectFolder,
    /// "Privacy & data": storage report, retention, and backup/restore state.
    pub privacy: crate::backup_section::PrivacyPanelState,
    /// "Your phone": the phone host's switch and link (None when this window has no phone host).
    pub phone: Option<locust_core::phone_host::PhoneSettings>,
    /// "Your account": sealed profile copy status and card state.
    pub account: crate::your_account_section::AccountPanelState,
    /// "Updates": current update state, any install refusal, whether an install was started, and an optional service.
    pub update: locust_core::updates::AppUpdateState,
    pub update_refusal: Option<String>,
    pub update_installing: bool,
    pub update_service: Option<AppUpdates>,
    /// The service of a copy with a feed, being made away from the window's thread.
    update_making: Latest<AppUpdates>,
    /// The newer release a copy that cannot replace itself is told about (update_banner.rs).
    pub(super) by_hand: crate::update_banner::ByHand,
    update_jobs: settings_updates_job::UpdateJobs,
    /// "Voice typing": the model picked, whether a key is kept, and the key field.
    pub voice: crate::voice_settings::Line,
    pub select: components::SelectState,
}

/// A radio's name to a screen reader, with ", chosen" on the one picked (Electron's aria-checked).
fn chosen_label(label: &str, chosen: bool) -> String {
    format!("{label}{}", if chosen { ", chosen" } else { "" })
}

/// The line under "When it fails" (CheckAfterEditsRow): what happens to a failure, in the folder's own choice.
pub(super) fn check_fix_note(has_check: bool, fix_tries: Option<u32>) -> String {
    match fix_tries {
        None if has_check => "What is new in the failure is shown under the turn, with a button to send it to the teammate.".into(),
        None => "Save a check first. Then a failure can be shown to you, or sent back to the teammate to fix.".into(),
        Some(tries) => format!(
            "After a turn you sent, what is new in the failure goes back to the same teammate, on the same model, until the check passes: {tries} time{} at most, and it stops sooner when a fix changes nothing. Each fix is one more turn.",
            if tries == 1 { "" } else { "s" }
        ),
    }
}

/// Reads whether Locust starts when the person logs in (the Startup switch), for Settings and the routines screen.
pub(super) fn read_login_item(s: &mut State) {
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let item = locust_core::login_item::LoginItem::new(
        crate::os_hosts::login_item(),
        crate::os_hosts::packaged(),
        std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
        platform,
    );
    s.settings_panel.login_item = item.read();
}

pub(super) fn open(s: &mut State) {
    leave_door(s);
    crate::pages::show(s, crate::pages::Page::Settings);
    s.settings_panel.needs_unmount = true;
    s.settings_panel.select = Default::default();
    forget_forms(s);
    // SettingsScreen mounts fresh each time it opens (App.tsx renders it only on the settings screen), so its
    // `useState('')` search starts empty (Screens.tsx:1946).
    s.settings_panel.search = TextEdit::default();
    s.settings_panel.landed = (None, None);
    // Electron Screens.tsx 1943: Settings opens on General (`app`) unless a caller names another page.
    s.settings_panel.page = SettingsPageId::from_str("app");
    // Its App children are mounted by reload; the first navigation should see App as the prior page.
    s.settings_panel.landed = (Some(SettingsPageId::App), None);
    reload(s);
    build_update_service(s);
    if !s.home.changelog_read {
        crate::home_panel::refresh_changelog(s);
    }
}

type AppUpdates = locust_core::updates::UpdateService<Box<dyn locust_core::updates::UpdaterLike>>;

/// The app's update service at launch, as Electron builds its own (main/index.ts), not when Settings first opens. From
/// the window's poll, once its first frame has been drawn, or at once for a window that starts hidden and has none to
/// wait for. Only in a window its `setup` has wired: a test's own window has no updates unless it asks for them.
pub(super) fn launch_update_service(s: &mut State, tx: &rune::Tx) {
    if s.settings_panel.update_service.is_none() && s.send_waker.is_some() && (rune::commit_generation() > 0 || !tx.shown()) {
        build_update_service(s);
    }
}

/// Builds the service once, at launch, or when Settings opens if it is open before that: through updates.rs's
/// `this_copys_update_service`, so the Mac self-updater is in `NoFeedUpdater`'s place only when
/// LOCUST_NATIVE_SELF_UPDATE=1 and LOCUST_NATIVE_UPDATE_FEED is set. Off (the default) it is held back as no-feed and
/// never fetches, downloads or replaces anything. A service already there is kept.
fn build_update_service(s: &mut State) {
    // A picture or a scripted run never updates anything.
    let headless = crate::HEADLESS.load(std::sync::atomic::Ordering::Relaxed);
    let feed = if headless { None } else { locust_core::updates::this_copys_feed() };
    let version = if s.home.current_version.is_empty() { env!("CARGO_PKG_VERSION").to_owned() } else { s.home.current_version.clone() };
    let waker = s.send_waker.clone();
    let lane_file = settings_updates_job::lane_file(s.data.as_ref());
    if let Some(feed) = feed.clone() {
        let version = version.clone();
        s.settings_panel.by_hand.start(waker.clone(), move || locust_core::mac_self_update::by_hand(&feed, &version));
    }
    build_update_service_with(s, feed, move |feed| {
        locust_core::updates::this_copys_update_service(
            feed,
            lane_file.as_deref(),
            &version,
            std::sync::Arc::new(|| locust_core::engine_api::api().running().len()),
            // Install and restart: the installer's own step is held for the end of the window's quit, which the press
            // asks for (quit_to_install.rs).
            std::sync::Arc::new(|then| crate::quit_to_install::LAST_STEP.hold(then)),
            // A version found or downloaded while the window rests wakes it, and `update_banner::poll` shows it.
            std::sync::Arc::new(move |_| {
                if let Some(wake) = &waker {
                    wake();
                }
            }),
        )
    });
}

/// With no feed the service is made here: memory only, and `keep_looking` sets no timer and starts no thread. With a
/// feed it is made by a job, since making the self-updater reads the disk, and looks from then on.
fn build_update_service_with(s: &mut State, feed: Option<String>, make: impl FnOnce(Option<&str>) -> AppUpdates + Send + 'static) {
    let panel = &mut s.settings_panel;
    if panel.update_service.is_some() || panel.update_making.is_pending() {
        return;
    }
    if let Some(svc) = panel.update_making.take() {
        panel.update_service = Some(svc);
        return;
    }
    let make = move |feed: Option<&str>| {
        let svc = make(feed);
        let _ = svc.keep_looking();
        svc
    };
    match feed {
        None => {
            let svc = make(None);
            panel.update = svc.state();
            panel.update_service = Some(svc);
        }
        Some(feed) => {
            if let Some(waker) = &s.send_waker {
                panel.update_making.set_waker(waker.clone());
            }
            panel.update_making.request(feed, move |feed| make(Some(&feed)));
        }
    }
}

/// A window drawn again after a failure (window_fallback.rs) keeps the service it had: a second one would look for
/// updates beside the first.
pub(super) fn keep_update_service(from: &mut State, to: &mut State) {
    let (from, to) = (&mut from.settings_panel, &mut to.settings_panel);
    to.update = std::mem::take(&mut from.update);
    to.update_service = from.update_service.take();
    to.update_making = std::mem::take(&mut from.update_making);
    to.by_hand = std::mem::take(&mut from.by_hand);
}

fn active_project_folder(s: &State) -> Option<String> {
    s.home.folder_path.clone().filter(|p| !p.trim().is_empty())
}

fn reload(s: &mut State) {
    s.settings_panel.check_command = std::mem::take(&mut s.settings_panel.check_command).html_input_max_length(500);
    let active_ws = active_project_folder(s)
        .map(|p| workspace_settings::workspace_id_for(std::path::Path::new(&p)));
    match &s.data {
        None => {
            s.settings_panel.error = "Native data folder could not be determined.".into();
        }
        Some(store) => {
            s.settings_panel.data_folder = store.root().display().to_string();
            match workspace_settings::load(store) {
                Ok(settings) => {
                    let saved_cmd = active_ws
                        .as_deref()
                        .and_then(|ws| settings.check_commands.get(ws))
                        .cloned()
                        .unwrap_or_default();
                    s.settings_panel.check_command.replace_text(saved_cmd);
                    s.settings_panel.code_font_refresh |= s.settings_panel.settings.code_font != settings.code_font || s.settings_panel.settings.reply_font != settings.reply_font;
                    s.settings_panel.settings = settings;
                    s.settings_panel.error.clear();
                }
                Err(e) => s.settings_panel.error = e,
            }
            s.settings_panel.plan_runs_out = locust_core::people::team(store)
                .ok()
                .and_then(|team| locust_core::carry_on::parse_plan_runs_out(&team["settings"]["planRunsOut"]));
            s.settings_panel.carry_choices = locust_core::carry_on::installed_runtimes();
            let prefs = workspace_settings::load_appearance(store);
            s.settings_panel.look = prefs.look;
            s.settings_panel.glass_ground = prefs.glass_ground;
            s.settings_panel.keep_running = locust_core::keep_awake::read_keep_running(
                &store.root().join(locust_core::keep_awake::BACKGROUND_FILE),
            );
            s.settings_panel.stay_awake = locust_core::keep_awake::read_stay_awake(
                &store.root().join(locust_core::keep_awake::AWAKE_FILE),
            );
            apply_theme(s, prefs.theme);
            read_login_item(s);
            crate::phone_section::read(s);
            crate::your_account_section::read(s);
            crate::voice_settings::read(s);
        }
    }
    request_door_read(s);
    crate::agents_section::request(s);
    crate::github_section::request(s);
    crate::skills_from_github::reload(s);
    crate::chat_apps_section::reload(s);
    crate::claude_app_card::request(s);
    crate::agent_accounts_card::reload(s);
    crate::people_panel::reload_rules(s);
    crate::own_models_card::reload(s);
    crate::connectors_section::request(s, false);
    crate::backup_section::reload(s);
    let folder = active_project_folder(s);
    crate::own_copies::reload(s, folder);
    project_folder_settings::reload(s);
    crate::scout_cards::request_refresh_state(s);
}

/// ⌘O: Normal or Verbose steps, remembered (App.tsx `toggleTranscriptView`). A window whose store refuses still
/// switches for this moment.
pub(super) fn toggle_transcript_view(s: &mut State) {
    let settings = &mut s.settings_panel.settings;
    settings.transcript_view = if settings.verbose() { "normal" } else { "verbose" }.into();
    persist(s, "transcriptView");
}

/// Writes the one setting the person just changed, laid over what the file holds: a paired browser may have changed
/// another since this window read them (teammate-store.ts:1083, 0.850).
fn persist(s: &mut State, key: &str) {
    let Some(store) = s.data.clone() else {
        s.settings_panel.error = "Native data folder could not be determined.".into();
        return;
    };
    let patch = serde_json::json!({ key: workspace_settings::settings_to_json(&s.settings_panel.settings)[key] });
    match workspace_settings::write_settings(&store, &patch) {
        Ok(_) => {
            s.settings_panel.error.clear();
            // memoryMode is read by people::brief and memory acceptance.
        }
        Err(e) => s.settings_panel.error = e,
    }
}

fn apply_code_font(font: &str, tx: &mut Tx) {
    let (sans, mono) = crate::look::families_for(font);
    tx.set_font_families(sans, mono);
}

fn forget_forms(s: &mut State) {
    s.agent_accounts.forget_forms();
    own_agents_section::leave(s);
    chat_apps_lifecycle::forget_forms(s);
    crate::your_account_section::reset_confirmations(s);
}

/// App.tsx:9761 unmounts Settings when the selected screen changes. Native's Escape and screen
/// navigation already clear `open`; the next window tick forgets the local forms, not saved state.
fn forget_closed_settings(s: &mut State) -> bool {
    if crate::pages::is(s, crate::pages::Page::Settings) {
        s.settings_panel.needs_unmount = true;
        return false;
    }
    if !std::mem::take(&mut s.settings_panel.needs_unmount) {
        return false;
    }
    s.settings_panel.landed = (None, None);
    leave_door(s);
    forget_forms(s);
    s.settings_panel.select = Default::default();
    true
}

/// Settings' window tick: unmount its local forms and apply a fresh code-font reading.
pub(super) fn sync_code_font(s: &mut State, tx: &mut Tx) -> bool {
    let unmounted = forget_closed_settings(s);
    let update_changed = settings_updates_job::tick(s, tx);
    crate::agent_accounts_card::schedule(s, tx);
    let mut refresh = std::mem::take(&mut s.settings_panel.code_font_refresh);
    if let Some((settings, file)) = crate::phone_section::take_desk_settings(s) {
        s.layout_pref = settings.layout.clone();
        s.settings_panel.settings = settings;
        crate::people_panel::settings_changed_elsewhere(s, &file);
        refresh = true;
    }
    if refresh {
        apply_code_font(&s.settings_panel.settings.code_font, tx);
    }
    refresh || unmounted || update_changed
}

fn set_reply_font(s: &mut State, font: &str) {
    let result = s.data.as_ref().ok_or_else(|| "Native data folder could not be determined.".to_owned())
        .and_then(|store| workspace_settings::write_native_font(store, "replyFont", font));
    match result {
        Ok(settings) => {
            s.settings_panel.error.clear();
            s.settings_panel.settings.reply_font = settings.reply_font;
        }
        Err(error) => s.settings_panel.error = error,
    }
}

fn set_code_font(s: &mut State, font: &str, tx: &mut Tx) {
    let result = s.data.as_ref().ok_or_else(|| "Native data folder could not be determined.".to_owned())
        .and_then(|store| workspace_settings::write_native_font(store, "codeFont", font));
    match result {
        Ok(settings) => {
            s.settings_panel.error.clear();
            s.settings_panel.settings.code_font = settings.code_font;
            apply_code_font(&s.settings_panel.settings.code_font, tx);
        }
        Err(error) => s.settings_panel.error = error,
    }
}



pub(super) fn apply_theme(s: &mut State, theme: ThemeChoice) {
    s.settings_panel.theme = theme;
    s.appearance = theme.to_appearance();
    if let Some(set_native) = s.native_appearance {
        set_native(theme);
    }
}

pub(super) fn set_theme(s: &mut State, theme: ThemeChoice) {
    apply_theme(s, theme);
    save_appearance_panel(s);
}

fn set_look(s: &mut State, look: LookChoice) {
    s.settings_panel.look = look;
    // The window changes in place, and a glass refused before is asked for again (main/index.ts:9682-9684).
    crate::window_glass::attach_glass(s);
    save_appearance_panel(s);
}

fn set_glass_ground(s: &mut State, ground: GlassGround) {
    s.settings_panel.glass_ground = ground;
    save_appearance_panel(s);
}

fn save_appearance_panel(s: &mut State) {
    let prefs = AppearancePrefs {
        theme: s.settings_panel.theme,
        look: s.settings_panel.look,
        glass_ground: s.settings_panel.glass_ground,
    };
    if let Some(store) = &s.data
        && let Err(e) = workspace_settings::save_appearance(store, prefs)
    {
        s.settings_panel.error = e;
    }
}

/// Screens.tsx's Sidebar line: Auto follows the window, Full and Rail hold whatever its width.
fn sidebar_line(s: &State, p: &Palette, first: bool) -> El {
    let pref = s.layout_pref.as_str();
    let l = crate::look::controls::Look::of(p);
    let choices = [("auto", "Auto"), ("wide", "Full"), ("compact", "Rail")].into_iter().map(|(value, label)| {
        let on = pref == value || (value == "auto" && !matches!(pref, "wide" | "compact"));
        components::segmented_choice(&l, &format!("settings-sidebar-{value}"), label, on)
            .on_press(move |s: &mut State| {
                if appearance_row_active(s, "Sidebar") { crate::rail::choose_layout(s, value); }
            })
    });
    appearance_line(&l, "settings-line-sidebar", first,
        components::line_words(&l, "Sidebar", &crate::rail::layout_lede(pref, s.layout_compact.get())),
        components::segmented(&l, "settings-sidebar", "Sidebar layout", choices))
}

/// The heading Electron's General page gives the door.
const DOOR_HEADING: &str = "Let your other AI apps use Locust";

/// Reply text size (Screens.tsx, Appearance): how big a teammate's reply is set, with the person's own messages and the
/// question cards growing with it. Saved at once; the words below the name say what the choice is.
fn reply_size_line(s: &State, l: &crate::look::controls::Look, p: &Palette, first: bool) -> El {
    let chosen = s.settings_panel.settings.reply_size.as_str();
    let lede = match chosen {
        "largest" => "Largest. For reading at a distance, or a long reply you want to sit with.",
        "large" => "Large. A step up without turning the thread into a slide.",
        _ => "Standard. The size a reply has always been set at.",
    };
    let choices = [("standard", "Standard"), ("large", "Large"), ("largest", "Largest")].into_iter().map(|(option, label)| {
        let on = chosen == option || (option == "standard" && !matches!(chosen, "large" | "largest"));
        let choice = components::segmented_choice(l, &format!("settings-reply-size-{option}"), label, on);
        // Keep the selected-control paint pinned by the existing Reply size case.
        let choice = if on { choice.fill(p.selected) } else { choice };
        choice.on_press(move |s: &mut State| {
            if appearance_row_active(s, "Reply text size") {
                s.settings_panel.settings.reply_size = option.into();
                persist(s, "replySize");
            }
        })
    });
    appearance_line(l, "settings-line-reply-size", first,
        components::line_words(l, "Reply text size", lede),
        components::segmented(l, "settings-reply-size", "How big to set a reply", choices))
}

/// Screens.tsx "Plans" (Teammates): whether teammates that can keep a todo list are asked to. Read by the brief
/// (`people.rs`, `briefing::standing_formats`) from the saved settings.
pub(super) const PLANS_ON: &str =
    "Asking for a plan. Teammates that can keep a todo list are asked to, and the board fills in as they work.";
pub(super) const PLANS_OFF: &str = "Not asking. A teammate keeps a list only if it decides to on its own.";

fn plans_line(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let on = s.settings_panel.settings.keep_a_todo_list;
    let said = if on { "Stop asking teammates to keep a todo list" } else { "Ask teammates to keep a todo list" };
    let knob = crate::look::controls::switch(&l, on, said, false).key("settings-plans").on_press(|s: &mut State| {
        s.settings_panel.settings.keep_a_todo_list = !s.settings_panel.settings.keep_a_todo_list;
        persist(s, "keepATodoList");
    });
    teammates_line(s, &l, "settings-line-plans", "plans", true, components::line_words(&l, "Plans", if on { PLANS_ON } else { PLANS_OFF }), knob)
}

/// Screens.tsx "Your skills" (Teammates): whether Claude Code teammates may use the person's own skills. Read when a
/// run starts (`native.rs`, `claudeOwnSkills`).
pub(super) const OWN_SKILLS_ON: &str = "Lent. Claude Code teammates can use your own skills as well as the folder's.";
pub(super) const OWN_SKILLS_OFF: &str = "Not lent. Claude Code teammates use the folder's skills, not yours.";

fn own_skills_line(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let on = s.settings_panel.settings.claude_own_skills;
    let said = if on { "Stop lending your skills to Claude Code teammates" } else { "Lend your skills to Claude Code teammates" };
    let knob = crate::look::controls::switch(&l, on, said, false).key("settings-own-skills").on_press(|s: &mut State| {
        s.settings_panel.settings.claude_own_skills = !s.settings_panel.settings.claude_own_skills;
        persist(s, "claudeOwnSkills");
    });
    let lede = if on { OWN_SKILLS_ON } else { OWN_SKILLS_OFF };
    teammates_line(s, &l, "settings-line-own-skills", "own-skills", true, components::line_words(&l, "Your skills", lede), knob)
}

/// Screens.tsx "Boot screen" (Appearance): how much of the boot screen to draw. Home's glass reads it
/// (`home_cover::lighting_plan`).
fn boot_screen_line(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let tube = s.settings_panel.settings.tube.as_str();
    let lede = match tube {
        "off" => "Off. Locust goes straight to the workspace while it finds your AI agents.",
        "subtle" => "Subtle. The screen without the flicker or the glare.",
        _ => "Full. The whole monitor while your AI agents are found.",
    };
    let choices = [("full", "Full"), ("subtle", "Subtle"), ("off", "Off")].into_iter().map(|(option, label)| {
        components::segmented_choice(&l, &format!("settings-boot-screen-{option}"), label, tube == option)
            .on_press(move |s: &mut State| {
                if appearance_row_active(s, "Boot screen") {
                    s.settings_panel.settings.tube = option.into();
                    persist(s, "tube");
                }
            })
    });
    components::setting_row("settings-line-boot-screen-row",
        components::line_words(&l, "Boot screen", lede),
        components::segmented(&l, "settings-boot-screen", "How much of the boot screen to draw", choices))
}

/// A line inside the Teammates box (Screens.tsx:2859–2984).
fn teammates_line(s: &State, l: &crate::look::controls::Look, key: &str, fold: &'static str, divided: bool, words: El, control: El) -> El {
    let mut line = col().key(key.to_owned()).w_full().py(14.0);
    if divided {
        // The inset gradient is paint and adds no height (shell.css:25649–25655).
        line = line.child(el().key(format!("{key}-hairline")).pin(Some(0.0), Some(0.0), Some(0.0), None)
            .h(1.0).fill(l.c("text-primary").alpha(0.08)));
    }
    line.child(components::setting_row(&format!("{key}-row"), words.grow(1.0).shrink().min_w(0.0), control))
        // The more specific --line rule at shell.css:13155–13158 wins.
        .child(components::section_more(s, l, fold).mt(2.0))
}

/// In the pane, Electron's former subrow inset is reset to 0 with an inset
/// hairline (shell.css:25761–25768,25780–25786). Keep the approved More
/// collapse inside the 58ch text column.
fn door_line(l: &crate::look::controls::Look, key: &str, sub: bool, words: El, control: El) -> El {
    let line = components::setting_row(&format!("{key}-row"), words, control);
    let outer = col().key(key.to_owned()).w_full();
    if sub {
        outer.mt(14.0).pt(14.0)
            .child(el().key(format!("{key}-hairline")).pin(Some(0.0), Some(0.0), Some(0.0), None).h(1.0)
                .fill(l.c("text-primary").alpha(0.08)).a11y_hidden())
            .child(line)
    } else {
        outer.child(line)
    }
}

#[allow(clippy::too_many_arguments)]
fn setting_line(s: &State, l: &crate::look::controls::Look, heading: &str, lede: &str, fold: &str, more: &[&str], on: bool, sub: bool, press: fn(&mut State)) -> El {
    let words = components::line_words(l, heading, lede).child(switch_more(s, l, fold, more));
    let key = format!("settings-line-{}", heading.to_lowercase().replace(' ', "-"));
    let busy = door_switch_busy(s);
    let mut knob = crate::look::controls::switch(l, on, heading, busy);
    if !busy { knob = knob.on_press(press); }
    door_line(l, &key, sub, words, knob)
}

#[derive(Clone, Copy)]
enum SetupLine { Claude, Codex, OpenClaw }

impl SetupLine {
    fn value(self, door: &locust_core::door::State) -> Option<&str> {
        match self {
            Self::Claude => door.claude_command.as_deref(),
            Self::Codex => door.codex_config.as_deref(),
            Self::OpenClaw => door.openclaw_command.as_deref(),
        }
    }

    fn copy_name(self) -> &'static str {
        match self {
            Self::Claude => "the Claude Code command",
            Self::Codex => "the Codex settings",
            Self::OpenClaw => "the OpenClaw command",
        }
    }
}

/// LocustMcpSettings.tsx:129–144, shell.css:12890–12928 and CopyButton.tsx:43–50.
fn setup_block(s: &State, l: &crate::look::controls::Look, said: &str, kind: SetupLine, command: Option<&str>) -> El {
    let mut code = row().w_full().gap(l.t.px("space-2"))
        .child(text(command.unwrap_or_default().to_owned()).font(crate::look::type_::LABEL.mono().lh(12.0 * 1.42))
            .color(l.c("text-secondary")).grow(1.0).min_w(0.0).wrap_anywhere().selectable(true));
    if let Some(command) = command {
        let word = crate::reply_actions::copy_label(s.copy_feedback.as_ref(), command, std::time::Instant::now());
        let copied = word == "Copied";
        let name = kind.copy_name();
        let copy = row().min_w(26.0).h(26.0).px(6.0).gap(4.0).center().self_start()
            .radius(l.t.px("radius-control")).hover_group().hover(l.c("hover-surface"))
            .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
            .role("button").label(crate::reply_actions::copy_accessible_name(word, name))
            .help(if word == "Not copied" { crate::reply_actions::CLIPBOARD_REFUSED } else { word })
            .child(crate::look::controls::glyph(l, if copied { &crate::look::icons::CHECK } else { &crate::look::icons::COPY },
                12.0, Some(l.c("text-muted"))).group_color(l.c("text-secondary")))
            .children((word != "Copy").then(|| crate::reply_actions::copy_receipt(l, word, l.c("text-secondary"))));
        let previous = command.to_owned();
        code = code.child(copy.on_press_tx(move |s: &mut State, tx| {
            if !s.settings_panel.folds.is_open(BY_HAND_KEY) || door_managed() {
                return;
            }
            let actual = s.settings_panel.door.as_ref().filter(|d| d.settings.enabled).and_then(|d| kind.value(d));
            if actual == Some(previous.as_str()) {
                let copied = previous.clone();
                tx.copy_with_status(previous.clone(), move |s: &mut State, ok, tx| {
                    s.copy_feedback = Some(crate::reply_actions::settle_copy_feedback(&copied, ok, std::time::Instant::now()));
                    tx.wake_after(crate::reply_actions::copy_said(ok).1);
                });
            }
        }));
    }
    col().w_full()
        .child(components::note(l, said).pretty_lines().my(12.0))
        .child(code)
}

fn door_managed() -> bool {
    locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "otherApps").is_some()
}

const DOOR_READ_FAILED: &str = "The server setting could not be read. Its previous choice is unchanged.";
const DOOR_CHANGE_FAILED: &str = "The server setting could not be changed. Its previous choice is unchanged.";

/// LocustMcpSettings.tsx:24–48: one busy state for changes to the server and to the Claude app. Its independent
/// initial read does not forbid a Claude action; cancel that read before the action can change server state.
pub(super) fn door_mutating(s: &State) -> bool {
    use locust_core::engine_api::DoorChange;
    s.settings_panel.door_change.is_some_and(|(change, _)| change != DoorChange::Read)
}

fn door_switch_busy(s: &State) -> bool {
    s.settings_panel.door_change.is_some() || s.claude_app.busy
}

fn door_section_shown(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings) && shown_page(s) == Some(SettingsPageId::App)
}

pub(super) fn door_confirmed_by_claude(s: &mut State, door: locust_core::door::State) {
    s.settings_panel.door = Some(door);
    s.settings_panel.door_read_after_press = false;
}

pub(super) fn before_claude_door_press(s: &mut State) {
    use locust_core::engine_api::DoorChange;
    if s.settings_panel.door_change.is_some_and(|(change, _)| change == DoorChange::Read) {
        s.settings_panel.door_job.cancel();
        s.settings_panel.door_change = None;
        s.settings_panel.door_read_after_press = true;
    }
}

fn leave_door(s: &mut State) {
    s.settings_panel.door_mount = s.settings_panel.door_mount.wrapping_add(1);
    before_claude_door_press(s);
    s.settings_panel.door_read_after_press = false;
    s.settings_panel.door_failure.clear();
}

fn request_door_read(s: &mut State) {
    use locust_core::engine_api::DoorChange;
    if door_mutating(s) || s.claude_app.busy {
        s.settings_panel.door_read_after_press = true;
        return;
    }
    if s.settings_panel.door_change.is_some() { return; }
    if crate::door_request().is_none() {
        return; // Electron's missing optional bridge does not answer.
    }
    request_door(s, DoorChange::Read);
}

fn request_door(s: &mut State, change: locust_core::engine_api::DoorChange) {
    use locust_core::engine_api::DoorChange;
    if door_switch_busy(s) { return; }
    let read = change == DoorChange::Read;
    if !read { s.settings_panel.door_failure.clear(); }
    let Some(host) = crate::door_request() else {
        if !read { s.settings_panel.door_failure = DOOR_CHANGE_FAILED.into(); }
        return;
    };
    s.settings_panel.door_change = Some((change, s.settings_panel.door_mount));
    s.settings_panel.door_job.request((host, change), |(host, change)| {
        // A fault still answers the one pending press; never leave a disabled switch forever.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| host(change)))
            .unwrap_or_else(|_| Err(String::new()))
    });
}

/// LocustMcpSettings.tsx:18–29: a failed call does not manufacture new switch values. A late read of an unmounted
/// section is dropped; an accepted mutation still completes and its real state is kept, never started a second time.
pub(super) fn poll_door(s: &mut State) -> bool {
    use locust_core::engine_api::DoorChange;
    let mounted = door_section_shown(s);
    if !mounted && s.settings_panel.door_change.is_some_and(|(change, _)| change == DoorChange::Read) {
        before_claude_door_press(s);
        s.settings_panel.door_read_after_press = false;
    }
    let mut changed = false;
    if let Some(answer) = s.settings_panel.door_job.take() {
        if let Some((change, mount)) = s.settings_panel.door_change.take() {
            match answer {
                Ok(state) => s.settings_panel.door = Some(state),
                Err(_) if mounted && mount == s.settings_panel.door_mount => {
                    s.settings_panel.door_failure = if change == DoorChange::Read { DOOR_READ_FAILED } else { DOOR_CHANGE_FAILED }.into();
                }
                Err(_) => {}
            }
            changed = true;
        }
    }
    if mounted && s.settings_panel.door_read_after_press && !door_switch_busy(s) {
        s.settings_panel.door_read_after_press = false;
        request_door_read(s);
        changed = true;
    }
    changed
}

fn door_option_available(s: &State) -> bool {
    door_section_shown(s) && !door_switch_busy(s) && s.settings_panel.door.as_ref().is_some_and(|door| door.settings.enabled) && !door_managed()
}

fn toggle_door(s: &mut State) {
    if !door_section_shown(s) || door_switch_busy(s) || s.settings_panel.door.is_none() || door_managed() { return; }
    let on = s.settings_panel.door.as_ref().is_some_and(|d| d.settings.enabled);
    request_door(s, locust_core::engine_api::DoorChange::Enabled(!on));
}

fn toggle_own_mode(s: &mut State) {
    if !door_option_available(s) { return; }
    let on = s.settings_panel.door.as_ref().is_some_and(|d| d.settings.own_mode);
    request_door(s, locust_core::engine_api::DoorChange::OwnMode(!on));
}

fn toggle_editor_answers(s: &mut State) {
    if !door_option_available(s) { return; }
    let on = s.settings_panel.door.as_ref().is_some_and(|d| d.settings.editor_answers);
    request_door(s, locust_core::engine_api::DoorChange::EditorAnswers(!on));
}

fn toggle_conversations(s: &mut State) {
    if !door_option_available(s) { return; }
    let on = s.settings_panel.door.as_ref().is_some_and(|d| d.settings.conversations);
    request_door(s, locust_core::engine_api::DoorChange::Conversations(!on));
}

/// Screens.tsx "Auto mode": one setting line, the switch named for what it controls. Off unless picked; the
/// organization can hold it off (`mode_allowed(.., "auto")`), and then the switch is drawn but does nothing.
/// Screens.tsx:2863–2878 puts the state in the lede; its separate explanation follows below the row.
pub(super) const AUTO_ON: &str = "On. A run started in Auto goes ahead without asking and is not kept to the project folder.";
pub(super) const AUTO_OFF: &str = "Off. Teammates may change files inside the project folder and nowhere else.";

fn auto_mode_section(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let managed = !locust_core::org_policy::mode_allowed(Some(&locust_core::org_policy::current()), "auto");
    let on = s.settings_panel.settings.auto_mode;
    let mut words = col().gap(1.0)
        .child(text("Auto mode").role("heading").level(2)
            .font(rune::TextStyle { weight: 500.0, ..type_::BODY }).color(l.c("text-primary")).wrap());
    if managed {
        // ManagedPolicyNote in organizationPolicy.tsx:7–9 is a Settings note, without punctuation.
        words = words.child(components::note(&l, "Set by your organization"));
    }
    words = words.child(components::note(&l, if on { AUTO_ON } else { AUTO_OFF }));
    let mut knob = crate::look::controls::switch(&l, on, "Auto mode", managed).key("settings-auto-mode");
    if !managed {
        knob = knob.on_press(|s: &mut State| {
            s.settings_panel.settings.auto_mode = !s.settings_panel.settings.auto_mode;
            persist(s, "autoMode");
        });
    }
    teammates_line(s, &l, "settings-line-auto-mode", "auto-mode", false, words, knob)
}

/// What the fold under a switch says (review change 6): the switch shows on or off, so its line says only what it does,
/// and the rules and exceptions its paragraph used to give wait behind this.
pub(crate) const MORE: &str = "More";

/// The fold under one switch's line (review change 6): "More" (`more-<key>`, a button that says whether it is open),
/// and once pressed the words the switch's paragraph used to say (`more-<key>-text`). Shut until pressed; kept open or
/// shut by `settings_panel.folds` under `more-<key>`, so each switch's fold opens on its own and stays as left.
pub(crate) fn switch_more(s: &State, l: &crate::look::controls::Look, key: &str, paragraphs: &[&str]) -> El {
    let fold = format!("more-{key}");
    let open = s.settings_panel.folds.is_open(&fold);
    let chevron = if open { &crate::look::icons::CHEVRON_DOWN } else { &crate::look::icons::CHEVRON_RIGHT };
    let summary = row()
        .key(fold.clone())
        .role("button")
        .label(MORE)
        .expanded(open)
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .gap(6.0)
        .center_y()
        .child(crate::look::controls::glyph(l, chevron, 10.0, Some(l.c("text-muted"))))
        .child(text(MORE).font(l.ty.body).color(l.c("text-muted")));
    let toggle = fold.clone();
    let mut body = col().w_full().gap(4.0).child(summary.on_press(move |s: &mut State| s.settings_panel.folds.toggle(&toggle)));
    if open {
        let mut words = col().key(format!("{fold}-text")).w_full().gap(8.0).pt(4.0);
        for paragraph in paragraphs.iter().filter(|p| !p.is_empty()) {
            words = words.child(text((*paragraph).to_owned()).font(l.ty.body).color(l.c("text-muted")).wrap());
        }
        body = body.child(words);
    }
    body
}

/// The door's four switches (LocustMcpSettings.tsx:56, :66, :80, :90), each in one line of what it does (review change
/// 6). What each used to say after its "On." or "Off." is under its More, every fact kept (`door_more` and the rest).
const DOOR_OFF: &str = "Off. No local server is listening.";
pub(crate) const DOOR_LINE: &str = "Lets other apps on this computer ask your teammates, run your routines and read replies.";
pub(crate) const OWN_MODE_LINE: &str = "Lets a turn another app starts use the teammate's own mode, so it can edit files.";
pub(crate) const EDITOR_ANSWERS_LINE: &str = "Lets an editor approve or deny the cards for a turn it started.";
pub(crate) const CONVERSATIONS_LINE: &str = "Lets an app see and continue your conversations, not only the ones it started.";
pub(crate) const EDITOR_ANSWERS_ON: &str = "An editor that starts a turn can approve or deny that turn’s cards there. Questions are still answered here, and no app can answer a card for a turn it did not start.";
pub(crate) const EDITOR_ANSWERS_OFF: &str = "Cards for a turn an editor starts wait in this window, and only you answer them.";
pub(crate) const CONVERSATIONS_ON: &str = "An app can list, read, continue and stop your conversations in this folder, with a teammate or without one, answer a question one asks you with choices, and carry one whose plan ran out on to another AI agent, by the same rules as its own: no higher mode, and approvals answered only here.";
pub(crate) const CONVERSATIONS_OFF: &str = "An app sees only the conversations it started. A turn it started that runs out can still be carried on to another AI agent.";

/// What the door's switch used to say after "On." or "Off.", under its More.
pub(crate) fn door_more(set: &locust_core::door::Settings) -> String {
    if set.enabled {
        format!(
            "Other apps on this computer can ask teammates, run your routines and read replies. {}, with no automatic teammate handoffs. Locust must be running; your AI account usage and monthly limits still apply.",
            if set.own_mode { "New turns use each teammate's own mode" } else { "New turns are Ask mode (read only)" }
        )
    } else {
        DOOR_OFF.to_owned()
    }
}

/// What "Use each teammate's own mode" used to say after "On." or "Off.", under its More.
pub(crate) fn own_mode_more(set: &locust_core::door::Settings) -> String {
    if set.own_mode {
        format!(
            "A turn another app starts runs in the mode the teammate is set to here, or the mode and folder the app asks for, so it can edit files. A folder must be one Locust knows or a worktree of one. {} Auto runs only if Auto is on in Settings.",
            if set.editor_answers {
                "Approval cards appear in this window, and an editor can answer the ones for turns it started."
            } else {
                "Approval cards appear in this window and only you can answer them."
            }
        )
    } else {
        "Every turn another app starts is Ask mode (read only), whatever mode the teammate is set to.".to_owned()
    }
}

/// LocustMcpSettings.tsx: the door's switch, and once it is on, each teammate's own mode, the person's
/// conversations, and the lines that add it to Claude Code and Codex.
#[cfg(test)]
fn door_section(s: &State, p: &Palette) -> El {
    door_section_at(s, p, true)
}

fn door_section_at(s: &State, p: &Palette, _first: bool) -> El {
    let l = crate::look::controls::Look::of(p);
    let managed = door_managed();
    let current = s.settings_panel.door.as_ref();
    let mut section = col().w_full();
    if managed || current.is_none() {
        // LocustMcpSettings.tsx:51–59,99–120: the off or loading switch is still drawn, and a
        // managed computer can remove/restart a Claude connection that was already added.
        let mut words = col().grow(1.0).shrink().min_w(0.0).gap(1.0)
            .child(text(DOOR_HEADING).role("heading").level(2)
                .font(rune::TextStyle { weight: 500.0, ..crate::look::type_::BODY }).color(l.c("text-primary")));
        if managed {
            words = words.child(components::note(&l, "Set by your organization"));
        }
        words = words.child(components::note(&l, DOOR_OFF));
        section = section.child(door_line(&l, "door-setting-readonly", false, words,
            crate::look::controls::switch(&l, false, DOOR_HEADING, true).key("door-switch")));
        if let Some(card) = crate::claude_app_card::section(s, p)
            .filter(|_| !managed || matches!(s.claude_app.connection, Some(locust_core::claude_app::Connection::Added { .. })))
        {
            section = section.child(card.transition(rune::Transition::none()));
        }
        if !s.settings_panel.door_failure.is_empty() {
            section = section.child(door_status(&l, &s.settings_panel.door_failure));
        }
        return section.key("door-card");
    }
    let door = current.expect("the ready door was checked above");
    let set = &door.settings;
    // LocustMcpSettings.tsx:55–59: when off, say so directly beside the switch.
    if set.enabled {
        section = section.child(setting_line(
            s, &l, DOOR_HEADING, DOOR_LINE, "door", &[&door_more(set)], true, false, toggle_door,
        ));
    } else {
        let words = components::line_words(&l, DOOR_HEADING, DOOR_OFF);
        let busy = door_switch_busy(s);
        let mut knob = crate::look::controls::switch(&l, false, DOOR_HEADING, busy);
        if !busy { knob = knob.on_press(toggle_door); }
        section = section.child(door_line(&l, "settings-line-let-your-other-ai-apps-use-locust", false, words, knob));
    }
    if set.enabled {
        section = section
            .child(setting_line(
                s,
                &l,
                "Use each teammate's own mode",
                OWN_MODE_LINE,
                "door-own-mode",
                &[&own_mode_more(set)],
                set.own_mode,
                true,
                toggle_own_mode,
            ));
        // EDITORS ANSWER ONLY WHEN YOU SAY SO (0.790): shown once an editor has connected, so nobody who has never
        // used one reads about it.
        if set.editor_seen || set.editor_answers {
            section = section.child(setting_line(
                s,
                &l,
                "Let editors answer cards for their own turns",
                EDITOR_ANSWERS_LINE,
                "door-editor-answers",
                &[if set.editor_answers { EDITOR_ANSWERS_ON } else { EDITOR_ANSWERS_OFF }],
                set.editor_answers,
                true,
                toggle_editor_answers,
            ));
        }
        section = section
            .child(setting_line(
                s,
                &l,
                "Let apps see your conversations",
                CONVERSATIONS_LINE,
                "door-conversations",
                &[if set.conversations { CONVERSATIONS_ON } else { CONVERSATIONS_OFF }],
                set.conversations,
                true,
                toggle_conversations,
            ));
    }
    if let Some(card) = crate::claude_app_card::section(s, p) {
        section = section.child(card.transition(rune::Transition::none()));
    }
    if set.enabled {
        section = section.child(by_hand_fold(s, &l, door));
    }
    if !s.settings_panel.door_failure.is_empty() {
        section = section.child(door_status(&l, &s.settings_panel.door_failure));
    } else if let Some(message) = &door.message {
        section = section.child(door_status(&l, message));
    }
    // One block of lines on the pane with hairlines between, as Electron's CSS draws them (pinned by settings_read_like_claudes_tests).
    section.key("door-card")
}

/// LocustMcpSettings.tsx:149–150: one status, not a duplicate policy note.
fn door_status(l: &crate::look::controls::Look, message: &str) -> El {
    components::setting_lede(l, "door-status", message.to_owned())
        .role("status").live_region(rune::LiveRegion::Polite)
}

/// The key under which `settings_panel.folds` keeps whether "by hand" is open.
pub(crate) const BY_HAND_KEY: &str = "door-by-hand";
pub(crate) const BY_HAND: &str = "Add Locust to Claude Code, Codex or OpenClaw by hand";

/// "Add Locust to Claude Code, Codex or OpenClaw by hand" (LocustMcpSettings.tsx `<More>`): one line that opens onto the
/// lines to paste, shut until pressed. Open by default it stood as a tall block of commands in the middle of General,
/// pushing "Your account" a screen down.
fn by_hand_fold(s: &State, l: &crate::look::controls::Look, door: &locust_core::door::State) -> El {
    let open = s.settings_panel.folds.is_open(BY_HAND_KEY);
    // Electron shell.css:13182–13217,13228–13232: a plain summary whose › rotates,
    // then a 12px inset from the hairline. The glyph stays out of its accessible name.
    let summary = row()
        .key(BY_HAND_KEY)
        .role("button")
        .label(BY_HAND)
        .expanded(open)
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .radius(crate::look::shape::SETTINGS_PANEL_BY_HAND_FOLD_BUTTON).gap(6.0).center_y().self_start().hover_group()
        .child(text(BY_HAND).font(l.ty.body).color(l.c("text-secondary")).group_color(l.c("text-primary")))
        .child(text("›").font(l.ty.body).color(l.c("text-secondary")).group_color(l.c("text-primary"))
            .rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 }).a11y_hidden())
        .on_press(|s: &mut State| {
            if door_option_available(s) { s.settings_panel.folds.toggle(BY_HAND_KEY); }
        });
    // shell.css:13228–13232; the 6px details child margin collapses with the
    // first paragraph's default 1em (12px). Keep the larger margin, not both.
    // The 13px summary is an inline-flex inside the inherited 13.5px line box:
    // its baseline adds 1px after the 12px padding (measured in Chromium).
    let by_hand = col().w_full().mt(14.0).pt(13.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
        .key("door-by-hand-fold").child(summary);
    if !open {
        return by_hand;
    }
    let shell = match s.settings_panel.voice.platform {
        Some("darwin") => "Terminal",
        Some("linux") => "a terminal",
        Some(_) => "PowerShell",
        None if cfg!(target_os = "macos") => "Terminal",
        None if cfg!(target_os = "linux") => "a terminal",
        None => "PowerShell",
    };
    // LocustMcpSettings.tsx:128–147 puts both commands and their prose inside one
    // 58ch .lc-settings__note (shell.css:25743–25750, not full-pane-width Copy).
    let note = crate::look::type_::LABEL.lh(12.0 * 1.42);
    let mut instructions = col().w_full().max_w(58.0 * rune::text::advance("0", note))
        .key("door-setup-instructions")
        .child(setup_block(s, l, &format!("Claude Code — run this in {shell}:"), SetupLine::Claude, door.claude_command.as_deref()))
        .child(setup_block(s, l, "Codex — add this to ~/.codex/config.toml:", SetupLine::Codex, door.codex_config.as_deref()));
    if let Some(command) = &door.openclaw_command {
        instructions = instructions.child(setup_block(s, l,
            &format!("OpenClaw — run this in {shell}. It checks the connection first, and its tool policy decides which of its chats can use it:"),
            SetupLine::OpenClaw, Some(command)));
    }
    instructions = instructions.child(
        components::note(l, "Locust changes another app\u{2019}s settings only when you press Add to the Claude app; it keeps a copy of the file first, and Remove takes its entry out again. Turning this off stops new requests, not turns already running.")
            .pretty_lines().my(12.0),
    );
    by_hand.child(instructions)
}

pub(super) fn set_plan(s: &mut State, plan: Option<locust_core::carry_on::PlanRunsOut>) {
    let Some(store) = s.data.clone() else { return };
    match locust_core::people::set_plan_runs_out(&store, plan.as_ref()) {
        Ok(()) => {
            s.settings_panel.plan_runs_out = plan;
            s.settings_panel.error.clear();
            // App.tsx:6561: the open conversation's carry-on card follows the choice at once.
            crate::refresh_carry_offer(s);
        }
        Err(e) => s.settings_panel.error = e,
    }
}

/// Screens.tsx:2771–2795: say the selected policy immediately beside its switch.
pub(super) const WITHOUT_ASKING_ON: &str = "On. Only for messages you send yourself, never a comparison, a routine or a reply between teammates.";
pub(super) const WITHOUT_ASKING_OFF: &str = "Off. The card waits for your press.";
pub(super) const WITHOUT_ASKING_PICK_FIRST: &str = "Pick an agent above first: Locust never moves your work on its own to an agent you did not choose.";

/// Keep the policy explanation in three rows; the late .lc-tag rule renders their capitalized first letter
/// and its dot, not the uppercase spelling from JSX (shell.css:26156–26189).
fn carry_policy_more(s: &State, l: &crate::look::controls::Look) -> El {
    const KEY: &str = "plan-runs-out";
    let open = s.settings_panel.folds.is_open(KEY);
    // The CSS ::before supplies a 10px-wide › and rotates it in place when shown (12454–12461).
    let marker = components::more_marker(l, KEY, open);
    let summary = row().key("how-it-works-plan-runs-out").role("button").label(crate::settings_pages::HOW_IT_WORKS)
        .expanded(open).focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring")).center_y().gap(6.0).hover_group()
        .child(marker)
        .child(text(crate::settings_pages::HOW_IT_WORKS).font(type_::LABEL)
            .color(l.c("text-muted")).group_color(l.c("text-secondary")))
        .on_press(|s: &mut State| s.settings_panel.folds.toggle(KEY));
    // The inline-flex summary sits on the inherited 13px line (shell.css:12435–12456,13126–13131,25771–25778).
    // Keep that line's baseline strut without making the entire width of the details row a press target.
    let summary_line = row().items_baseline()
        .child(text("\u{200b}").font(type_::BODY).w(0.0).a11y_hidden())
        .child(summary);
    let mut fold = col().w_full().gap(6.0).mt(6.0).child(summary_line);
    if open {
        // Screens.tsx:2797–2828. The policy rows have no nested box; the CSS paints rules between rows.
        // shell.css:12333–12337,12462–12470,12945–12968,25788–25807.
        let notes = crate::how_it_works::words(KEY);
        let mut policies = col().w_full().mt(4.0);
        for (i, (key, title)) in [("hand-off", "Hand off"), ("continue-elsewhere", "Continue elsewhere"), ("carry-on", "Carry on")].into_iter().enumerate() {
            let style = rune::TextStyle { weight: 500.0, ..type_::LABEL };
            let words = notes[i + 1].split_once(" — ").map_or(notes[i + 1], |(_, text)| text);
            let ink = l.c("text-muted");
            let dot = el().pin(Some(0.0), Some(style.line_px() * 0.55 - 3.0), None, None).w(6.0).h(6.0).radius(crate::look::shape::SETTINGS_PANEL_CARRY_POLICY_MORE_POLICIES).fill(ink);
            let tag = text(title).font(style).color(ink).pl(12.0).child(dot);
            let mut policy = row().key(format!("carry-policy-{key}")).w_full().gap(12.0).py(11.0)
                .child(tag).child(components::note(l, words).shrink().min_w(0.0));
            if i != 0 {
                policy = policy.pt(12.0).child(el().pin(Some(0.0), Some(0.0), Some(0.0), None).h(1.0).fill(l.c("text-primary").alpha(0.08)));
            }
            policies = policies.child(policy);
        }
        fold = fold.child(col().key("how-it-works-plan-runs-out-text").w_full().gap(6.0)
            .child(text(notes[0]).font(type_::BODY).color(l.c("text-muted")).pretty_lines())
            .child(policies));
    }
    fold
}

/// Screens.tsx "When an agent cannot go on": First one ready, or one agent; and Without asking once one is picked.
fn plan_runs_out_section(s: &State, p: &Palette) -> El {
    use locust_core::carry_on::{PlanRunsOut, display_name};
    let l = crate::look::controls::Look::of(p);
    let plan = s.settings_panel.plan_runs_out.clone();
    let mut choices: Vec<String> = s.settings_panel.carry_choices.clone();
    if let Some(chosen) = &plan
        && !choices.contains(&chosen.runtime)
    {
        choices.push(chosen.runtime.clone());
    }
    let label = |runtime: &str| -> String {
        let named = match &plan {
            Some(c) if c.runtime == runtime && c.model.is_some() => format!("{} · {}", display_name(runtime),
                locust_core::teammate_tooltip::model_display_name(runtime, c.model.as_deref().unwrap_or_default())),
            _ => display_name(runtime).to_owned(),
        };
        if s.settings_panel.carry_choices.iter().any(|c| c == runtime) { named } else { format!("{named} (not ready)") }
    };
    let lede = match &plan {
        None => "A run whose plan runs out, or whose provider fails before it does anything, stops where it is. Its card offers to carry the work on with the first AI agent that is ready, told what was done. Pick one here to choose which.".to_owned(),
        Some(c) if c.automatic => format!("{} carries the work on by itself when another agent's plan runs out, or its provider fails before it does anything, told what was done.", label(&c.runtime)),
        Some(c) => format!("A run whose plan runs out, or whose provider fails before it does anything, stops where it is, and its card offers to carry the work on with {}.", label(&c.runtime)),
    };
    // .lc-carryon (shell.css:3653–3662): 26px controls with 6px plus the border inside and 4px between them.
    let radio = |words: &str, on| {
        let tone = if on { crate::look::controls::Tone::Active } else { crate::look::controls::Tone::Neutral };
        crate::look::controls::button(&l, words, tone, false).h(26.0).px(7.0).role("radio").checked(on)
    };
    let mut picks = row().key("carry-on-choices").role("radiogroup").label("Carry on with").gap(4.0).flex_wrap();
    picks = picks.child(radio("First one ready", plan.is_none()).key("carry-on-first").on_press(|s: &mut State| set_plan(s, None)));
    for runtime in choices {
        let on = plan.as_ref().is_some_and(|c| c.runtime == runtime);
        let words = label(&runtime);
        picks = picks.child(
            radio(&words, on).key(format!("carry-on-choice-{runtime}"))
                .on_press(move |s: &mut State| {
                    let current = &s.settings_panel.plan_runs_out;
                    let same = current.as_ref().is_some_and(|c| c.runtime == runtime);
                    if !same && !s.settings_panel.carry_choices.contains(&runtime) { return; }
                    let automatic = current.as_ref().is_some_and(|c| c.automatic);
                    let next = if same { current.clone() } else { Some(PlanRunsOut { runtime: runtime.clone(), model: None, automatic }) };
                    set_plan(s, next);
                }),
        );
    }
    let automatic = plan.as_ref().is_some_and(|c| c.automatic);
    let inline = match &plan {
        None => WITHOUT_ASKING_PICK_FIRST,
        Some(c) if c.automatic => WITHOUT_ASKING_ON,
        Some(_) => WITHOUT_ASKING_OFF,
    };
    let words = col().gap(1.0).grow(1.0).shrink().min_w(0.0)
        .child(text("Without asking").role("heading").level(3)
            .font(rune::TextStyle { weight: 500.0, ..type_::BODY }).color(l.c("text-primary")))
        .child(components::note(&l, inline));
    let toggle = crate::look::controls::switch(&l, automatic, "Carry on without asking", plan.is_none())
        .key("carry-on-without-asking").on_press(move |s: &mut State| {
            // The old frame cannot turn on automatic carry for a different choice.
            if s.settings_panel.plan_runs_out != plan { return; }
            if let Some(mut c) = plan.clone() {
                c.automatic = !c.automatic;
                set_plan(s, Some(c));
            }
        });
    // The subrow's 14px gap and padding and its 1px inset painted rule (shell.css:25781–25786).
    let sub = components::setting_row("carry-on-without-asking-row", words, toggle).mt(14.0).pt(14.0)
        .child(el().pin(Some(0.0), Some(0.0), Some(0.0), None).h(1.0).fill(l.c("text-primary").alpha(0.08)));
    let heading = type_::TITLE.lh(13.0 * type_::LEADING);
    components::settings_box(&l, "carry-on-settings", col().w_full()
        .child(text("When an agent cannot go on").role("heading").level(2).font(heading).color(l.c("text-primary")).mb(4.0))
        .child(components::note(&l, lede).mb(10.0))
        .child(picks)
        .child(sub)
        .child(carry_policy_more(s, &l)))
}

fn org_policy_section(p: &Palette) -> Option<El> {
    let policy = locust_core::org_policy::current();
    // organizationPolicy.tsx:23–29: even an error keeps its heading and its file path.
    if !policy.present {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let note = |key, words: String| components::setting_lede(&l, key, words).pretty_lines();
    let mut content = col().w_full()
        .child(text("Managed by your organization").key("org-policy-heading").role("heading").level(2)
            .font(type_::TITLE.lh(type_::TITLE.size * type_::LEADING)).color(l.c("text-primary")))
        // shell.css:25808–25829: the heading's 4px margin collapses with the paragraph's 1em top.
        .child(note("org-policy-path", policy.path).mt(type_::SETTINGS_NOTE_PX));
    if let Some(err) = policy.error {
        // shell.css:19128–19130. The alert role belongs to the amber note, not to the section.
        content = content.child(note("org-policy-alert", err).role("alert").color(l.c("amber-text")).mt(type_::SETTINGS_NOTE_PX));
    } else {
        // organizationPolicy.tsx:16–25,30. Use the validated settings that arrived, not the title table;
        // a setting without a title (including chatApps) is labelled with its key.
        let body = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
        // Electron's main parser fixes the order of the known settings (main/organization-policy.ts:75–81).
        // Native's policy map does not preserve insertion order.
        let order = ["allowedAgents", "allowedModels", "highestMode", "monthlyLimitUsd",
            "otherApps", "phone", "chatApps", "cloud", "terminal", "browser", "accounts"];
        let mut settings: Vec<_> = policy.policy.iter().filter(|(key, _)| key.as_str() != "version").collect();
        settings.sort_by_key(|(key, _)| order.iter().position(|known| *known == key.as_str()).unwrap_or(order.len()));
        let empty = settings.is_empty();
        // organizationPolicy.tsx:30 is an unstyled ul: Chromium gives it a 40px start inset,
        // a 1em block margin and outside disc markers. Its item words inherit shell.css:24–30.
        let list = col().key("org-policy-list").role("list").w_full().mt(body.size).pl(40.0);
        content = content.child(settings.into_iter().fold(list, |list, (key, val)| {
            let title = match key.as_str() {
                "allowedAgents" => "Allowed AI agents",
                "allowedModels" => "Allowed models",
                "highestMode" => "Highest permission mode",
                "monthlyLimitUsd" => "Maximum monthly limit per teammate (USD)",
                "otherApps" => "Access from other AI apps, the locust command and editors",
                "phone" => "Phone pairing",
                "cloud" => "Cloud computers and tasks",
                "terminal" => "Terminal panel",
                "browser" => "Browser panel",
                "accounts" => "Added agent accounts",
                _ => key.as_str(),
            };
            let words = locust_core::org_policy::setting_words(key, val);
            list.child(row().key(format!("org-policy-setting-{key}")).role("listitem").w_full()
                // Chromium's disc at this inherited body size occupies 4px (x=41 in the paired section).
                .child(el().key(format!("org-policy-marker-{key}")).pin(Some(-15.0), Some(9.0), None, None)
                    .w(4.0).h(4.0).radius(crate::look::shape::ORGANIZATION_POLICY_LIST_MARKER).fill(l.c("text-primary")).a11y_hidden())
                .child(text(format!("{title}: {words}")).font(body).color(l.c("text-primary")).self_start()
                    .min_w(0.0).shrink().wrap().spans(vec![rune::Span::new(0, title.len()).weight(700.0)])))
        }));
        if empty {
            content = content.child(note("org-policy-empty", "This policy sets no restrictions.".into()));
        }
        content = content.child(note("org-policy-restart",
            "Your choices can be more restrictive. Policy changes take effect when Locust restarts.".into())
            .mt(if empty { type_::SETTINGS_NOTE_PX } else { body.size }));
    }
    // shell.css:25707–25716 supplies the shared section surface; page_body already adds 8px of gap.
    Some(components::settings_box(&l, "org-policy-section", content).mb(12.0))
}

/// Commit a ready install once. A stale display without an updater cannot request a restart.
fn install_ready_update(s: &mut State) {
    use locust_core::updates::{AppUpdateResponse, NOT_READY_MESSAGE};
    if s.settings_panel.update_installing || s.settings_panel.update_jobs.checking() {
        return;
    }
    s.settings_panel.update_refusal = None;
    let Some(svc) = s.settings_panel.update_service.clone() else {
        s.settings_panel.update_refusal = Some(NOT_READY_MESSAGE.to_owned());
        return;
    };
    match svc.install() {
        AppUpdateResponse::Ok(next) => {
            s.settings_panel.update = next;
            s.settings_panel.update_installing = true;
        }
        AppUpdateResponse::Err(err) => s.settings_panel.update_refusal = Some(err.message),
    }
}

/// Screens.tsx "Updates" on the General (`app`) page.
fn updates_section(s: &State, p: &Palette) -> El {
    use crate::look::controls::{self, Look, Tone};
    use locust_core::updates::{AppUpdatePhase, update_control_line};
    let l = Look::of(p);
    let update = &s.settings_panel.update;
    let phase = update.phase;
    let line_text = update_control_line(Some(update), s.settings_panel.update_installing);
    let check_disabled = settings_updates_job::check_disabled(update, s.settings_panel.update_jobs.checking())
        || s.settings_panel.update_installing;

    let mut check_btn = controls::button(&l, "Check now", Tone::Neutral, check_disabled)
        .key("settings-update-check")
        .role("button");
    if phase == AppUpdatePhase::Unsupported {
        check_btn = check_btn.help(line_text.clone());
    } else if phase == AppUpdatePhase::Checking || s.settings_panel.update_jobs.checking() {
        check_btn = check_btn.help("Checking now.");
    }
    check_btn = check_btn.on_press_tx(settings_updates_job::check);

    // Screens.tsx:1322–1329, shell.css:15985–15998 and 25744–25750.
    let status = components::setting_lede(&l, "settings-update-line", line_text)
        .shrink().min_w(0.0);
    let status = if phase == AppUpdatePhase::Failed { status.color(l.c("red-text")) } else { status };
    let mut row_el = row().key("settings-update-control-row").w_full().gap(l.t.px("space-3"))
        .center_y().flex_wrap().child(status).child(check_btn);

    if phase == AppUpdatePhase::Available
        && let Some(url) = update.download_url.clone()
    {
        row_el = row_el.child(
            controls::button(&l, "Download", Tone::Neutral, false)
                .key("settings-update-download")
                .role("button")
                .on_press(move |s: &mut State| {
                    settings_updates_job::download(s, &url);
                }),
        );
    }

    if phase == AppUpdatePhase::Ready {
        row_el = row_el.child(
            controls::button(&l, "Install and restart", Tone::Neutral, s.settings_panel.update_installing || s.settings_panel.update_jobs.checking())
                .key("settings-update-install")
                .role("button")
                .on_press_tx(|s: &mut State, tx| crate::quit_to_install::press(s, tx, install_ready_update)),
        );
    }

    let stack_space = l.t.px("space-4");
    let mut controls = col().w_full().gap(stack_space).mt(stack_space).child(row_el);
    if let Some(refusal) = &s.settings_panel.update_refusal {
        controls = controls.child(components::setting_lede(&l, "settings-update-refusal", refusal.clone())
            .color(l.c("red-text")));
    }

    let mut section = col().w_full()
        .child(text("Updates").key("settings-update-heading").role("heading").level(2)
            .font(type_::TITLE.lh(type_::BODY.line_height)).color(p.text).wrap().mb(4.0))
        .child(components::setting_lede(&l, "settings-update-lede",
            "Locust checks for a new version on its own and downloads it quietly.").mb(10.0))
        .child(components::section_more(s, &l, "updates"))
        .child(controls);

    if phase != AppUpdatePhase::Unsupported {
        let every_build = update.every_build;
        section = section.child(components::setting_row(
            "settings-update-beta-row",
            text("Beta builds").font(type_::BODY.lh(type_::BODY.size * 1.42)).color(p.text)
                .grow(1.0).shrink().min_w(0.0).wrap(),
            controls::switch(&l, every_build, "Beta builds", false)
                .key("settings-update-beta-builds")
                .on_press_tx(settings_updates_job::choose_lane),
        ).gap(l.t.px("space-6")).min_h(44.0).py(11.0).mt(4.0));
    }

    let version = if !s.home.current_version.is_empty() {
        s.home.current_version.as_str()
    } else if !update.current_version.is_empty() {
        update.current_version.as_str()
    } else {
        "this version"
    };
    // The final note is a paragraph whose inline button inherits the note's face.
    let note_face = type_::LABEL.lh(type_::LABEL.size * 1.42);
    let space = rune::text::advance(" ", note_face);
    let secondary = l.c("text-secondary");
    let primary = l.c("text-primary");
    let link = row().key("settings-update-whats-new").items_baseline()
        .role("button").label("What’s new")
        .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring")).hover_group()
        .child(text("What’s new").key("settings-update-whats-new-ink")
            .font(note_face).color(secondary).group_color(primary))
        .child(el().key("settings-update-whats-new-underline").pin(Some(0.0), None, Some(0.0), Some(1.0))
            .h(1.0).fill(primary).group_opacity(0.0, 1.0))
        .on_press(|s: &mut State| s.settings_panel.page = Some(SettingsPageId::WhatsNew));
    let receipt = row().key("settings-update-receipt").w_full()
        .max_w(58.0 * rune::text::advance("0", note_face))
        .items_baseline().gap(space).flex_wrap().mt(note_face.line_height)
        .child(text(format!("This is {version}. Every version, and what it changed, is in"))
            .font(note_face).color(secondary).shrink().min_w(0.0).wrap())
        .child(row().items_baseline().child(link).child(text(".").font(note_face).color(secondary)));
    components::settings_box(&l, "settings-updates-box", section.child(receipt))
}

fn deferred(heading: &str, p: &Palette) -> El {
    col()
        .w_full()
        .gap(4.0)
        .padding(10.0)
        .child(text(heading.to_owned()).role("heading").level(2).font(type_::TITLE).color(p.text))
        .child(
            text(RUNS_IN_LOCUST.to_owned())
                .font(type_::LABEL)
                .color(p.muted)
                .wrap(),
        )
}

/// A section's heading on a Settings page (Screens.tsx `<h2 className="lc-settings__heading">`): the words the search
/// index lists for the page, marked as a heading so the index can be held to what is drawn.
fn section_heading(words: &str, p: &Palette) -> El {
    if words == own_agents_section::HEADING {
        // Screens.tsx:2831–2837 is a section after the page's first section.
        // shell.css:25727–25733: 13/600, no tracking, 4px below the heading.
        return text(words.to_owned()).role("heading").level(2).font(box_heading_style())
            .color(p.text).key("acp-agents-heading").px(10.0).mb(4.0);
    }
    text(words.to_owned()).role("heading").level(2).font(type_::TITLE).color(p.text).px(10.0).pt(10.0)
}

fn box_heading_style() -> rune::TextStyle {
    rune::TextStyle { weight: 600.0, tracking: 0.0, ..type_::BODY.lh(type_::BODY.size * 1.55) }
}

/// The element a Settings search lands the pane on for one of its headings: that heading's section (Screens.tsx:1985,
/// `heading.closest('.lc-settings__section')`), keyed by the heading's words.
pub(super) fn section_key(heading: &str) -> String {
    let slug: String = heading.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    format!("settings-section-{slug}")
}

/// Screens.tsx:1976–1978 `landOn`: the first heading on the page shown that answers the search, none without a search.
fn land_on(s: &State) -> Option<&'static str> {
    let query = s.settings_panel.search.text.trim();
    let page = shown_page(s)?;
    if query.is_empty() {
        return None;
    }
    settings_pages::matched_headings(settings_pages::page_by_id(page), query).first().copied()
}

/// Screens.tsx:1979–1991: "the pane opens at what was searched for, not at the top of the page". When the page shown or
/// the heading the search lands on changes, that heading's section goes to the top of the pane (`scrollIntoView({
/// block: 'start' })`); a page-name match, with no heading to land on, leaves the pane where it is.
pub(super) fn land(s: &mut State, tx: &mut Tx) {
    let now = (shown_page(s), land_on(s));
    if s.settings_panel.landed == now {
        return;
    }
    let before = s.settings_panel.landed.0;
    if before == Some(SettingsPageId::Runtimes) && now.0 != before {
        s.agent_accounts.forget_forms();
        own_agents_section::leave(s);
    }
    if before != now.0 {
        if before == Some(SettingsPageId::App) {
            leave_door(s);
            chat_apps_lifecycle::forget_forms(s);
            crate::your_account_section::reset_confirmations(s);
        }
        if now.0 == Some(SettingsPageId::App) {
            request_door_read(s);
            crate::chat_apps_section::reload(s);
        }
    }
    s.settings_panel.landed = now;
    if let Some(heading) = now.1 {
        tx.scroll_key_to(section_key(heading), 0.0);
    }
}

/// The page Settings shows: the one picked, while the search still finds it, else the first the search finds.
pub(super) fn shown_page(s: &State) -> Option<SettingsPageId> {
    let query = s.settings_panel.search.text.trim().to_owned();
    s.settings_panel
        .page
        .filter(|id| query.is_empty() || settings_pages::page_matches(settings_pages::page_by_id(*id), &query))
        .or_else(|| {
            SETTINGS_PAGES
                .iter()
                .find(|page| query.is_empty() || settings_pages::page_matches(page, &query))
                .map(|p| p.id)
        })
}

/// In `poll`: the face legend's clock, while Appearance is on screen (FaceLegend.tsx 71-76). It rests as Home's cover
/// does (`useCoverActivity`): while the window is not focused, with reduced motion, or after 45 s untouched
/// (`cover_watch`). Off screen it starts again from Idle, as the component does when it mounts.
pub(super) fn tick_face_legend(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    use locust_core::face_legend::LegendClock;
    if !(crate::pages::is(s, crate::pages::Page::Settings) && shown_page(s) == Some(SettingsPageId::Appearance)) {
        s.settings_panel.face_legend = LegendClock::default();
        return false;
    }
    let paused = crate::cover_watch::away(s, now);
    let changed = s.settings_panel.face_legend.tick(now, paused);
    if let Some(due) = s.settings_panel.face_legend.due_in(now) {
        tx.wake_after(Duration::from_secs_f64(due.max(0.016)));
    }
    changed
}

/// "What a face says" (FaceLegend.tsx): one teammate, a teal droid with eyes at 40, going through every face in turn,
/// each with its dot and its name under it. A press shows the next.
fn face_legend(s: &State, l: &crate::look::controls::Look, first: bool) -> El {
    use crate::look::bot_stage::PresenceDot;
    use locust_core::face_legend::{legend_lede, legend_label, legend_name, legend_presence, LEGEND_HUE, LEGEND_SHAPE, LEGEND_SIZE};
    use locust_core::face_status::Presence;
    let step = s.settings_panel.face_legend.shown();
    let name = legend_name(step.activity);
    let presence = match legend_presence(step.activity) {
        Presence::Working => Some(PresenceDot::Working),
        Presence::Approval => Some(PresenceDot::Waiting),
        Presence::Blocked => Some(PresenceDot::Blocked),
        Presence::None => None,
    };
    let look = locust_core::native::FaceLook {
        hue: LEGEND_HUE.into(),
        parts: Some([0, 0, 0]),
        bot: Some((LEGEND_SHAPE.into(), "eyes".into())),
        bot_screen: None,
        pet: None,
    };
    let face = crate::look::faces::bot_face_with_look(
        s,
        "settings-face-legend",
        "settings-face-legend",
        Some(&look),
        LEGEND_SIZE,
        crate::look::faces::BotFaceOpts {
            activity: step.activity,
            presence,
            motion: locust_core::bot_rig::BotMotionLevel::Subtle,
            ..Default::default()
        },
        l,
    );
    let legend = col()
        .key("settings-face-legend")
        .role("button")
        .label(legend_label(step.activity))
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .center()
        // FaceLegend.tsx:84–97 and shell.css:13096–13123.
        .gap(6.0)
        .px(6.0)
        .py(2.0)
        .min_w(112.0)
        .radius(crate::look::shape::SETTINGS_PANEL_FACE_LEGEND_BUTTON)
        .on_press(|s: &mut State| {
            if appearance_row_active(s, "What a face says") { s.settings_panel.face_legend.press(); }
        })
        .child(face)
        .child(text(name).key("settings-face-legend-name").font(type_::BODY.lh(type_::BODY.size * 1.2)).color(l.c("text-secondary")).a11y_hidden());
    let words = components::line_words(l, "What a face says", legend_lede(s.settings_panel.settings.terminal_faces));
    appearance_line(l, "settings-face-legend-row", first, words, legend)
}

/// Recheck the destination and filter at press time. A queued click from the old pane must not edit the new one.
pub(super) fn fonts_preview_mounted(s: &State) -> bool { appearance_active(s) }

fn appearance_active(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings) && shown_page(s) == Some(SettingsPageId::Appearance)
}

/// Every row is drawn whatever was searched for (Screens.tsx:3067–3475), so a press stands while Appearance is shown.
fn appearance_row_active(s: &State, _heading: &'static str) -> bool {
    appearance_active(s)
}

/// The rows themselves are bare; the enclosing group supplies the single 680px panel.
fn appearance_line(l: &crate::look::controls::Look, key: &str, first: bool, words: El, control: El) -> El {
    let mut wrapper = col().key(key.to_owned()).w_full().pb(14.0);
    if !first {
        // Keep the existing native setting-line hairline token. The Electron box's divider is inset as well.
        wrapper = wrapper.child(el().key(format!("{key}-hairline")).w_full().h(1.0).fill(l.c("border-hairline")));
    }
    wrapper.child(col().w_full().pt(if first { 0.0 } else { 13.0 })
        .child(components::setting_row(&format!("{key}-row"), words, control)))
}

/// The theme's segmented track.
const THEME_TRACK: &str = "settings-theme-choice";

fn theme_row(s: &State, l: &crate::look::controls::Look) -> El {
    let theme = s.settings_panel.theme;
    let rest = s.settings_panel.theme_thumb_rest;
    let words = components::line_words(l, THEME_HEADING, &workspace_settings::theme_lede(theme, Some(l.k.dark)));
    let choices = [
        (ThemeChoice::Dark, "settings-theme-dark"),
        (ThemeChoice::Light, "settings-theme-light"),
        (ThemeChoice::System, "settings-theme-system"),
    ].into_iter().map(|(option, key)| {
        components::segmented_choice_on_thumb(l, THEME_TRACK, key, option.label(), option == theme, rest)
            .on_press(move |s: &mut State| {
                if appearance_row_active(s, THEME_HEADING) { set_theme(s, option); }
            })
    });
    // M10: the thumb slides to the new choice while the window crossfades to the new theme.
    let chosen = match theme {
        ThemeChoice::Dark => "settings-theme-dark",
        ThemeChoice::Light => "settings-theme-light",
        ThemeChoice::System => "settings-theme-system",
    };
    let control = components::sliding_segmented(
        l,
        THEME_TRACK,
        "Which theme Locust is drawn in",
        chosen,
        rest,
        |s: &mut State, at| s.settings_panel.theme_thumb_rest = Some(at),
        choices,
    );
    components::setting_row("settings-theme-row", words, control).mb(14.0)
}

// Screens.tsx:1675–1683, 3166–3194, 3221–3249; shell.css:13062–13074.
// These are still instances of the real face, with the selected material and screen state.
fn appearance_preview(s: &State, l: &crate::look::controls::Look, terminal: bool) -> El {
    use crate::look::bot_stage::BotSnapshot;
    use crate::look::bots::{BotDrawSpec, bot_body::{BODY_SCALE, lit_bot, static_bot_body}, draw_cover_bot_face_shape};
    use locust_core::bot_rig::{BotAvatarState, rest_pose};
    use locust_core::bot_spec::{BotFace, Phosphor};
    let previews: [(&str, [&str; 2]); 3] = if terminal {
        [("droid", [">", "▮"]), ("ghost", ["•", "•"]), ("cat", ["^", "^"])]
    } else {
        [("cat", ["|", "|"]), ("cloud", ["|", "|"]), ("clover", ["|", "|"])]
    };
    let name = if terminal { "terminal-faces" } else { "plush" };
    let terminal_faces = s.settings_panel.settings.terminal_faces;
    let plush = s.settings_panel.settings.plush;
    let mut strip = row().key(format!("settings-{name}-preview")).gap(l.t.px("space-3")).a11y_hidden();
    for (shape, eyes) in previews {
        let screen = crate::look::faces::wears_screen(None, shape, terminal_faces);
        let hue = ""; // Bot.tsx:1885–1890: a missing colour prop uses the shape's own preset.
        let face_kind = locust_core::bot_spec::preset_of(shape).map_or(BotFace::Eyes, |preset| preset.face);
        let snap = BotSnapshot {
            pose: rest_pose(BotAvatarState::Default), eyes: screen.then(|| eyes.map(str::to_owned)), tone: Phosphor::Cyan,
            flash: None, flash_progress: 1.0, power_on: None, shut: 0.0, lag_x: 0.0, lag_y: 0.0, hop: false, 
            screen, plush, s_seconds: 0.0, 
        };
        let light_theme = !l.k.dark;
        let body = static_bot_body(shape, hue, 40.0, plush, light_theme, BODY_SCALE);
        let face = draw_cover_bot_face_shape(&BotDrawSpec {
            shape, face: if screen { BotFace::Eyes } else { face_kind }, hue, size: 40.0, light_theme,
            presence: None, ring: false, snap: &snap,
        });
        #[cfg(test)]
        crate::look::faces::note_drawn(&format!("settings-{name}-bot-{shape}"), &face);
        strip = strip.child(lit_bot(&body, rune::canvas(face).size(40.0, 40.0), 40.0)
            .key(format!("settings-{name}-bot-{shape}")).a11y_hidden());
    }
    strip
}

fn face_preference(s: &State, l: &crate::look::controls::Look, first: bool, terminal: bool) -> El {
    let (name, key, on, lede) = if terminal {
        let on = s.settings_panel.settings.terminal_faces;
        ("Terminal faces", "terminal-faces", on, if on {
            "On. A teammate with a screen for a face wears it, its eyes lit code that says what it is doing. Choose each one's face in its look."
        } else { "Off. Every teammate keeps its own eyes." })
    } else {
        let on = s.settings_panel.settings.plush;
        ("Plush", "plush", on, if on {
            "On. Every teammate is soft faux fur, with a shorter pile where it is drawn small."
        } else { "Off. Every teammate is smooth plastic." })
    };
    let group = format!("settings-{key}");
    let choices = [(true, "On", "on"), (false, "Off", "off")].into_iter().map(|(choice, label, suffix)| {
        components::segmented_choice(l, &format!("{group}-{suffix}"), label, on == choice)
            .on_press(move |s: &mut State| {
                if !appearance_row_active(s, name) { return; }
                let current = if terminal { s.settings_panel.settings.terminal_faces } else { s.settings_panel.settings.plush };
                if current == choice { return; }
                match (terminal, choice) {
                    (true, true) => s.settings_panel.settings.terminal_faces = choice,
                    (true, false) => s.settings_panel.settings.terminal_faces = choice,
                    (false, true) => s.settings_panel.settings.plush = choice,
                    (false, false) => s.settings_panel.settings.plush = choice,
                }
                persist(s, if terminal { "terminalFaces" } else { "plush" });
            })
    });
    appearance_line(l, &format!("settings-line-{key}"), first, components::line_words(l, name, lede),
        row().center_y().gap(24.0).child(appearance_preview(s, l, terminal)).child(components::segmented(l, &group, name, choices)))
}

// Electron shell.css:25618, 25635–25642, 25747–25771: a joined settings section, with an inset
// one-pixel rule painted over its top padding. The Liquid-only sub-row has the same rule.
fn look_line_row(l: &crate::look::controls::Look, key: &str, words: El, control: El) -> El {
    col().key(key.to_owned()).w_full().pt(14.0)
        .child(el().key(format!("{key}-hairline")).pin(Some(0.0), Some(0.0), Some(0.0), None)
            .h(1.0).fill(l.c("text-primary").alpha(0.08)).a11y_hidden())
        .child(components::setting_row(&format!("{key}-row"), words, control))
}

fn look_line(s: &State, l: &crate::look::controls::Look) -> El {
    let look = s.settings_panel.look;
    let ground = s.settings_panel.glass_ground;
    let platform = match std::env::consts::OS { "windows" => "win32", _ => "darwin" };
    let choices = [(LookChoice::Standard, "standard"), (LookChoice::Liquid, "liquid")].into_iter().map(|(option, key)| {
        components::segmented_choice(l, &format!("settings-look-{key}"), option.label(), look == option)
            .on_press(move |s: &mut State| {
                if appearance_active(s) && s.settings_panel.liquid_offered { set_look(s, option); }
            })
    });
    let main = look_line_row(l, "settings-line-look",
        components::line_words(l, "Look", workspace_settings::look_lede(look, platform)),
        components::segmented(l, "settings-look", "How the window is drawn", choices));
    if look != LookChoice::Liquid { return main.pb(14.0); }
    let choices = [(GlassGround::Desktop, "desktop"), (GlassGround::Rainbow, "rainbow")].into_iter().map(|(option, key)| {
        components::segmented_choice(l, &format!("settings-ground-{key}"), option.label(), ground == option)
            .on_press(move |s: &mut State| {
                if appearance_active(s) && s.settings_panel.liquid_offered && s.settings_panel.look == LookChoice::Liquid {
                    set_glass_ground(s, option);
                }
            })
    });
    col().w_full().gap(14.0).pb(14.0).child(main).child(look_line_row(l, "settings-line-look-ground",
        components::line_words(l, "Behind the glass", workspace_settings::ground_lede(ground)),
        components::segmented(l, "settings-look-ground", "What the glass shows through it", choices)))
}

fn appearance_more(s: &State, l: &crate::look::controls::Look, key: &'static str, heading: &'static str) -> El {
    // shell.css:25771–25778: the disclosure starts at the section's left inset.
    components::section_more_with(s, l, key, crate::how_it_works::words(key), move |s| {
        if appearance_row_active(s, heading) { s.settings_panel.folds.toggle(key); }
    // Both rows are `--line` sections, where shell.css:13156 (one class more) keeps 2px over 25771's 6px.
    }).mt(2.0).pb(14.0)
}

// Screens.tsx:3301–3424, App.tsx:1714–1740. Four controls, one shared workspace setting write.
#[derive(Clone, Copy)]
enum SendMetalField {
    Preset,
    Strength,
    Motion,
    Bend,
}

impl SendMetalField {
    fn current(self, settings: &workspace_settings::WorkspaceSettings) -> &str {
        match self {
            Self::Preset => &settings.metal,
            Self::Strength => &settings.metal_strength,
            Self::Motion => &settings.metal_motion,
            Self::Bend => if settings.metal_bend { "on" } else { "off" },
        }
    }

    fn choose(self, s: &mut State, choice: &str) {
        let settings = &s.settings_panel.settings;
        if !appearance_row_active(s, "Send button") {
            return;
        }
        if !matches!(self, Self::Preset) && settings.metal == "off" {
            return;
        }
        let Some(store) = s.data.as_ref() else {
            s.settings_panel.error = "Native data folder could not be determined.".into();
            return;
        };
        let mut wanted = serde_json::json!({
            "metal": settings.metal,
            "metalStrength": settings.metal_strength,
            "metalMotion": settings.metal_motion,
            "metalBend": settings.metal_bend,
        });
        match self {
            Self::Preset => wanted["metal"] = choice.into(),
            Self::Strength => wanted["metalStrength"] = choice.into(),
            Self::Motion => wanted["metalMotion"] = choice.into(),
            Self::Bend => wanted["metalBend"] = (choice == "on").into(),
        }
        // Use the saved readback only on success. A refused write leaves all four visible choices unchanged.
        match workspace_settings::write_settings(store, &wanted) {
            Ok(saved) => {
                let settings = &mut s.settings_panel.settings;
                settings.metal = saved.metal;
                settings.metal_strength = saved.metal_strength;
                settings.metal_motion = saved.metal_motion;
                settings.metal_bend = saved.metal_bend;
                s.settings_panel.error.clear();
            }
            Err(e) => s.settings_panel.error = e,
        }
    }
}

const SEND_METALS: &[(&str, &str)] = &[("off", "Off"), ("chromatic", "Chromatic"), ("silver", "Silver"), ("gold", "Gold")];
const SEND_METAL_MORE: &[&str] = &[
    "Every option here is one the design pass put forward, on screen rather than buried in the source, because a look is settled by seeing it rather than by describing it.",
    "Its recommendation was silver at Standard, on hover only — the argument being that in this app a thing that moves means work is happening, so a button that shimmers all the time says \"running\" on a screen where nothing is. Always on is here so you can disagree with that after looking at it.",
    "Off is not only a matter of taste: the effect is WebGL, and a plain button costs nothing and cannot fail to appear.",
];

fn send_metal_card(s: &State, l: &crate::look::controls::Look) -> El {
    let settings = &s.settings_panel.settings;
    let off = settings.metal == "off";
    let name = SEND_METALS.iter().find(|(value, _)| *value == settings.metal)
        .map(|&(_, name)| name).unwrap_or("Silver");
    let lede = if off {
        "Off. A plain button, and no shader running in the composer.".into()
    } else if settings.metal_motion == "always" {
        format!("Always on. {name}, moving whether or not you are there.")
    } else {
        format!("On hover. {name}, still until you point at it.")
    };
    let more = components::section_more_with(s, l, "send-button", SEND_METAL_MORE, |s| {
        if appearance_row_active(s, "Send button") { s.settings_panel.folds.toggle("send-button"); }
    });
    use SendMetalField::*;
    let fields: [(SendMetalField, &str, &str, &str, &[(&str, &str)]); 4] = [
        (Preset, "metal", "Which metal", "Which metal", SEND_METALS),
        (Strength, "strength", "How strong", "How strong the metal is",
            &[("subtle", "Subtle"), ("standard", "Standard"), ("strong", "Strong")]),
        (Motion, "motion", "When it moves", "When the metal moves", &[("hover", "On hover"), ("always", "Always on")]),
        (Bend, "bend", "Cursor bend: a liquid dent that rides the ring as you move across it", "The cursor bend",
            &[("on", "On"), ("off", "Off")]),
    ];
    let mut rows = col().w_full().mt(4.0);
    for (i, (field, key, label, group_label, options)) in fields.into_iter().enumerate() {
        let group = format!("settings-send-{key}");
        let disabled = i != 0 && off;
        let options = options.iter().map(|&(value, label)| {
            let option = components::segmented_choice(l, &format!("{group}-{value}"), label,
                field.current(settings) == value);
            if disabled {
                // shell.css:710–713,3636–3645. Disabled choices keep the selected pill, without responding.
                option.disabled(true).focusable(false).opacity(0.5)
            } else {
                option.on_press(move |s: &mut State| field.choose(s, value))
            }
        });
        // shell.css:12584–12596,12970–12978,25774–25798. This rule between rows paints no nested card.
        let mut line = row().key(format!("settings-send-row-{key}")).w_full().min_h(44.0).center_y()
            .gap(l.t.px("space-6")).py(11.0)
            .child(text(label).font(type_::BODY.lh(13.0 * 1.42)).color(l.c("text-primary"))
                .grow(1.0).shrink().min_w(0.0).wrap())
            .child(components::segmented(l, &group, group_label, options));
        if i > 0 {
            line = line.pt(12.0).border_sides([1.0, 0.0, 0.0, 0.0], l.c("text-primary").alpha(0.08));
        }
        rows = rows.child(line);
    }
    components::settings_box(l, "settings-send-button", col().w_full()
        .child(text("Send button").key("settings-send-button-title").role("heading").level(2)
            .font(type_::TITLE.lh(13.0 * type_::LEADING)).color(l.c("text-primary")).mb(4.0))
        .child(components::setting_lede(l, "settings-send-button-lede", lede).mb(10.0))
        .child(more)
        .child(rows))
}

fn appearance_body(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    // The theme heads Appearance and Look sits under it (Screens.tsx:3067–3075): both drawn whatever was searched for,
    // as every section is; neither is a heading of the index (settingsPages.ts:128).
    let mut group = col().w_full().child(theme_row(s, &l));
    if s.settings_panel.liquid_offered { group = group.child(look_line(s, &l)); }
    let mut boot = false;
    let mut send_metal = false;
    for &heading in settings_pages::page_by_id(SettingsPageId::Appearance).headings {
        // Each row is its own section (Screens.tsx's `<section className="lc-settings__section">`), the place a search
        // for it lands.
        let section = |row: El| col().key(section_key(heading)).w_full().child(row);
        match heading {
            "Reply text size" => {
                group = group.child(section(reply_size_line(s, &l, p, false).pb(0.0).child(appearance_more(s, &l, "reply-size", "Reply text size"))));
            }
            "Reply font" => {
                let options = [
                    ("figtree", "Figtree"), ("geist", "Geist"), ("inter", "Inter"),
                    ("atkinson", "Atkinson Hyperlegible Next"), ("system", "System"),
                ].into_iter().map(|(value, label)| {
                    components::segmented_font_choice(&l, &format!("settings-reply-font-{value}"), label,
                        s.settings_panel.settings.reply_font == value, crate::look::preview_reply_face(value), move |s: &mut State, _| {
                            if appearance_row_active(s, "Reply font") { set_reply_font(s, value); }
                        })
                });
                group = group.child(section(appearance_line(&l, "settings-line-reply-font", false,
                    components::line_words(&l, "Reply font", "The face for messages, replies and documents. The rest of the app keeps its own."),
                    components::segmented(&l, "settings-reply-font", "The face for messages, replies and documents", options).flex_wrap().max_w_frac(0.48))));
            }
            "Code font" => {
                let option = |(value, label): (&'static str, &'static str)| {
                        components::segmented_font_choice(&l, &format!("settings-code-font-{value}"), label,
                            s.settings_panel.settings.code_font == value, rune::Family::Named(label), move |s: &mut State, tx| {
                            if appearance_row_active(s, "Code font") { set_code_font(s, value, tx); }
                        })
                };
                // A single radio group on the right of the setting. Keep the
                // original Paper choice on the setting's centre line, with
                // the longer names drawing at their own face and size.
                // Three compact tracks are ordered top to bottom, not a
                // broad wrapped panel that crowds the setting's description.
                let options = col().gap(2.0)
                    .child(row().justify_end().child(option(("geist", "Geist Mono"))))
                    .child(row().justify_end().gap(2.0).flex_wrap()
                        .child(option(("paper", "Paper Mono")))
                        .child(option(("jetbrains", "JetBrains Mono"))))
                    .child(row().justify_end().child(option(("atkinson", "Atkinson Hyperlegible Mono"))));
                group = group.child(section(appearance_line(&l, "settings-line-code-font", false,
                    components::line_words(&l, "Code font", "The face for code, paths and commands. Replies and the rest of the app keep theirs."),
                    components::segmented(&l, "settings-code-font", "The face for code, paths and commands", [options]).max_w_frac(0.48))));
            }
            "Terminal faces" => group = group.child(section(face_preference(s, &l, false, true))),
            "What a face says" => group = group.child(section(face_legend(s, &l, false))),
            "Plush" => group = group.child(section(face_preference(s, &l, false, false))),
            "Sidebar" => group = group.child(section(sidebar_line(s, p, false))),
            "Send button" => { send_metal = true; continue; }
            "Boot screen" => { boot = true; continue; }
            _ => continue,
        }
    }
    let mut page = col().key("settings-appearance-page").w_full()
        // shell.css:25614–25645: the run of rows shares one rounded box, no boxes around individual settings.
        .child(components::settings_box(&l, "settings-theme", group).pt(l.t.px("space-2")).pb(0.0));
    if send_metal {
        page = page.child(col().key(section_key("Send button")).w_full().mt(20.0).child(send_metal_card(s, &l)));
    }
    if boot {
        let content = col().w_full().child(boot_screen_line(s, p))
            .child(appearance_more(s, &l, "boot-screen", "Boot screen").pb(0.0));
        page = page.child(col().key(section_key("Boot screen")).w_full().mt(20.0)
            .child(components::settings_box(&l, "settings-line-boot-screen", content)));
    }
    page
}

// Screens.tsx:153, 2295–2299, 2322–2324: a disabled control says why.
const RELAY_FIRST: &str = "This applies once teammates reply to each other. Switch that on first.";

enum RelayChange {
    Replies(bool),
    Interrupt(bool),
    Limit(u32),
}

fn change_relay(s: &mut State, change: RelayChange, drawn_root: Option<&std::path::Path>) {
    if !crate::pages::is(s, crate::pages::Page::Settings) || shown_page(s) != Some(SettingsPageId::Relay)
        || s.data.as_ref().map(|store| store.root()) != drawn_root
    {
        return;
    }
    // A pointer can still release on the old frame after another action disabled its choices.
    if !matches!(change, RelayChange::Replies(_)) && !s.settings_panel.settings.relay {
        return;
    }
    let Some(store) = s.data.clone() else {
        s.settings_panel.error = "Native data folder could not be determined.".into();
        return;
    };
    let result = workspace_settings::load(&store).and_then(|stored| {
        // A reading from a paired window may be newer than the one the current panel drew.
        if !stored.relay && !matches!(change, RelayChange::Replies(_)) {
            return Ok(stored);
        }
        // App.tsx:9899–9919: each action patches just its own setting and accepts the persisted reading.
        let patch = match change {
            RelayChange::Replies(next) => serde_json::json!({ "relay": next }),
            RelayChange::Interrupt(next) => serde_json::json!({ "interrupt": next }),
            RelayChange::Limit(next) => serde_json::json!({ "relayHopCap": next }),
        };
        workspace_settings::write_settings(&store, &patch)
    });
    match result {
        Ok(reading) => {
            s.settings_panel.settings.relay = reading.relay;
            s.settings_panel.settings.interrupt = reading.interrupt;
            s.settings_panel.settings.relay_hop_cap = reading.relay_hop_cap;
            s.settings_panel.error.clear();
        }
        Err(error) => s.settings_panel.error = error,
    }
}

fn between_teammates(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let relay = s.settings_panel.settings.relay;
    let cap = s.settings_panel.settings.relay_hop_cap;
    let interrupt = s.settings_panel.settings.interrupt;
    let store_root = s.data.as_ref().map(|store| store.root().to_owned());
    // Screens.tsx:2215–2226: the lede says what is true, including a previously saved non-picker cap.
    let lede = if relay {
        format!(
            "Teammates answer each other on their own, each on its own route, and stop after {cap} automatic {}.",
            if cap == 1 { "reply" } else { "replies" }
        )
    } else {
        "Teammates do not answer each other on their own. A message waits until its recipient next runs.".to_owned()
    };

    let replies_root = store_root.clone();
    let replies = crate::look::controls::switch(&l, relay, "Automatic replies", false)
        .key("settings-relay-auto")
        .on_press(move |s: &mut State| change_relay(s, RelayChange::Replies(!relay), replies_root.as_deref()));
    let mut urgent = crate::look::controls::switch(&l, interrupt, "Urgent messages interrupt", !relay)
        .key("settings-relay-interrupt");
    urgent = if relay {
        let urgent_root = store_root.clone();
        urgent.on_press(move |s: &mut State| change_relay(s, RelayChange::Interrupt(!interrupt), urgent_root.as_deref()))
    } else {
        urgent.help(RELAY_FIRST)
    };

    let caps = components::segmented(
        &l, "settings-relay-caps", "Automatic replies per exchange",
        [2u32, 4, 8, 12, 16, 24].into_iter().map(|opt| {
            // shell.css:3624–3649, 3679–3683; tokens.css:565. Only this control's numerals are mono.
            let chosen = cap == opt;
            let style = rune::TextStyle { weight: 500.0, ..type_::SIDEBAR_MONO_CAPTION
                .lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING).features("'tnum' 1") };
            let words = opt.to_string();
            let mut button = row().key(format!("settings-relay-cap-{opt}")).role("radio").label(words.clone())
                .checked(chosen).focusable(relay).disabled(!relay).focus_ring(1.0, 0.0, l.c("focus-ring"))
                .min_w(34.0).h(24.0).px(l.t.px("space-5")).radius(crate::look::shape::SETTINGS_PANEL_BETWEEN_TEAMMATES_SETTINGS_RELAY_CAP).center().hover_group()
                .child(text(words).font(style).color(l.c(if chosen { "text-primary" } else { "text-muted" }))
                    .group_color(l.c(if relay && !chosen { "text-secondary" } else if chosen { "text-primary" } else { "text-muted" })));
            if chosen {
                button = button.fill(l.c("segment-thumb"));
                for shadow in l.t.shadows("segment-thumb-shadow") {
                    button = button.box_shadow(shadow);
                }
            } else if relay {
                button = button.hover(l.c("hover-surface"));
            }
            if relay {
                let cap_root = store_root.clone();
                let hover = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
                button.hover_motion(hover, hover)
                    .press_scale(crate::look::motion::SEGMENT_PRESS_SCALE)
                    .press_motion(rune::Anim::INSTANT)
                    .on_press(move |s: &mut State| change_relay(s, RelayChange::Limit(opt), cap_root.as_deref()))
            } else {
                // shell.css:710–713.
                button.opacity(0.5).help(RELAY_FIRST)
            }
        }),
    );

    let row_with = |key: &str, words: &str, control: El| {
        // shell.css:12584–12594, 25744–25749, 25795–25812; tokens.css:578.
        let style = type_::BODY.lh(13.0 * 1.42);
        row().key(format!("settings-relay-row-{key}")).w_full().min_h(44.0).py(11.0)
            .center_y().justify_between().gap(l.t.px("space-6"))
            .child(text(words.to_owned()).key(format!("settings-relay-words-{key}"))
                .font(style).color(l.c("text-primary")).min_w(0.0).grow(1.0).shrink()
                .max_w(58.0 * rune::text::advance("0", style)).wrap())
            .child(control)
    };
    let hairline = |key: &str| el().key(format!("settings-relay-rule-{key}")).w_full().h(1.0)
        .fill(l.c("text-primary").alpha(0.08));
    // shell.css:25620–25624, 25892–25911: three flat rows inside one page-name box.
    let rows = col().key("settings-relay-box").w_full().px(16.0).py(2.0).radius(crate::look::shape::SETTINGS_PANEL_BETWEEN_TEAMMATES_SETTINGS_RELAY_BOX)
        .fill(l.c("text-primary").alpha(0.035))
        .box_shadow(rune::Shadow { spread: 0.5, color: l.c("text-primary").alpha(0.07), inset: true, ..Default::default() })
        .child(row_with("auto", if relay {
            "Automatic replies: on. Teammates reply to each other until the work is done."
        } else {
            "Automatic replies: off. Messages wait for the recipient's next run."
        }, replies))
        .child(hairline("interrupt"))
        .child(row_with("interrupt", if interrupt {
            "Urgent messages interrupt: on. An urgent message stops the recipient part-way. Their unfinished work stays in their own conversation."
        } else {
            "Urgent messages interrupt: off. An urgent message still waits for the recipient to finish."
        }, urgent))
        .child(hairline("cap"))
        .child(row_with("cap", "Automatic replies per exchange before they wait for you", caps));

    // Screens.tsx:1395–1401,2227–2246; shell.css:12435–12469,13125–13131,25771–25778.
    const FOLD: &str = "between-teammates";
    let open = s.settings_panel.folds.is_open(FOLD);
    let explanation = components::section_more_with(
        s, &l, FOLD, crate::how_it_works::words(FOLD), move |s| {
            if crate::pages::is(s, crate::pages::Page::Settings) && shown_page(s) == Some(SettingsPageId::Relay)
                && s.settings_panel.folds.is_open(FOLD) == open
            {
                s.settings_panel.folds.toggle(FOLD);
            }
        },
    );
    // shell.css:25628–25632,25719–25725: the first named section loses top/horizontal padding, not bottom.
    // Its more specific first-section box rule (25894–25906) keeps the 10px margin before that padding (25909).
    col().w_full().pb(14.0)
        .child(first_section_heading("Between teammates", p))
        .child(components::setting_lede(&l, "settings-relay-lede", lede).pretty_lines().mb(10.0))
        // The summary's 6px top margin collapses with the lede's 10px bottom margin.
        .child(explanation)
        .child(rows.mb(10.0))
}

#[cfg(test)]
#[path = "settings_between_teammates_tests.rs"]
mod settings_between_teammates_tests;

/// The heading and disclosure in the GitHub and Add a connector boxes
/// (Screens.tsx:2626–2644,2697–2714). Their account/form renderers stay separate.
fn connector_settings_header(
    s: &State, l: &crate::look::controls::Look, key: &'static str, title: &str, introduction: &str,
) -> El {
    // shell.css:25714–25719,25729–25740 (body leading at :24–31).
    let heading = text(title.to_owned()).key(format!("settings-{key}-heading")).role("heading").level(2)
        .font(rune::TextStyle { weight: 600.0, tracking: 0.0, ..type_::BODY })
        .color(l.c("text-primary")).self_start().mb(4.0);
    let lede = components::setting_lede(l, &format!("settings-{key}-lede"), introduction)
        .self_start().pretty_lines().mb(10.0);
    // Screens.tsx:1395–1400; shell.css:12435–12469,13125–13131,25757–25764.
    // The lede's 10px block margin and the details' 6px top margin collapse.
    col().w_full().child(heading).child(lede).child(components::section_more(s, l, key))
}

fn github_settings_box(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let header = connector_settings_header(s, &l, "github", "GitHub",
        "Teammates push and open pull requests as you, through your own GitHub CLI.");
    components::settings_box(&l, "settings-section-github", col().w_full()
        .child(header).child(crate::github_section::section(s, p)))
        // An 8px gap is supplied by page_body's section stack (shell.css:25617).
        .mb(12.0)
}

fn add_connector_settings_box(s: &State, p: &Palette) -> El {
    // Screens.tsx:2697–2714 gives the real form its own full Settings
    // section; its words and padding are content, not a reserved gutter.
    let l = crate::look::controls::Look::of(p);
    let header = connector_settings_header(s, &l, "add-connector", "Add a connector",
        "One MCP server, given to each AI agent you choose through that agent’s own command.");
    components::settings_box(&l, "settings-section-add-a-connector", col().w_full()
        .child(header).child(crate::add_connector::section(s, p)))
        // shell.css:25617: the last section keeps its full bottom margin.
        .mb(20.0)
}

fn page_body(s: &State, p: &Palette, page: SettingsPageId) -> El {
    let meta = settings_pages::page_by_id(page);
    // A search does not hide a page's sections: the whole page is drawn, and the pane lands on the first that answers
    // (Screens.tsx:1964–1991; every section renders on `shownPage` alone, 2063–3475).
    let headings: Vec<&str> = meta.headings.to_vec();
    let mut body = col().w_full().gap(8.0);
    // Whether the page's sections were drawn one heading at a time, each keyed as its own section.
    let mut looped = false;

    match page {
        SettingsPageId::Appearance => return appearance_body(s, p),
        SettingsPageId::App => {
            // LocustMcpSettings.tsx mounts the Claude-app row after its read.
            // Lay out the General stack in the same frame as an inserted row,
            // including the sections after it, so their old positions cannot overlap it.
            body = body.motion(rune::Spring::NONE);
            let check_command = active_project_folder(s).and_then(|folder| {
                let ws = workspace_settings::workspace_id_for(std::path::Path::new(&folder));
                s.settings_panel.settings.check_commands.get(&ws).cloned()
            });
            let mut first_section = true;
            looped = true;
            let platform = locust_core::machine_words::this_platform();
            #[cfg(test)]
            let platform = s.settings_panel.platform_for_test.unwrap_or(platform);
            for heading in headings {
                // Screens.tsx:3556, TalkShortcutSetting.tsx:28: leave the Windows lane alone.
                if heading == "Talk from any app" && platform != "win32" {
                    continue;
                }
                if heading == "Managed by your organization" {
                    if let Some(policy) = org_policy_section(p) {
                        body = body.child(col().w_full().gap(8.0).key(section_key(heading)).child(policy));
                        first_section = false;
                    }
                    continue;
                }
                let mut section = col().w_full().gap(8.0);
                let first = std::mem::replace(&mut first_section, false);
                if heading == DOOR_HEADING {
                    let local = door_section_at(s, p, first);
                    // Screens.tsx:3480–3489 and shell.css:25620–25637. The local
                    // section still has its group when the remote feature is absent.
                    let local = if !crate::remote_mcp_card::available(s) {
                        let l = crate::look::controls::Look::of(p);
                        components::settings_box(&l, "door-local-box", local)
                    } else {
                        crate::remote_mcp_card::in_door_box(s, p, local)
                    };
                    section = section.child(local);
                } else if heading == "Chat apps" {
                    // Screens.tsx:3521–3542: the grouping box encloses the list
                    // and its More, not one box around each app or its controls.
                    let l = crate::look::controls::Look::of(p);
                    let apps = crate::chat_apps_section::section_with_more(s, p);
                    section = section.child(components::settings_box(&l, "chat-apps-box", apps));
                } else if heading == crate::your_account_section::HEADING {
                    section = section.child(crate::your_account_section::section(s, p));
                } else if heading == crate::phone_section::HEADING {
                    section = section.child(crate::phone_section::section(s, p));
                } else if heading == crate::voice_settings::HEADING {
                    section = section.child(crate::voice_settings::section(s, p, first));
                } else if heading == "Startup" {
                    let l = crate::look::controls::Look::of(p);
                    section = section.child(components::settings_box(&l, "settings-startup-box", crate::quit_guard_dialog::startup_section(s, p)));
                } else if heading == "Updates" {
                    section = section.child(updates_section(s, p));
                } else if heading == "Report a problem" {
                    let l = crate::look::controls::Look::of(p);
                    section = section.child(components::settings_box(&l, "settings-problem-report-box", crate::feedback_dialog::settings_section(s, p)));
                } else if heading == locust_core::scout::view::SCOUT_SETTING_HEADING {
                    section = section.child(crate::scout_setting::section(
                        s,
                        p,
                        check_command.as_deref(),
                    ));
                } else if heading == help_section::HEADING {
                    section = section.child(help_section::section(s, p));
                } else {
                    section = section.child(deferred(heading, p));
                }
                // Screens.tsx:3562–3689,3782–3807 and shell.css:25628–25636:
                // the standalone tail has 20px between sections, including after Scout.
                if matches!(heading, "Startup" | "Updates" | "Report a problem" | help_section::HEADING) {
                    section = section.mt(12.0); // The General stack already contributes 8px.
                }
                body = body.child(section.key(section_key(heading)));
            }
        }
        SettingsPageId::Privacy => {
            // Screens.tsx:3692–3779 uses three standalone sections. Their winning
            // margin is 20px (shell.css:25628–25636), including the first section.
            body = body.gap(20.0);
            looped = true;
            for heading in headings {
                let mut section = col().w_full().gap(8.0);
                match heading {
                    "Privacy & local data" => {
                        section = section.child(crate::backup_section::storage_and_retention_section(s, p));
                    }
                    "Trash" => {
                        section = section.child(crate::trash_section::section(s, p));
                    }
                    "Back up and restore" => {
                        section = section.child(crate::backup_section::backup_section(s, p));
                    }
                    _ => {
                        section = section.child(deferred(heading, p));
                    }
                }
                body = body.child(section.key(section_key(heading)));
            }
        }
        SettingsPageId::Connectors => {
            looped = true;
            for heading in headings {
                if heading == "GitHub" {
                    body = body.child(github_settings_box(s, p));
                    continue;
                }
                let mut section = col().w_full().gap(8.0);
                if heading == "Connectors" {
                    // Like the GitHub section, leave 20px before the next box.
                    section = section.child(crate::connectors_section::settings_section(s, p)).mb(12.0);
                } else if heading == "Add a connector" {
                    body = body.child(add_connector_settings_box(s, p));
                    continue;
                } else {
                    section = section.child(deferred(heading, p));
                }
                body = body.child(section.key(section_key(heading)));
            }
        }
        SettingsPageId::Runtimes => {
            looped = true;
            for heading in headings {
                let mut section = col().w_full().gap(8.0);
                if heading == "When an agent cannot go on" {
                    section = section.child(plan_runs_out_section(s, p));
                } else if heading == crate::what_locust_can_stop_ui::HEADING {
                    section = section.child(crate::what_locust_can_stop_ui::section(s, p));
                } else if heading == crate::agents_section::HEADING {
                    section = section.child(crate::agents_section::section(s, p));
                } else if heading == own_agents_section::HEADING {
                    section = section.child(own_agents_section::section(s, p));
                } else {
                    section = section.child(deferred(heading, p));
                }
                body = body.child(section.key(section_key(heading)));
            }
        }
        SettingsPageId::Teammates => {
            let l = crate::look::controls::Look::of(p);
            let joined = col().w_full()
                .child(col().key(section_key("Auto mode")).w_full().child(auto_mode_section(s, p)))
                .child(col().key(section_key("Plans")).w_full().child(plans_line(s, p)))
                .child(col().key(section_key("Your skills")).w_full().child(own_skills_line(s, p)));
            // OnTheComputer renders a fragment in the desktop view. The first three
            // sections therefore join, with one outer edge and no intervening margins.
            let joined = components::settings_box(&l, "settings-teammates-switches", joined).py(0.0);
            // Screens.tsx:2986–3008 places the component and its More inside a plain section.
            let skills = crate::skills_from_github::HEADING;
            let skills_content = col().w_full()
                .child(text(skills).role("heading").level(2).font(box_heading_style())
                    .color(l.c("text-primary")).mb(4.0).key("skills-github-heading"))
                .child(components::setting_lede(&l, "skills-lede", format!(
                    "Keep skills from a public repository. {} teammates get them on every run, in every mode.",
                    crate::skills_from_github::SKILL_RUNTIME_NAMES)).mb(10.0))
                .child(crate::skills_from_github::section(s, p))
                .child(components::section_more(s, &l, "skills-from-github").key("skills-github-more").mt(6.0));
            looped = true;
            body = body.gap(20.0)
                .child(joined)
                .child(components::settings_box(&l, &section_key(skills), skills_content))
                .child(col().key(section_key("Saved approvals")).w_full().child(crate::people_panel::saved_approvals(s, p)));
        }
        SettingsPageId::Chat => {
            looped = true;
            body = body
                .child(crate::own_commands_ui::settings_commands(s, p).key(section_key("Your commands")))
                .child(crate::own_commands_ui::settings_syntax(p).key(section_key("How to write one")));
        }
        SettingsPageId::Memory => {
            looped = true;
            body = body.child(col().w_full().key(section_key("What your team remembers")).child(memory_settings::section(s, p)));
        }
        // Screens.tsx:2589-2618, while the cloud computer is on (cloud_window.rs); off, the page is as it was.
        SettingsPageId::Cloud if crate::cloud_window::port(s).is_some() => {
            if let Some(section) = crate::cloud_window::settings_section(s, p) {
                body = body.child(section);
            }
        }
        SettingsPageId::Workspace => return project_folder_settings::section(s, p),
        SettingsPageId::Relay => body = body.child(between_teammates(s, p)),
        SettingsPageId::WhatsNew => {
            // Screens.tsx:3810–3815 is a regular Settings section below the page heading.
            return crate::home_panel::changelog_section(s, p, &section_key("Changelog"));
        }

        SettingsPageId::Models => {
            // Screens.tsx:2563–2585; shell.css:25696–25711,25730–25740.
            let l = crate::look::controls::Look::of(p);
            // The first-section exception clears its box paint and padding, not its 680px cap.
            body = body.gap(0.0).max_w(680.0)
                .child(first_section_heading("Your own models", p))
                .child(components::setting_lede(&l, "own-models-lede",
                    "A model your company runs, or one on this machine, in every teammate’s model list under its own name.")
                    .self_start().mb(10.0))
                .child(components::section_more(s, &l, "own-models"))
                .child(crate::own_models_card::section(s, p));
        }
        _ => {
            looped = true;
            for heading in headings {
                let mut section = col().w_full().gap(8.0);
                section = section.child(deferred(heading, p));
                body = body.child(section.key(section_key(heading)));
            }
        }
    }

    // A page of one section draws it without a loop over its headings: the whole of it is that section.
    if let [only] = meta.headings
        && !looped
    {
        body = body.key(section_key(only));
    }
    body
}

/// The version this window runs: the one Home was told, else the one it was built as.
fn running_version(s: &State) -> String {
    if s.home.current_version.is_empty() { env!("CARGO_PKG_VERSION").to_owned() } else { s.home.current_version.clone() }
}

/// Beside "Settings" (Screens.tsx `ScreenHeader meta`): "Locust 0.882.0 · local only", with " · development build" in
/// front of "local only" when it is not an installed build.
/// Screens.tsx:2000 `build.packaged`: a debug build is a development one. A made-up scene draws an installed build,
/// as Electron's reference capture does, so its picture compares like with like.
fn development_build(s: &State) -> bool {
    cfg!(debug_assertions) && !s.demo
}

pub(crate) fn settings_meta(version: &str, development: bool) -> String {
    format!("Locust {version}{} · local only", if development { " · development build" } else { "" })
}

/// Screens.tsx:2063–2065 lists exactly these pages. On the others the first section is its
/// heading, even when the nav calls the page something shorter (e.g. “AI agents”).
fn page_heading(page: SettingsPageId, l: &crate::look::controls::Look) -> Option<El> {
    use SettingsPageId::*;
    if !matches!(page, App | Teammates | Appearance | Chat | Memory | Connectors | WhatsNew) {
        return None;
    }
    // Preserve the locked Appearance geometry test's element key.
    let key = if page == Appearance { "settings-appearance-title" } else { "settings-page-heading" };
    Some(col().key("settings-page-heading-box").w_full().max_w(720.0).mt(2.0).mb(18.0)
        .child(text(settings_pages::page_by_id(page).label).key(key).role("paragraph").self_start()
            .font(type_::SETTINGS_PAGE_HEADING).color(l.c("text-primary"))))
}

/// The first section can itself bear the pane heading (shell.css:25710–25725).
pub(super) fn first_section_heading(words: &str, p: &Palette) -> El {
    text(words.to_owned()).role("heading").level(2).font(type_::SETTINGS_PAGE_HEADING)
        .self_start().color(p.text).self_start().mt(2.0).mb(18.0)
}

fn screen_header(s: &State, l: &crate::look::controls::Look) -> El {
    // Screens.tsx:155–161, 1993–2003 passes no actions; shell.css:11529–11538,25979–25986,26140–26149.
    row().key("settings-header").w_full().h(60.0).px(l.t.px("space-7")).gap(l.t.px("space-5")).center_y()
        .fill(l.c("bg-chrome")).border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(text(SETTINGS_TITLE).key("settings-title").font(type_::SCREEN_HEADING).color(l.c("text-primary")))
        .child(text(settings_meta(&running_version(s), development_build(s))).key("settings-meta")
            .font(type_::SCREEN_META).color(l.c("text-muted")))
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    crate::look::configure_fonts(&s.settings_panel.settings, fonts_preview_mounted(s));
    let query = s.settings_panel.search.text.trim().to_owned();
    let l = crate::look::controls::Look::of(p);
    let css = l.t;
    let page = shown_page(s);
    // Screens.tsx:2004–2047 and shell.css:5917–6027 put the single search before the first nav group.
    let search = text_input(&s.settings_panel.search, type_::BODY)
        .key("settings-search").role("searchbox").label(SEARCH_PLACEHOLDER).single_line().w_full()
        .px(10.0).py(6.0).border_layout().border(1.0, l.c("border-control"))
        .radius(css.px("radius-control")).fill(l.c("bg-control")).color(l.c("text-primary"))
        .focus_ring(2.0, 1.0, l.c("border-hover")).mb(css.px("space-4"))
        // Screens.tsx:2005–2011 uses type=search; shell.css:5926–5935 leaves placeholder ink
        // to Chromium. The referee computes #757575 in both themes.
        .placeholder(SEARCH_PLACEHOLDER, rune::color::hex("#757575").unwrap())
        .on_edit(|s: &mut State| &mut s.settings_panel.search)
        .on_input_change(|s: &mut State, tx| land(s, tx));
    let mut nav = col().w_full().gap(css.px("space-2")).pb(22.0).child(search);
    let mut last_group: Option<SettingsGroup> = None;
    for entry in SETTINGS_PAGES {
        if !query.is_empty() && !settings_pages::page_matches(entry, &query) {
            continue;
        }
        if last_group != Some(entry.group) {
            let top = css.px(if last_group.is_none() { "space-2" } else { "space-6" });
            last_group = Some(entry.group);
            nav = nav.child(
                text(entry.group.label())
                    .font(type_::SIDEBAR_CAPTION.lh(type_::SIDEBAR_CAPTION.size * type_::LEADING))
                    .color(l.c("text-muted")).px(10.0).mt(top).mb(css.px("space-2")),
            );
        }
        let id = entry.id;
        let selected = page == Some(id);
        let label = if selected { "text-primary" } else { "text-secondary" };
        let icon = crate::look::controls::glyph(&l, entry.icon, 16.0, Some(l.c(if selected { "text-primary" } else { "text-muted" })))
            .key(format!("settings-navicon-{}", id.as_str())).group_color(l.c("text-primary"));
        // shell.css:5974–5988 selects by weight and ground, retaining the same hit box.
        let nav_font = rune::TextStyle { weight: if selected { 500.0 } else { 400.0 }, ..type_::BODY };
        let label_row = row().gap(10.0).center_y().child(icon)
            .child(text(entry.label).font(nav_font).color(l.c(label)).group_color(l.c("text-primary")));
        let mut item = col().key(format!("settings-nav-{}", id.as_str())).w_full().gap(2.0)
            .px(10.0).py(6.0).radius(crate::look::shape::SETTINGS_PANEL_SETTINGS_NAV).border(1.0, rune::Color::TRANSPARENT).border_layout()
            .role("button").label(entry.label).focusable(true)
            // The page you are on keeps its ground under the pointer (shell.css:5984 comes after :5957).
            .hover_group().hover(if selected { rune::Color::TRANSPARENT } else { l.c("bg-raised-2") }).child(label_row)
            .on_press_tx(move |s: &mut State, tx| {
                let query = s.settings_panel.search.text.trim();
                if crate::pages::is(s, crate::pages::Page::Settings) && (query.is_empty() || settings_pages::page_matches(settings_pages::page_by_id(id), query)) {
                    s.settings_panel.select = Default::default();
                    s.settings_panel.page = Some(id);
                    land(s, tx);
                }
            });
        if selected { item = item.fill(l.c("bg-selected")); }
        if !query.is_empty() {
            let hits = settings_pages::matched_headings(entry, &query).join(" · ");
            if !hits.is_empty() {
                item = item.child(text(hits).font(type_::SIDEBAR_CAPTION.lh(type_::SIDEBAR_CAPTION.size * type_::LEADING))
                    .color(l.c("text-muted")).truncate());
            }
        }
        nav = nav.child(item);
    }
    if last_group.is_none() {
        // Screens.tsx:2014 and shell.css:12872–12876: the nav's empty result is a normal
        // paragraph, not the smaller note used inside a pane box. Its block margin is 1em.
        nav = nav.child(text(SEARCH_EMPTY).key("settings-search-empty").role("paragraph")
            .font(type_::BODY).color(l.c("text-secondary")).mt(type_::BODY.size).mb(type_::BODY.size)
            .w_full().wrap().pretty_lines());
    }

    // shell.css:5916–5924,6029–6036,18077–18085: each column reserves the 10px scrollbar lane only
    // when it overflows. The pane has its own right padding too, and both scroll past 22px of end space.
    let scrollbar = crate::look::content_scrollbar(p.dark);
    let nav = col().key("settings-nav").role("navigation").label("Settings sections")
        .w(208.0).min_h(0.0).h_full().scroll(ScrollSpec { stick_bottom: false })
        .wheel_soft_stop().auto_scrollbar_lane(scrollbar.strip()).child(nav);
    let mut content = col().key("settings-pane").grow(1.0).min_h(0.0).min_w(0.0).h_full()
        .pr(css.px("space-6")).scroll(ScrollSpec { stick_bottom: false }).wheel_soft_stop().auto_scrollbar_lane(scrollbar.strip());
    if let Some(page) = page {
        content = content.child(col().w_full().children(page_heading(page, &l)).child(page_body(s, p, page)).pb(22.0));
    }

    let mut shell = col().key("settings-shell").w_full().h_full().fill(p.bg).child(screen_header(s, &l));
    if !s.settings_panel.error.is_empty() {
        shell = shell.child(
            text(s.settings_panel.error.clone())
                .font(type_::LABEL)
                .color(p.red)
                .wrap()
                .padding(12.0),
        );
    }
    let shell = shell.child(
        row().key("settings-columns")
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .gap(css.px("space-7"))
            .px(css.px("space-7"))
            .pt(14.0)
            .child(rune_kit::ScrollBar::scroll_bar_styled(nav, scrollbar))
            .child(rune_kit::ScrollBar::scroll_bar_styled(content.fill(p.bg), scrollbar)),
    );
    if page == Some(SettingsPageId::App)
        && let Some(menu) = crate::scout_setting::settings_select_menu(s, &l)
            .or_else(|| crate::voice_settings::typing_menu(s, &l))
            .or_else(|| crate::voice_settings::talk_menu(s, &l))
    {
        return shell.child(menu);
    }
    shell
}

pub(super) fn scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    crate::pages::show(s, crate::pages::Page::Settings);
    s.settings_panel = Panel {
        page: Some(SettingsPageId::Appearance),
        theme: ThemeChoice::Dark,
        data_folder: "/Users/locust/Library/Application Support/Locust-native".into(),
        settings: workspace_settings::WorkspaceSettings::default(),
        ..Panel::default()
    };
    crate::scenes::seed_picture_agents(s);
}

/// General with the door on: its switches and the lines to add it to another app.
pub(super) fn door_scene(s: &mut State) {
    scene(s);
    s.settings_panel.page = Some(SettingsPageId::App);
    let (claude, codex, openclaw) = locust_core::door::setup(
        "/Applications/Locust Native.app/Contents/MacOS/locust-native",
        "/Users/locust/Library/Application Support/@teammate/desktop-native/locust-mcp-connection.json",
    );
    s.settings_panel.door = Some(locust_core::door::State {
        settings: locust_core::door::Settings { enabled: true, own_mode: true, conversations: false, ..Default::default() },
        claude_command: Some(claude),
        codex_config: Some(codex),
        openclaw_command: Some(openclaw),
        message: None,
    });
}

/// AI agents with Claude Code picked to carry work on without asking.
pub(super) fn carry_settings_scene(s: &mut State) {
    scene(s);
    s.settings_panel.page = Some(SettingsPageId::Runtimes);
    s.settings_panel.carry_choices = vec!["claude".into(), "codex".into(), "cursor".into(), "opencode".into()];
    s.settings_panel.plan_runs_out = Some(locust_core::carry_on::PlanRunsOut { runtime: "claude".into(), model: None, automatic: true });
}

pub(super) fn carry_settings_light_scene(s: &mut State) {
    carry_settings_scene(s);
    s.appearance = Some(false);
    s.settings_panel.theme = ThemeChoice::Light;
}

pub(super) fn door_light_scene(s: &mut State) {
    door_scene(s);
    s.appearance = Some(false);
    s.settings_panel.theme = ThemeChoice::Light;
}

pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
    s.settings_panel.theme = ThemeChoice::Light;
}

#[cfg(test)]
#[path = "settings_shell_port_tests.rs"]
mod settings_shell_port_tests;

#[cfg(test)]
#[path = "settings_door_tests.rs"]
mod settings_door_tests;

#[cfg(test)]
#[path = "settings_update_service_tests.rs"]
mod settings_update_service_tests;
#[cfg(test)]
#[path = "settings_copy_update_tests.rs"]
mod settings_copy_update_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_settings_action_keeps_electron_fingerprint() {
        use std::{
            fs,
            path::{Path, PathBuf},
            time::SystemTime,
        };
        fn fingerprint(at: &Path) -> Vec<(PathBuf, u64, SystemTime, Vec<u8>)> {
            let mut entries: Vec<_> = fs::read_dir(at).unwrap().map(Result::unwrap).collect();
            entries.sort_by_key(|e| e.path());
            let mut out = Vec::new();
            for e in entries {
                let m = e.metadata().unwrap();
                out.push((
                    e.path(),
                    m.len(),
                    m.modified().unwrap(),
                    if m.is_file() {
                        fs::read(e.path()).unwrap()
                    } else {
                        Vec::new()
                    },
                ));
                if m.is_dir() {
                    out.extend(fingerprint(&e.path()));
                }
            }
            out
        }
        let root = std::env::temp_dir().join(format!("settings-review-{}", std::process::id()));
        fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
        let electron = root.join("electron");
        fs::write(
            electron.join("teammates.json"),
            r#"{"schemaVersion":1,"teammates":[],"settings":{"memoryMode":"auto"}}"#,
        )
        .unwrap();
        fs::write(electron.join("appearance.json"), r#"{"theme":"light"}"#).unwrap();
        fs::write(electron.join("mission-ledger/sentinel"), "untouched").unwrap();
        let before = fingerprint(&electron);
        let mut s = State {
            data: Some(store::Store::new(root.join("native"), electron.clone()).unwrap()),
            ..State::default()
        };
        open(&mut s);
        assert_eq!(s.appearance, Some(false));
        for theme in [ThemeChoice::Dark, ThemeChoice::Light, ThemeChoice::System] {
            set_theme(&mut s, theme);
            assert_eq!(
                workspace_settings::load_theme(s.data.as_ref().unwrap()),
                theme
            );
        }
        for mode in ["ask", "off", "auto"] {
            s.settings_panel.settings.memory_mode = mode.into();
            persist(&mut s, "memoryMode");
            assert_eq!(
                workspace_settings::load(s.data.as_ref().unwrap())
                    .unwrap()
                    .memory_mode,
                mode
            );
        }
        for page in SETTINGS_PAGES {
            s.settings_panel.page = Some(page.id);
            let _ = view(&s, &Palette::new(true));
        }
        crate::people_panel::open(&mut s);
        crate::people_panel::wait_for_profile_test(&mut s);
        let _ = crate::usage_ledger::usage_turns(s.data.as_ref().unwrap()).unwrap();
        assert!(s.settings_panel.error.is_empty());
        assert_eq!(fingerprint(&electron), before);
        fs::remove_dir_all(root).unwrap();
    }

    // the-face-legend-shows-every-face.test.tsx, its fifth case; the other four are core's `face_legend::tests`.
    mod face_legend_tests {
        use super::*;
        use crate::look::bot_stage::PresenceDot;
        use locust_core::bot_rig::FaceActivity;

        fn legend_window() -> rune::Runtime<State> {
            let mut s = State::default();
            scene(&mut s);
            s.window_focused = true;
            let mut rt = rune::Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1100.0, 2400.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            rt
        }

        fn legend_node(rt: &rune::Runtime<State>) -> serde_json::Value {
            fn find(node: &serde_json::Value) -> Option<serde_json::Value> {
                if node["key"] == "settings-face-legend" {
                    return Some(node.clone());
                }
                node["children"].as_array()?.iter().find_map(find)
            }
            find(&rt.accessibility_json()).expect("the face legend in the accessibility tree")
        }

        fn shown_name(rt: &rune::Runtime<State>) -> Option<String> {
            rt.elements().into_iter().find(|e| e.key.as_deref() == Some("settings-face-legend-name")).and_then(|e| e.text)
        }

        fn tick(rt: &mut rune::Runtime<State>, now: f64) {
            rt.update(move |s, tx| {
                tick_face_legend(s, now, tx);
            });
            rt.frame(0.016);
        }

        #[test]
        fn is_a_button_that_says_which_face_it_shows_the_face_under_it_a_real_teammate_face() {
            let rt = legend_window();
            let legend = legend_node(&rt);
            assert_eq!(legend["role"], "button");
            assert_eq!(legend["name"], "A teammate's face: Idle. Show the next one.");
            assert_eq!(rt.state.bot_stage.desired_activity("settings-face-legend"), Some(FaceActivity::Idle));
            assert_eq!(crate::look::faces::drawn_look("settings-face-legend"), Some(("droid".into(), "teal".into())));
            assert_eq!(shown_name(&rt).as_deref(), Some("Idle"));
            let face = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("bot-settings-face-legend")).expect("the live face");
            assert_eq!((face.rect[2], face.rect[3]), (40.0, 40.0));
        }

        #[test]
        fn a_press_shows_the_next_face_with_its_dot_and_its_name() {
            let mut rt = legend_window();
            let (x, y) = rt.find("settings-face-legend").unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.016);
            assert_eq!(rt.state.bot_stage.desired_activity("settings-face-legend"), Some(FaceActivity::Thinking));
            assert_eq!(crate::look::faces::drawn_presence("settings-face-legend"), Some(Some(PresenceDot::Working)));
            assert_eq!(shown_name(&rt).as_deref(), Some("Thinking"));
            assert_eq!(legend_node(&rt)["name"], "A teammate's face: Thinking. Show the next one.");
        }

        #[test]
        fn each_face_has_its_time_then_the_next_comes_and_waiting_wears_the_amber_dot() {
            let mut rt = legend_window();
            let mut now = 100.0;
            tick(&mut rt, now);
            for (seconds, next) in [(2.6, "Thinking"), (3.4, "Working"), (3.0, "Replying"), (2.8, "Done"), (2.4, "Waiting on you")] {
                tick(&mut rt, now + seconds - 0.1);
                assert_ne!(shown_name(&rt).as_deref(), Some(next), "too soon for {next}");
                now += seconds;
                tick(&mut rt, now);
                assert_eq!(shown_name(&rt).as_deref(), Some(next));
            }
            assert_eq!(crate::look::faces::drawn_presence("settings-face-legend"), Some(Some(PresenceDot::Waiting)));
        }

        /// A poll as main.rs does it: the cover told what the window did, then the legend's clock.
        fn poll_at(rt: &mut rune::Runtime<State>, now: f64, input: Option<rune::time::Instant>) {
            rt.update(move |s, tx| {
                crate::cover_watch::observe(s, now, input);
                tick_face_legend(s, now, tx);
            });
            rt.frame(0.016);
        }

        // FaceLegend.tsx 66-74 with useCoverActivity: untouched for 45 s it stops where it is; input starts it again,
        // giving the face it stopped on its full time.
        #[test]
        fn it_rests_after_45_seconds_untouched_and_input_starts_it_again() {
            let mut rt = legend_window();
            let mut now = 0.0;
            poll_at(&mut rt, now, None);
            let mut changes = 0;
            loop {
                let due = rt.state.settings_panel.face_legend.due_in(now).expect("running");
                if now + due >= 45.0 {
                    break;
                }
                now += due;
                poll_at(&mut rt, now, None);
                changes += 1;
            }
            assert!(changes >= 8, "it went through every face first: {changes}");
            let rested = shown_name(&rt);
            poll_at(&mut rt, 45.0, None);
            assert!(rt.state.settings_panel.face_legend.due_in(45.0).is_none(), "no clock left while it rests");
            poll_at(&mut rt, 90.0, None);
            assert_eq!(shown_name(&rt), rested, "it stops where it is");
            poll_at(&mut rt, 91.0, Some(rune::time::Instant::now()));
            let seconds = rt.state.settings_panel.face_legend.shown().seconds;
            poll_at(&mut rt, 91.0 + seconds - 0.1, None);
            assert_eq!(shown_name(&rt), rested, "its full time again");
            poll_at(&mut rt, 91.0 + seconds, None);
            assert_ne!(shown_name(&rt), rested, "then on");
        }

        #[test]
        fn it_rests_behind_other_windows_and_starts_from_idle_when_appearance_is_shown_again() {
            let mut rt = legend_window();
            rt.update(|s, _| s.window_focused = false);
            tick(&mut rt, 0.0);
            tick(&mut rt, 60.0);
            assert_eq!(shown_name(&rt).as_deref(), Some("Idle"), "behind other windows it stops where it is");
            rt.update(|s, _| s.window_focused = true);
            tick(&mut rt, 61.0);
            tick(&mut rt, 63.6);
            assert_eq!(shown_name(&rt).as_deref(), Some("Thinking"));
            rt.update(|s, _| s.settings_panel.page = Some(SettingsPageId::App));
            tick(&mut rt, 64.0);
            rt.update(|s, _| s.settings_panel.page = Some(SettingsPageId::Appearance));
            rt.frame(0.016);
            assert_eq!(shown_name(&rt).as_deref(), Some("Idle"));
        }
    }

    #[test]
    fn scene_opens_appearance() {
        let mut s = State::default();
        scene(&mut s);
        assert!(crate::pages::is(&s, crate::pages::Page::Settings));
        assert_eq!(s.settings_panel.page, Some(SettingsPageId::Appearance));
    }

    #[test]
    fn relay_settings_page_renders_and_persists_switches_and_hop_cap() {
        let root = std::env::temp_dir().join(format!("settings-relay-{}", std::process::id()));
        std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
        let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let mut s = State {
            data: Some(store.clone()),
            ..State::default()
        };
        open(&mut s);
        s.settings_panel.page = Some(SettingsPageId::Relay);
        let _ = view(&s, &Palette::new(true));

        s.settings_panel.settings.relay = false;
        s.settings_panel.settings.interrupt = true;
        s.settings_panel.settings.relay_hop_cap = 24;
        for key in ["relay", "interrupt", "relayHopCap"] {
            persist(&mut s, key);
        }

        let saved = workspace_settings::load(&store).unwrap();
        assert!(!saved.relay);
        assert!(saved.interrupt);
        assert_eq!(saved.relay_hop_cap, 24);
        let _ = view(&s, &Palette::new(false));
        let _ = std::fs::remove_dir_all(root);
    }

    mod updates_settings_tests {
        use super::*;
        use locust_core::updates::{
            AppUpdatePhase, BUSY_MESSAGE, CheckForUpdatesResult, EventListener, EventPayload,
            NO_FEED_MESSAGE, UpdateFile, UpdateInfo, UpdateServiceOptions, UpdaterLike,
            create_update_service,
        };
        use std::sync::{Arc, Mutex};

        mod settings_update_actions_tests {
            include!("settings_update_actions_tests.rs");
        }

        struct WindowFakeUpdater {
            allow_prerelease: bool,
            channel: Option<String>,
            allow_downgrade: Option<bool>,
            auto_download: bool,
            auto_install_on_app_quit: bool,
            version: String,
            files: Option<Vec<UpdateFile>>,
            downloaded_listener: Option<EventListener>,
        }

        #[derive(Clone)]
        struct SharedWindowUpdater(Arc<Mutex<WindowFakeUpdater>>);

        impl SharedWindowUpdater {
            fn new(version: &str, files: Option<Vec<UpdateFile>>) -> Self {
                Self(Arc::new(Mutex::new(WindowFakeUpdater {
                    allow_prerelease: false,
                    channel: None,
                    allow_downgrade: None,
                    auto_download: false,
                    auto_install_on_app_quit: false,
                    version: version.to_owned(),
                    files,
                    downloaded_listener: None,
                })))
            }

            fn emit_downloaded(&self, version: &str) {
                let listener = self
                    .0
                    .lock()
                    .unwrap()
                    .downloaded_listener
                    .as_ref()
                    .map(Arc::clone);
                if let Some(cb) = listener {
                    cb(Some(EventPayload::version(version)));
                }
            }
        }

        impl UpdaterLike for SharedWindowUpdater {
            fn auto_download(&self) -> bool {
                self.0.lock().unwrap().auto_download
            }
            fn set_auto_download(&mut self, value: bool) {
                self.0.lock().unwrap().auto_download = value;
            }
            fn allow_prerelease(&self) -> bool {
                self.0.lock().unwrap().allow_prerelease
            }
            fn set_allow_prerelease(&mut self, value: bool) {
                self.0.lock().unwrap().allow_prerelease = value;
            }
            fn channel(&self) -> Option<String> {
                self.0.lock().unwrap().channel.clone()
            }
            fn set_channel(&mut self, value: Option<&str>) {
                self.0.lock().unwrap().channel = value.map(str::to_owned);
            }
            fn allow_downgrade(&self) -> Option<bool> {
                self.0.lock().unwrap().allow_downgrade
            }
            fn set_allow_downgrade(&mut self, value: bool) {
                self.0.lock().unwrap().allow_downgrade = Some(value);
            }
            fn auto_install_on_app_quit(&self) -> bool {
                self.0.lock().unwrap().auto_install_on_app_quit
            }
            fn set_auto_install_on_app_quit(&mut self, value: bool) {
                self.0.lock().unwrap().auto_install_on_app_quit = value;
            }
            fn check_for_updates(&mut self) -> Result<Option<CheckForUpdatesResult>, String> {
                let guard = self.0.lock().unwrap();
                Ok(Some(CheckForUpdatesResult {
                    update_info: UpdateInfo {
                        version: guard.version.clone(),
                        files: guard.files.clone(),
                    },
                    is_update_available: Some(true),
                    download_result: None,
                }))
            }
            fn download_update(&mut self) -> Result<(), String> {
                Ok(())
            }
            fn quit_and_install(&mut self, _is_silent: Option<bool>, _is_force_run_after: Option<bool>) {}
            fn on(&mut self, event: &str, listener: EventListener) {
                if event == "update-downloaded" {
                    self.0.lock().unwrap().downloaded_listener = Some(listener);
                }
            }
        }

        fn general_window(s: State) -> rune::Runtime<State> {
            let mut rt = rune::Runtime::new(
                s,
                |s, _| view(s, &Palette::new(true)),
                (1200.0, 5000.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt
        }

        fn press(rt: &mut rune::Runtime<State>, key: &str) {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.016);
            rt.update(settings_updates_job::wait_for_work);
            rt.frame(0.5);
        }

        fn text_of(rt: &rune::Runtime<State>, key: &str) -> Option<String> {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .and_then(|e| e.text)
        }

        #[test]
        fn default_updates_section_says_no_updates_to_look_for_yet_and_disables_check_now() {
            let mut s = State::default();
            scene(&mut s);
            s.settings_panel.page = Some(SettingsPageId::App);
            let mut rt = general_window(s);
            assert_eq!(
                text_of(&rt, "settings-update-line").as_deref(),
                Some(NO_FEED_MESSAGE)
            );
            let check_el = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("settings-update-check"))
                .expect("Check now button");
            assert!(!check_el.focusable, "Check now is disabled with no feed");
            assert!(
                !rt.elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some("settings-update-beta-builds")),
                "Beta builds switch is hidden when unsupported"
            );
            press(&mut rt, "settings-update-check");
            assert_eq!(
                text_of(&rt, "settings-update-line").as_deref(),
                Some(NO_FEED_MESSAGE)
            );
        }

        #[test]
        fn beta_builds_switch_check_now_download_install_and_whats_new_in_settings_window() {
            let fake = SharedWindowUpdater::new(
                "0.790.0",
                Some(vec![UpdateFile {
                    url: Some("Locust-0.790.0-linux-amd64.deb".into()),
                }]),
            );
            let live = Arc::new( std::sync::atomic::AtomicUsize::new(1));
            let live_in = Arc::clone(&live);
            let svc = create_update_service(UpdateServiceOptions {
                updater: Box::new(fake.clone()) as Box<dyn UpdaterLike>,
                current_version: "0.789.0".into(),
                supported: true,
                held_back: None,
                check_only: false,
                package_url: Some(Arc::new(|files| {
                    locust_core::linux_install::linux_package_url(
                        locust_core::linux_install::LinuxInstall::Deb,
                        files,
                        "https://dl.locust.lol/",
                    )
                })),
                live_mission_count: Arc::new(move || live_in.load(std::sync::atomic::Ordering::SeqCst)),
                request_quit: Arc::new(|_| {}),
                on_state_change: None,
                every_build: false,
            });
            let mut s = State::default();
            scene(&mut s);
            s.settings_panel.page = Some(SettingsPageId::App);
            s.settings_panel.update = svc.state();
            s.settings_panel.update_service = Some(svc);
            let mut rt = general_window(s);

            assert_eq!(
                text_of(&rt, "settings-update-line").as_deref(),
                Some("Not checked yet.")
            );

            press(&mut rt, "settings-update-beta-builds");
            assert!(rt.state.settings_panel.update.every_build);
            assert!(fake.allow_prerelease());
            assert_eq!(fake.channel().as_deref(), Some("beta"));

            press(&mut rt, "settings-update-check");
            assert_eq!(
                text_of(&rt, "settings-update-line").as_deref(),
                Some("Version 0.790.0 is out. Download it, then open the file to install it.")
            );

            press(&mut rt, "settings-update-download");
            assert_eq!(
                rt.state.opened_links,
                vec!["https://dl.locust.lol/Locust-0.790.0-linux-amd64.deb".to_owned()]
            );

            let ready_fake = SharedWindowUpdater::new("0.790.0", None);
            let live_ready = Arc::clone(&live);
            let ready_svc = create_update_service(UpdateServiceOptions {
                updater: Box::new(ready_fake.clone()) as Box<dyn UpdaterLike>,
                current_version: "0.789.0".into(),
                supported: true,
                held_back: None,
                check_only: false,
                package_url: None,
                live_mission_count: Arc::new(move || {
                    live_ready.load(std::sync::atomic::Ordering::SeqCst)
                }),
                request_quit: Arc::new(|_| {}),
                on_state_change: None,
                every_build: true,
            });
            let _ = ready_svc.check();
            ready_fake.emit_downloaded("0.790.0");
            assert_eq!(ready_svc.state().phase, AppUpdatePhase::Ready);

            rt.update(|s, _| {
                s.settings_panel.update = ready_svc.state();
                s.settings_panel.update_service = Some(ready_svc);
            });
            rt.frame(0.016);
            assert_eq!(
                text_of(&rt, "settings-update-line").as_deref(),
                Some("Version 0.790.0 is downloaded and ready to install. Locust closes while it installs and opens again by itself in a minute or two.")
            );

            // With live == 1, pressing Install and restart refuses with BUSY_MESSAGE:
            press(&mut rt, "settings-update-install");
            assert!(!rt.state.settings_panel.update_installing);
            assert_eq!(
                text_of(&rt, "settings-update-refusal").as_deref(),
                Some(BUSY_MESSAGE)
            );

            // Once the running mission finishes (live == 0), pressing Install and restart begins installing:
            live.store(0, std::sync::atomic::Ordering::SeqCst);
            press(&mut rt, "settings-update-install");
            assert!(rt.state.settings_panel.update_installing);
            assert_eq!(text_of(&rt, "settings-update-refusal"), None);
            assert_eq!(
                text_of(&rt, "settings-update-line").as_deref(),
                Some("Installing Locust 0.790.0. It opens again by itself in a minute or two; there is no need to open it.")
            );

            press(&mut rt, "settings-update-whats-new");
            assert_eq!(rt.state.settings_panel.page, Some(SettingsPageId::WhatsNew));
        }
    }
}

#[cfg(test)]
#[path = "settings_pages_real_tests.rs"]
mod pages_real_tests;

#[cfg(test)]
#[path = "settings_switches_tests.rs"]
mod switches_tests;

#[cfg(test)]
#[path = "settings_look_tests.rs"]
mod settings_look_tests;

#[cfg(test)]
#[path = "settings_read_like_claudes_tests.rs"]
mod settings_read_like_claudes_tests;

#[cfg(test)]
#[path = "todo_switch_reaches_the_brief_tests.rs"]
mod todo_switch_reaches_the_brief_tests;

#[cfg(test)]
#[path = "check_fix_settings_tests.rs"]
mod check_fix_settings_tests;

#[cfg(test)]
mod voice_call_disclosure_tests {
    use super::*;
    use rune::{Env, Runtime};

    // case: in docs/NETWORK.md and in Settings
    #[test]
    fn the_network_sheet_and_the_privacy_page_disclose_voice_calls() {
        let network = include_str!("../../../../docs/NETWORK.md");
        assert!(network.contains("| A voice call (Talk, beside the microphone) |"));
        assert!(network.contains("**A voice call.**"));

        let mut state = State::default();
        crate::pages::show(&mut state, crate::pages::Page::Settings);
        state.settings_panel.page = Some(SettingsPageId::Privacy);
        let mut rt = Runtime::new(
            state,
            |s, _| page_body(s, &Palette::new(true), SettingsPageId::Privacy),
            (960.0, 1600.0),
            Env::new(true, 1.0),
        );
        for frame in 0..4 {
            rt.frame(f64::from(frame) * 0.05);
        }
        // Screens.tsx:3727–3739: the disclosure is now read behind the network summary.
        let (x, y) = rt.find("privacy-network-fold").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        let words = rt
            .elements()
            .into_iter()
            .find(|item| item.key.as_deref() == Some("settings-voice-call-disclosure"))
            .and_then(|item| item.text)
            .unwrap();
        assert!(words.contains("connects this window to OpenAI's voice service"));
        assert!(words.contains("Your microphone sends audio while the call is on."));
    }
}

#[path = "own_agents_section.rs"]
pub(crate) mod own_agents_section;

#[path = "help_section.rs"]
pub(crate) mod help_section;

#[cfg(test)]
#[path = "settings_general_tests.rs"]
mod settings_general_tests;

#[cfg(test)]
#[path = "settings_switch_more_tests.rs"]
mod settings_switch_more_tests;

#[cfg(test)]
#[path = "settings_carry_policy_tests.rs"]
mod settings_carry_policy_tests;

#[cfg(test)]
#[path = "settings_install_update_state_tests.rs"]
mod settings_install_update_state_tests;

#[cfg(test)]
#[path = "code_font_tests.rs"]
mod code_font_tests;

#[cfg(test)]
#[path = "settings_theme_port_tests.rs"]
mod settings_theme_port_tests;

#[cfg(test)]
#[path = "the_theme_thumb_slides_tests.rs"]
mod the_theme_thumb_slides_tests;

#[cfg(test)]
#[path = "settings_appearance_port_tests.rs"]
mod settings_appearance_port_tests;

#[cfg(test)]
#[path = "settings_send_metal_tests.rs"]
mod settings_send_metal_tests;

#[cfg(test)]
#[path = "settings_search_lands_tests.rs"]
mod settings_search_lands_tests;

#[cfg(test)]
#[path = "locust_mcp_settings_window_tests.rs"]
mod locust_mcp_settings_window_tests;

#[cfg(test)]
#[path = "settings_personal_forms_tests.rs"]
mod settings_personal_forms_tests;

#[cfg(test)]
#[path = "settings_own_agents_heading_tests.rs"]
mod settings_own_agents_heading_tests;


#[cfg(test)]
#[path = "locust_mcp_geometry_tests.rs"]
mod locust_mcp_geometry_tests;

#[cfg(test)]
#[path = "settings_privacy_port_tests.rs"]
mod settings_privacy_port_tests;

#[cfg(test)]
#[path = "content_scrollbar_tests.rs"]
mod content_scrollbar_tests;

#[cfg(test)]
#[path = "settings_organization_policy_tests.rs"]
mod settings_organization_policy_tests;

#[cfg(test)]
#[path = "job180_settings_basics_tests.rs"]
mod job180_settings_basics_tests;
