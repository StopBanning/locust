//! Each runtime's own slash commands in the `/` menu (Electron 0.426, `slashCommands.ts` `runtimeSlashCommands`), and
//! Compact now from the context ring (0.797, `compactNow.ts`, `ContextRing.tsx`).
//!
//! The lists are kept by the engine as each runtime tells them (`locust_core::runtime_commands`); the window reads them
//! in a job at start and again whenever a turn ends, never while drawing.

use super::*;
use locust_core::auto_compact::{self, Level};
use locust_core::compact_now::{self, CompactOffer, OfferInput};
use locust_core::runtime_commands::CommandInfo;
use std::collections::BTreeMap;

type CompactScope = (String, String, String);
type CompactChoice = auto_compact::Preference;

#[derive(Default)]
pub(super) struct Commands {
    pub by_runtime: BTreeMap<String, Vec<CommandInfo>>,
    pub asked: bool,
    pub was_running: bool,
    claude_ready: bool,
    opencode_ready: Option<String>,
    #[cfg(test)]
    test_reader: Option<std::sync::Arc<dyn Fn(&locust_core::store::Store,&std::path::Path,bool,Option<&str>,Option<rune::Waker>)->BTreeMap<String,Vec<CommandInfo>>+Send+Sync>>,
    /// The engine's `list_changes` and `catalog_changes` as this window last read them.
    seen_lists: u64,
    seen_catalog: u64,
    /// App.tsx:2755 keeps this budget for the window, not for one menu opening.
    model_retries: u8,
    model_retry: Option<(String, f64)>,
    retry_request: Option<String>,
    /// The context ring's menu is open.
    pub ring_open: bool,
    /// Claude Code's own `/context` estimate for the conversation's last finished turn (0.806), read when the menu
    /// opens; nothing for another agent, while a turn runs, or when it could not be read.
    pub breakdown: Option<locust_core::claude_context::ClaudeContextBreakdown>,
    /// The conversation the breakdown is read for, while the menu is open on a finished Claude turn.
    pub breakdown_for: Option<String>,
    breakdown_tip: Option<String>,
    // The same mission names can exist in two profile copies. Keep
    // the source of the existing reader with the receipt.
    breakdown_scope: Option<(std::path::PathBuf, std::path::PathBuf, Option<String>)>,
    /// A new conversation or tip asks again or cancels. Latest discards even an already-landed older answer.
    pub breakdown_job: Latest<Option<locust_core::claude_context::ClaudeContextBreakdown>>,
    compact_for: Option<CompactScope>,
    compact_choice: Option<CompactChoice>,
    pub(super) compact_choice_job: Latest<Option<CompactChoice>>,
    compact_choices_open: bool,
    compact_active: Option<Level>,
    compact_error: Option<String>,
}

/// Read the lists at start, after every turn ends, and when Claude Code gave a new one. The engine asks Claude Code for
/// its own the first time they are read with it ready (index.ts:6934-6939), and with them the models its picker lists:
/// once it has, the models are read again (index.ts `models-changed`).
pub(super) fn poll(s: &mut State) -> bool {
    #[cfg(test)]
    let stand_in=s.runtime_commands.test_reader.clone();
    poll_with_runtime_reader(s, move |store, folder, claude_ready, opencode_ready, wake| {
        #[cfg(test)]
        if let Some(stand_in)=stand_in {return stand_in(store,folder,claude_ready,opencode_ready,wake);}
        // A test's window never starts this computer's Claude Code: its real list would reach every other test in the
        // process, and make them read their models again.
        locust_core::runtime_commands::read_for_window(store, folder, claude_ready && !cfg!(test), if cfg!(test){None}else{opencode_ready}, wake)
    })
}

#[cfg(test)]
fn poll_with_reader(
    s:&mut State,
    read:impl FnOnce(&locust_core::store::Store,&std::path::Path,bool,Option<rune::Waker>)->BTreeMap<String,Vec<CommandInfo>>+Send+'static,
)->bool{
    poll_with_runtime_reader(s,move|store,folder,claude,_,wake|read(store,folder,claude,wake))
}
fn poll_with_runtime_reader(
    s:&mut State,
    read:impl FnOnce(&locust_core::store::Store,&std::path::Path,bool,Option<&str>,Option<rune::Waker>)->BTreeMap<String,Vec<CommandInfo>>+Send+'static,
)->bool {
    let mut changed = false;
    if let Some(lists) = s.runtime_commands_job.take() {
        s.runtime_commands.by_runtime = lists;
        changed = true;
    }
    let running = turn_running(s);
    let ended = s.runtime_commands.was_running && !running;
    s.runtime_commands.was_running = running;
    let lists = locust_core::runtime_commands::list_changes();
    let told = lists != s.runtime_commands.seen_lists;
    let claude_ready = s.settings_panel.agents.as_deref().unwrap_or_default()
        .iter().any(|agent| agent.id == "claude" && agent.installed && agent.ready);
    let claude_became_ready = claude_ready && !s.runtime_commands.claude_ready;
    let opencode_ready=s.settings_panel.agents.as_deref().unwrap_or_default().iter()
        .find(|agent|agent.id=="opencode"&&agent.installed&&agent.ready)
        .map(|agent|agent.version.clone().unwrap_or_default());
    let opencode_changed=opencode_ready!=s.runtime_commands.opencode_ready;
    if (!s.runtime_commands.asked || ended || told || claude_became_ready || opencode_changed) && !s.runtime_commands_job.is_pending()
        && let Some(store) = s.data.clone()
    {
        s.runtime_commands.asked = true;
        s.runtime_commands.seen_lists = lists;
        s.runtime_commands.claude_ready = claude_ready;
        s.runtime_commands.opencode_ready=opencode_ready.clone();
        let folder = commands_folder(s);
        let wake = s.send_waker.clone();
        s.runtime_commands_job.request((store, folder), move |(store, folder)| {
            read(&store, &folder, claude_ready, opencode_ready.as_deref(), wake)
        });
    }
    let catalog = locust_core::models::catalog_changes();
    if catalog != s.runtime_commands.seen_catalog {
        s.runtime_commands.seen_catalog = catalog;
        read_models_again(s);
        changed = true;
    }
    changed |= read_breakdown(s, running);
    changed |= read_compact_choice(s);
    changed
}

/// Where Claude Code is asked from (index.ts `workspacePath`): the conversation's teammate's folder, else the folder
/// the app was started in.
fn commands_folder(s: &State) -> std::path::PathBuf {
    selected_conversation(s)
        .and_then(|(teammate, _)| teammate.folder.clone())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default()
}

/// The catalog was set aside for Claude Code's own list: the list the composer shows stays until its new reading
/// lands, and the others are read again when they are next shown.
fn read_models_again(s: &mut State) {
    let shown = crate::composer_target(s).map(|target| target.teammate.id.clone());
    let others: Vec<String> = s.models.keys().filter(|id| Some(*id) != shown.as_ref()).cloned().collect();
    for id in others {
        s.models.remove(&id);
    }
    if let Some(id) = shown.filter(|id| s.models.contains_key(id)) {
        crate::model_request()(s, id);
    }
}

// App.tsx:2749–2766: a usable runtime may finish discovering its models long
// after it became usable. Keep the displayed list, and ask again for the
// catalogue only while the composer that can show it is mounted. A real
// request owns the existing model_job; its answer wakes the next data poll.
const MODEL_RETRY_DELAY: Duration = Duration::from_secs(5);
const MODEL_RETRY_LIMIT: u8 = 12;

/// A new catalogue answer restarts the effect's dependency on models.
pub(super) fn model_retry_answered(s: &mut State, id: &str) -> bool {
    if s.runtime_commands.model_retry.as_ref().is_some_and(|(owner, _)| owner == id) {
        s.runtime_commands.model_retry = None;
    }
    s.runtime_commands.retry_request.take().as_deref() == Some(id)
}

/// A new explicit catalogue request supersedes the previous Latest request.
pub(super) fn model_retry_superseded(s: &mut State) {
    s.runtime_commands.retry_request = None;
}

fn catalogue_waiting_here(s: &State) -> Option<String> {
    if s.demo || s.engine.is_none() || (s.load_error.is_some() && s.ledger.is_none()) {
        return None;
    }
    let page = crate::page_shown(s);
    if !matches!(page, crate::pages::Page::Home | crate::pages::Page::Conversation)
        && !(page == crate::pages::Page::Compare && crate::compare_view::on_screen(s).is_some())
    {
        return None;
    }
    let id = crate::composer_target(s)?.teammate.id.as_str();
    let awaiting = s.settings_panel.agents.as_deref()?.iter().any(|agent| {
        // status.ts:131–133 and shared/runtimes.ts:25–27. Apple is also
        // a mission runtime, though route_at_start's unaddressed picker
        // never selects it as a fresh default.
        agent.ready && agent.status == locust_core::agents::Probe::Ready
            && (locust_core::route_at_start::is_mission_runtime(&agent.id) || agent.id == "apple")
            && !s.models.listed_runtime_has_models(id, &agent.id)
    });
    awaiting.then(|| id.to_owned())
}

fn retry_candidate(s: &State) -> Option<String> {
    catalogue_waiting_here(s).filter(|_| {
        s.runtime_commands.model_retries < MODEL_RETRY_LIMIT && !s.model_job.is_pending()
    })
}

fn retry_mount_needed(s: &State) -> Option<String> {
    retry_candidate(s).filter(|id| {
        s.runtime_commands.model_retry.as_ref().is_none_or(|(owner, _)| owner != id)
    })
}

/// Selecting a teammate is an actual composer mount. Arm the data look
/// directly on the press as well as the general layout path below.
pub(super) fn wake_model_retry_mount(s: &State, tx: &mut Tx) {
    if retry_mount_needed(s).is_some() { tx.wake_after(Duration::ZERO); }
}

/// Rune polls before handling queued input. Opening the composer can be
/// the final event in a reduced-motion window, so its first mounted frame
/// asks for one data look, only until a deadline owns it.
pub(super) fn model_retry_mount(s: &State) -> Option<El> {
    let id = retry_mount_needed(s)?;
    Some(el().key(format!("model-retry-mounted-{id}"))
        .absolute(0.0, 0.0).size(0.0, 0.0).a11y_hidden()
        .on_layout_tx(|s: &mut State, _, tx| {
            if retry_mount_needed(s).is_some() {
                tx.wake_after(Duration::ZERO);
            }
        }))
}

pub(super) fn poll_model_retries(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(id) = retry_candidate(s) else {
        s.runtime_commands.model_retry = None;
        return false;
    };
    match s.runtime_commands.model_retry.as_ref() {
        Some((held, due)) if held == &id => {
            if now < *due {
                return false;
            }
            s.runtime_commands.model_retry = None;
            s.runtime_commands.model_retries += 1;
            crate::model_request()(s, id.clone());
            s.runtime_commands.retry_request = Some(id);
            false
        }
        _ => {
            s.runtime_commands.model_retry = Some((id, now + MODEL_RETRY_DELAY.as_secs_f64()));
            tx.wake_after(MODEL_RETRY_DELAY);
            false
        }
    }
}

pub(super) fn compact_settings_possible(s: &State) -> bool {
    setting_scope(s).is_some()
}

#[cfg(any(test, feature = "tooling"))]
/// The Rust-only context-menu-compact headless scene: seed the answer that a completed preference read would deliver.
/// The demo skips polling; these paths are never read/written and must not point at a person's profile.
pub(super) fn context_dropdown_picture(s: &mut State, reading: locust_core::context_usage::Reading) {
    seed_context_choice_picture(s, reading, true);
}

#[cfg(any(test, feature = "tooling"))]
/// Seed the Auto section in its closed state for the dark and light Context scenes.
pub(super) fn context_auto_picture(s: &mut State) {
    let reading = s.ledger.as_ref().and_then(|pane| pane.snapshot.context.clone())
        .expect("the Context scene reports usage");
    seed_context_choice_picture(s, reading, false);
}

#[cfg(any(test, feature = "tooling"))]
fn seed_context_choice_picture(s: &mut State, reading: locust_core::context_usage::Reading, open: bool) {
    let fixture = std::env::temp_dir().join("locust-context-picture").join(std::process::id().to_string());
    s.data = Some(store::Store::new(fixture.join("native"), fixture.join("electron")).expect("distinct picture roots"));
    let scope = compact_scope(s).expect("a selected finished Claude conversation with the ring menu open");
    s.runtime_commands.breakdown_for = Some(scope.0.clone());
    s.runtime_commands.breakdown_tip = Some(scope.1.clone());
    s.runtime_commands.compact_for = Some(scope);
    s.runtime_commands.compact_choice = Some(CompactChoice {
        level: Level::Auto, reported_auto: Some(reading.window), reading: Some(reading),
    });
    s.runtime_commands.compact_choices_open = open;
    s.runtime_commands.compact_active = open.then_some(Level::Auto);
}

fn compact_scope(s: &State) -> Option<CompactScope> {
    if !s.runtime_commands.ring_open {
        return None;
    }
    setting_scope(s)
}

fn setting_scope(s: &State) -> Option<CompactScope> {
    if crate::pages::is(s, crate::pages::Page::Home) || turn_running(s) || s.data.is_none() {
        return None;
    }
    let snapshot = &s.ledger.as_ref()?.snapshot;
    let runtime = snapshot.turn_metas.last().map(|meta| meta.runtime.clone())
        .or_else(|| conversation_runtime(s)).filter(|r| auto_compact::supported(r))?;
    let conversation = selected_conversation(s)?.1.conversation_id.clone()?;
    (!snapshot.tip.is_empty()).then(|| (conversation, snapshot.tip.clone(), runtime))
}

fn read_compact_choice(s: &mut State) -> bool {
    let wanted = compact_scope(s);
    let commands = &mut s.runtime_commands;
    let changed = wanted != commands.compact_for;
    if changed {
        commands.compact_for = wanted.clone();
        commands.compact_choice = None;
        commands.compact_choices_open = false;
        commands.compact_active = None;
        commands.compact_error = None;
        if let (Some(store), Some((_, tip, runtime))) = (s.data.clone(), wanted) {
            commands.compact_choice_job.request((store, tip, runtime), |(store, tip, runtime)| {
                locust_core::native::auto_compact_for_menu(&store, &tip, &runtime)
            });
        } else {
            commands.compact_choice_job.cancel();
        }
    }
    if let Some(choice) = commands.compact_choice_job.take() {
        commands.compact_choice = choice;
        return true;
    }
    changed
}

/// The desk may receive an estimate this window already read. It may
/// not ask for another estimate, or give an earlier tip's answer to a
/// different conversation. Composer.tsx:1100–1106 uses the exact shown tip.
pub(super) fn held_context_for_desk(s: &State) -> Option<(&str, &str, &locust_core::claude_context::ClaudeContextBreakdown)> {
    if !crate::pages::is(s, crate::pages::Page::Conversation)
        || !s.runtime_commands.ring_open || turn_running(s)
        || conversation_runtime(s).as_deref() != Some("claude") {
        return None;
    }
    let store = s.data.as_ref()?;
    let (root,electron,folder)=s.runtime_commands.breakdown_scope.as_ref()?;
    if root != store.root() || electron != store.electron() || folder != &s.home.folder_path { return None; }
    let shown = selected_conversation(s)?.1.conversation_id.as_deref()?;
    let tip = &s.ledger.as_ref()?.snapshot.tip;
    if s.runtime_commands.breakdown_for.as_deref() != Some(shown)
        || s.runtime_commands.breakdown_tip.as_ref() != Some(tip)
        || !locust_core::ledger::safe_id(tip) {
        return None;
    }
    Some((shown, tip, s.runtime_commands.breakdown.as_ref()?))
}

#[cfg(test)]
pub(super) fn held_context_fixture(s: &mut State, conversation: &str, tip: &str,
    reading: locust_core::claude_context::ClaudeContextBreakdown) {
    s.runtime_commands.ring_open = true;
    s.runtime_commands.breakdown_for = Some(conversation.into());
    s.runtime_commands.breakdown_tip = Some(tip.into());
    s.runtime_commands.breakdown_scope = context_scope(s);
    s.runtime_commands.breakdown = Some(reading);
}

fn context_scope(s: &State) -> Option<(std::path::PathBuf,std::path::PathBuf,Option<String>)> {
    let store=s.data.as_ref()?;
    Some((store.root().to_owned(),store.electron().to_owned(),s.home.folder_path.clone()))
}

/// Composer.tsx's breakdown effect: read when the menu opens on a Claude conversation whose turn has ended, and
/// dropped whenever that stops being so; read off the window's thread, as the engine runs `/context` to answer.
fn read_breakdown(s: &mut State, running: bool) -> bool {
    let wanted = if s.runtime_commands.ring_open && !running && conversation_runtime(s).as_deref() == Some("claude") {
        selected_conversation(s).and_then(|(_, c)| c.conversation_id.clone())
    } else {
        None
    };
    let tip = wanted.as_ref().and_then(|_| s.ledger.as_ref().map(|pane| pane.snapshot.tip.clone()));
    let scope = wanted.as_ref().and_then(|_|context_scope(s));
    let mut changed = false;
    if wanted != s.runtime_commands.breakdown_for || tip != s.runtime_commands.breakdown_tip
        || scope != s.runtime_commands.breakdown_scope {
        changed = s.runtime_commands.breakdown.take().is_some();
        s.runtime_commands.breakdown_for = wanted.clone();
        s.runtime_commands.breakdown_tip = tip;
        s.runtime_commands.breakdown_scope = scope;
        match wanted {
            Some(id) => s.runtime_commands.breakdown_job.request(id, |id| locust_core::engine_api::api().read_claude_context(&id)),
            None => s.runtime_commands.breakdown_job.cancel(),
        }
    }
    if let Some(read) = s.runtime_commands.breakdown_job.take() {
        s.runtime_commands.breakdown = read;
        changed = true;
    }
    changed
}

/// The conversation's runtime: the one its last turn ran on, else the teammate's.
fn conversation_runtime(s: &State) -> Option<String> {
    selected_conversation(s).and_then(|(t, _)| t.runtime.clone())
}

fn runtime_name(runtime: &str) -> &'static str {
    crate::compare_view::runtime_display_name(runtime)
}

/// The menu rows for the conversation's runtime's own commands.
pub(super) fn menu_rows(s: &State) -> Vec<composer::SlashCommand> {
    let Some(runtime) = conversation_runtime(s) else { return Vec::new() };
    let Some(rows) = s.runtime_commands.by_runtime.get(&runtime) else { return Vec::new() };
    let rows: Vec<(String, String, String)> = rows.iter().map(|c| (c.name.clone(), c.description.clone(), c.argument_hint.clone())).collect();
    composer::runtime_slash_commands(runtime_name(&runtime), &rows)
}

/// Writing a runtime command's arguments (`/name ` and what follows): the menu stays shut so Enter sends.
pub(super) fn writing_arguments(s: &State) -> bool {
    let text = s.draft.text.trim_start();
    let Some(rest) = text.strip_prefix('/') else { return false };
    let name: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
    rest.len() > name.len() && menu_rows(s).iter().any(|c| c.name.eq_ignore_ascii_case(&name))
}

/// What Compact now offers for this conversation, or nothing (the ring then stays a ring).
pub(super) fn offer(s: &State) -> Option<(CompactOffer, &'static str)> {
    let runtime = conversation_runtime(s)?;
    let name = runtime_name(&runtime);
    // The route chip's runtime for the next message: another agent picked for this turn, else the conversation's.
    let teammate = selected_conversation(s).map(|(t, _)| t.id.clone())?;
    let next = s.picks.get(&teammate).and_then(|p| p.runtime.clone()).unwrap_or_else(|| runtime.clone());
    let offer = compact_now::compact_offer(&OfferInput {
        runtime: Some(&runtime),
        next_runtime: &next,
        runtime_name: name,
        commands: &s.runtime_commands.by_runtime,
        running: turn_running(s),
        queued: crate::composer_wiring::queue_front(s).is_some(),
        elsewhere: s.compare.composer_mode != crate::compare_view::CompareComposerMode::Direct || s.edit.editing.is_some(),
    })?;
    Some((offer, name))
}

/// Compact now: `/compact` as the conversation's next message, exactly what typing it would send, with whatever is in
/// the box kept; while a turn runs it waits in line instead.
pub(super) fn compact(s: &mut State, tx: &mut Tx) {
    let Some((offer, _)) = offer(s) else { return };
    if matches!(&offer, CompactOffer::Refused(_)) {
        return;
    }
    s.runtime_commands.ring_open = false;
    let kept = s.draft.text.clone();
    match offer {
        CompactOffer::Refused(_) => {}
        CompactOffer::AfterTurn => {
            crate::composer_wiring::enqueue_follow_up(s, "/compact".into(), Vec::new());
        }
        CompactOffer::Ready => {
            s.draft.replace_text("/compact");
            crate::send(s, tx);
            if !kept.is_empty() {
                s.draft.replace_text(kept);
            }
        }
    }
}

/// The ring's menu: what it says, and Compact now beneath (`ContextRing.tsx`).
pub(super) fn menu(s: &State, p: &Palette) -> Option<El> {
    if !s.runtime_commands.ring_open {
        return None;
    }
    let compact = offer(s);
    let l = crate::look::controls::Look::of(p);
    let reading = s.ledger.as_ref()?.snapshot.context.as_ref();
    let setting = auto_compact_section(s, &l);
    if compact.is_none() && setting.is_none() && !compact_settings_possible(s) {
        return None;
    }
    let item = compact.map(|(offer, name)| {
        if setting.is_some() && offer == CompactOffer::Ready {
            compact_session_action(&l)
        } else {
            compact_action(&l, offer, name)
        }
    });
    let mut head = col().key("context-menu-head").w_full().px(l.t.px("space-5")).py(l.t.px("space-4")).gap(2.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(text(reading.map_or_else(|| "Context usage unavailable".to_owned(), |reading| reading.sentence())).key("context-menu-reading")
            .font(l.ty.control.lh(l.t.px("text-control") * type_::LEADING).features("'tnum' 1"))
            .color(l.c("text-primary")).wrap());
    // ContextRing.tsx:117: cost and reading share a heading, when there is a reported cost.
    if let Some(total) = s.ledger.as_ref().and_then(|pane| locust_core::benchmark::cost_total(&[pane.snapshot.cost.clone()])) {
        head = head.child(text(format!("This conversation: {}", total.line)).key("context-menu-cost")
            .font(type_::BODY.features("'tnum' 1")).color(l.c("text-muted")).wrap());
    }
    // The later .lc-menu--right rule at shell.css:18270–18275 wins over the earlier 300px declaration.
    let max_h = rune::memo::layout_with("app-window", |r| (r[3] * 0.6).min(420.0)).unwrap_or(420.0);
    let mut menu = col().key("context-ring-menu").w(268.0).max_h(max_h)
        .radius(crate::look::shape::RUNTIME_COMMANDS_UI_MENU_CONTEXT_RING_MENU).clip_rounded(crate::look::shape::RUNTIME_COMMANDS_UI_MENU_CONTEXT_RING_MENU).fill(l.c("bg-raised-2"))
        .border(1.0, l.c("border-strong")).border_layout()
        .role("menu").label("Context")
        .child(col().w_full().shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
            .child(head)
            .children(crate::context_ring::breakdown(s, &l))
            .children(setting)
            .children(item));
    for shadow in l.t.shadows("shadow-menu") {
        menu = menu.box_shadow(shadow);
    }
    Some(crate::window_glass::frosted_surface(s, p.dark, menu))
}

fn compact_action(l: &crate::look::controls::Look, offer: CompactOffer, name: &str) -> El {
    let refused = matches!(offer, CompactOffer::Refused(_));
    // ContextRing.tsx:114–143 and shell.css:13402–13453. The icon sits 2px down,
    // alongside the action name; the muted consequence stays legible when disabled.
    let item_name = compact_now::item_name(&offer);
    let mut item = row().key("compact-now").w_full().px(12.0).py(10.0).gap(l.t.px("space-4"))
        .role("menuitem").label(item_name).disabled(refused).focusable(!refused)
        .child(crate::look::controls::glyph(l, &crate::look::icons::COLLAPSE, 14.0, Some(l.c("text-secondary")))
            .key("compact-icon").mt(2.0).a11y_hidden())
        .child(col().grow(1.0).shrink().min_w(0.0).gap(2.0)
            .child(text(item_name).key("compact-name").font(l.ty.control.lh(l.t.px("text-control") * type_::LEADING))
                .color(if refused { l.c("text-muted") } else { l.c("text-primary") }).wrap())
            .child(text(compact_now::item_detail(&offer, name)).key("compact-detail")
                .font(type_::BODY.lh(l.t.px("text-description") * 1.4)).color(l.c("text-muted")).wrap()));
    if !refused {
        item = item.hover(l.c("hover-surface-strong")).on_press_tx(compact);
    }
    item
}

fn compact_session_action(l: &crate::look::controls::Look) -> El {
    // Match the breakdown inset and hairline (shell.css:25117); use the control radius
    // and the quiet text and hover colors from tokens.css:220, 245, 559–563, 569, 684.
    row().w_full().justify_end().px(l.t.px("space-5")).py(l.t.px("space-3"))
        .child(row().key("compact-now").role("menuitem").label("Compact session").focusable(true)
            .px(l.t.px("space-3")).py(l.t.px("space-2")).radius(l.t.px("radius-control"))
            .border(1.0, l.c("border-control")).border_layout().hover(l.c("hover-surface"))
            .child(text("Compact session").key("compact-name").font(type_::BODY).color(l.c("text-secondary")))
            .on_press_tx(compact))
}

fn token_words(n: u64) -> String {
    locust_core::claude_context::context_tokens(n).to_ascii_uppercase()
}

fn choice_words(level: Level, reported_auto: Option<u64>) -> String {
    match level {
        Level::Auto => reported_auto.map_or_else(|| "Auto".to_owned(), |n| format!("Auto ({})", token_words(n))),
        Level::Tokens(n) => token_words(n),
    }
}

fn context_counts(s: &State, scope: &CompactScope) -> (Option<u64>, Option<u64>) {
    if scope.2 == "claude" && s.runtime_commands.breakdown_for.as_ref() == Some(&scope.0)
        && s.runtime_commands.breakdown_tip.as_ref() == Some(&scope.1)
        && let Some(reading) = &s.runtime_commands.breakdown
    {
        return (Some(reading.used), Some(reading.window));
    }
    let reading = s.runtime_commands.compact_choice.as_ref().and_then(|choice| choice.reading.as_ref());
    (reading.map(|r| r.used), reading.map(|r| r.window))
}

fn save_compact_choice(s: &mut State, scope: &CompactScope, level: Level) {
    if compact_scope(s).as_ref() != Some(scope) || s.runtime_commands.compact_for.as_ref() != Some(scope)
        || !s.runtime_commands.compact_choices_open
    {
        return;
    }
    let window = context_counts(s, scope).1;
    let (conversation, tip, runtime) = scope;
    s.runtime_commands.compact_choices_open = false;
    match locust_core::engine_api::api().choose_auto_compact(conversation, tip, runtime, window, level) {
        Ok(()) => {
            if let Some(choice) = &mut s.runtime_commands.compact_choice { choice.level = level; }
            s.runtime_commands.compact_error = None;
        }
        Err(error) => s.runtime_commands.compact_error = Some(error),
    }
}

fn choice_key(s: &mut State, scope: &CompactScope, event: &KeyEvent) -> bool {
    use crate::look::select_keys::{SelectKeyInput, apply_select_key, dom_key};
    if compact_scope(s).as_ref() != Some(scope) || s.runtime_commands.compact_for.as_ref() != Some(scope) {
        return false;
    }
    let Some(key) = dom_key(&event.key) else { return false };
    let Some(choice) = s.runtime_commands.compact_choice.as_ref() else { return false };
    let levels: Vec<_> = auto_compact::levels(context_counts(s, scope).1).collect();
    let labels: Vec<_> = levels.iter().map(|&level| choice_words(level, choice.reported_auto)).collect();
    let labels: Vec<_> = labels.iter().map(String::as_str).collect();
    let enabled: Vec<_> = (0..levels.len() as i64).collect();
    let index = |level| levels.iter().position(|&item| Some(item) == level).map_or(-1, |i| i as i64);
    let outcome = apply_select_key(&SelectKeyInput {
        open: s.runtime_commands.compact_choices_open, active: index(s.runtime_commands.compact_active),
        selected: index(Some(choice.level)), enabled: &enabled, labels: &labels, key: &key,
        alt: event.mods.alt, ctrl: event.mods.ctrl, meta: event.mods.cmd, query: "", query_live: false,
    });
    let active = usize::try_from(outcome.active).ok().and_then(|i| levels.get(i).copied());
    if outcome.choose && let Some(level) = active {
        save_compact_choice(s, scope, level);
    } else {
        s.runtime_commands.compact_choices_open = outcome.open;
        s.runtime_commands.compact_active = active;
    }
    outcome.prevent
}

/// The new section uses the context breakdown's inset and divider, not a separate surface.
fn auto_compact_section(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    let scope = compact_scope(s)?;
    if s.runtime_commands.compact_for.as_ref() != Some(&scope) {
        return None;
    }
    let choice = s.runtime_commands.compact_choice.as_ref()?;
    let (picked, reported_auto) = (choice.level, choice.reported_auto);
    let (used, window) = context_counts(s, &scope);
    let open = s.runtime_commands.compact_choices_open;
    let label = "Auto-compact at";
    let select_scope = scope.clone();
    let key_scope = scope.clone();
    let mut section = col().key("auto-compact-section").w_full().gap(l.t.px("space-3"))
        .px(l.t.px("space-5")).py(l.t.px("space-3"))
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-control")).border_layout()
        .child(row().w_full().justify_between().center_y().gap(l.t.px("space-3"))
            .child(text(label).font(type_::BODY).color(l.c("text-muted")))
            .child(crate::settings_panel::components::select_face(
                l, "auto-compact-select", label, &choice_words(picked, reported_auto), open, false, 120.0,
            ).hover(l.c("hover-surface"))
                .on_press(move |s: &mut State| {
                    if compact_scope(s).as_ref() == Some(&select_scope)
                        && s.runtime_commands.compact_for.as_ref() == Some(&select_scope)
                    {
                        s.runtime_commands.compact_choices_open = !s.runtime_commands.compact_choices_open;
                        s.runtime_commands.compact_active = Some(picked);
                    }
                })
                .on_key(move |s: &mut State, key, _| choice_key(s, &key_scope, key)))
        );
    if open {
        let mut list = col().role("listbox").label(label).w_full();
        for (i, level) in auto_compact::levels(window).enumerate() {
            let checked = level == picked;
            let words = choice_words(level, reported_auto);
            let scope = scope.clone();
            let mut option = row().key(format!("auto-compact-option-{i}")).role("option")
                .label(words.clone()).checked(checked).focusable(true).w_full()
                .center_y().gap(l.t.px("space-3")).px(l.t.px("space-3")).py(l.t.px("space-2"))
                .hover(l.c("hover-surface-strong"))
                .child(text(words).font(l.ty.control).color(l.c("text-secondary")).grow(1.0).a11y_hidden());
            if s.runtime_commands.compact_active == Some(level) {
                option = option.fill(l.c("hover-surface-strong"));
            }
            if level == Level::Auto {
                option = option.child(text("Recommended").key("auto-compact-recommended").font(type_::BODY).color(l.c("text-muted"))
                    .px(l.t.px("space-2")).radius(crate::look::shape::RUNTIME_COMMANDS_UI_AUTO_COMPACT_SECTION_AUTO_COMPACT_RECOMMENDED).fill(l.c("hover-surface")));
            }
            if checked {
                option = option.child(crate::look::controls::glyph(l, &crate::look::icons::CHECK, 13.0,
                    Some(l.c("text-secondary"))).a11y_hidden());
            }
            list = list.child(option.on_press(move |s: &mut State| save_compact_choice(s, &scope, level)));
        }
        section = section.child(list);
    }
    section = section.child(text(match scope.2.as_str() {
        "claude" => "Lower uses less of your limit. Claude summarizes older messages sooner.",
        _ => "Lower uses less of your limit. Codex summarizes older messages sooner.",
    }).key("auto-compact-note").font(type_::BODY).color(l.c("text-muted")).wrap());
    if let Some((threshold, used)) = picked.threshold(reported_auto)
        .filter(|limit| window.is_none_or(|window| *limit <= window)).zip(used)
    {
        section = section.child(row().w_full().justify_end()
            .child(text(format!("{} until auto-compact", token_words(threshold.saturating_sub(used))))
                .key("auto-compact-until").font(type_::BODY.features("'tnum' 1")).color(l.c("text-secondary"))));
    }
    if let Some(error) = &s.runtime_commands.compact_error {
        section = section.child(text(error.clone()).role("alert").font(type_::BODY).color(l.c("red")).wrap());
    }
    Some(section)
}

#[cfg(test)]
#[path = "auto_compact_menu_tests.rs"]
mod auto_compact_tests;

#[cfg(test)]
#[path = "context_menu_geometry_tests.rs"]
mod context_menu_geometry_tests;

#[cfg(test)]
#[path = "runtime_commands_ui_context_tests.rs"]
mod context_tests;

#[cfg(test)]
#[path = "claude_models_read_again_tests.rs"]
mod claude_models_read_again_tests;
