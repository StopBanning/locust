//! Home Scout surface (`ScoutCards.tsx`, `ScoutWatching`, `ScoutLooked`, `ScoutInvite`).
//!
//! Draws Scout's noticed cards, watching status, team-card look line + Look now eye button,
//! and the Meet Scout invite card/dialog. All disk reads and writes run through `ScoutHost`
//! off the UI thread via `Latest` jobs; `view` functions read only `&State`.

use super::*;
use crate::look::controls::{self, Look, Tone};
use crate::look::icons;
use locust_core::attention;
use locust_core::connectors_off::free_models_best_first;
use locust_core::scout::host::ScoutHost;
use locust_core::scout::types::{
    ScoutCard, ScoutChange, ScoutDraft, ScoutFix, ScoutOpen, ScoutOutcome, ScoutState, ScoutTone,
    ScoutUrgency,
};
#[cfg(test)]
use locust_core::scout::types::ScoutSettings;
use locust_core::scout::view::{
    self, SCOUT_INVITE_LEDE, SCOUT_INVITE_NAME, SCOUT_INVITE_ROLE, SCOUT_INVITE_ROUTE,
    SCOUT_INVITE_TITLE, SCOUT_NOT_NOW_LABEL, SCOUT_SAW_PAGE, SCOUT_SHOWN_CARDS,
};
use locust_core::scout::{ScoutLogSnapshot, ScoutRoute, TurnOnOutcome};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

#[path = "noticed_rows.rs"]
mod noticed_rows;

#[derive(Clone, Debug)]
pub(super) enum ActionOutcome {
    State(ScoutState),
    SettingFailed,
    TurnedOn {
        outcome: TurnOnOutcome,
        roster: Option<Vec<Teammate>>,
    },
    PostEdited {
        card_id: String,
        revision: u64,
        result: Result<ScoutState, String>,
    },
    Posted {
        card_id: String,
        result: Result<ScoutState, String>,
    },
}

/// Look's receipt is independent of card actions, and only its own
/// completion releases the Look and settings controls.
struct LookReceipt {
    owner: Option<Arc<ScoutHost>>,
    began_at_seq: u64,
    previous_notes: String,
    result: Result<ScoutState, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FixAction { Apply, Skip, Again }

pub(super) struct Panel {
    pub host: Option<Arc<ScoutHost>>,
    pub host_root: Option<PathBuf>,
    pub started: bool,
    pub state: Option<ScoutState>,
    pub state_seq: u64,
    change_waker:Option<rune::Waker>,
    /// Optional fixed timestamp for deterministic rendering in unit tests.
    pub now_ms: Option<i64>,
    // ScoutWatching/ScoutLooked own a minute clock only while mounted on Home.
    pub(super) watch_drawn: std::cell::Cell<u8>,
    watch_visible: u8,
    watch_ms: Option<i64>,
    watch_due: Option<f64>,
    pub looking: bool,
    pub show_all: bool,
    pub focus_card_id: Option<String>,
    /// Per-window dismissal of the Home "Meet Scout" invite (`App.tsx:301`).
    pub not_now: bool,
    pub invite_open: bool,
    pub invite_busy: bool,
    pub invite_message: Option<String>,
    /// Settings > "What Scout saw": stays `None` until the person presses Show.
    pub log: Option<Result<ScoutLogSnapshot, String>>,
    pub log_loading: bool,
    pub log_open: bool,
    pub log_aside_only: bool,
    pub log_shown: usize,
    pub goal_draft: Option<TextEdit>,
    pub goal_resize: TextEdit,
    pub notes_resize: TextEdit,
    pub goal_pending: Option<String>,
    pub notes_draft: Option<TextEdit>,
    /// The saved notes as they were when this draft was begun.
    pub notes_opened: Option<String>,
    pub notes_pending: Option<String>,
    #[cfg(test)]
    pub(super) notes_work_for_test: Option<Arc<dyn Fn(String) -> ScoutState + Send + Sync>>,
    #[cfg(test)]
    pub(super) look_work_for_test: Option<Arc<dyn Fn() -> ScoutState + Send + Sync>>,
    #[cfg(test)]
    post_edit_work_for_test: Option<Arc<dyn Fn(String, String) -> Result<ScoutState, String> + Send + Sync>>,
    pub post_edits: HashMap<String, TextEdit>,
    post_edit_revisions: HashMap<String, u64>,
    post_edit_clock: u64,
    pub post_busy: HashSet<String>,
    // FixLine in Electron keeps an independent busy interval per card.
    fix_jobs: HashMap<String, Latest<Result<(),String>>>,
    fix_errors: HashMap<String,String>,
    #[cfg(test)]
    fix_work_for_test: Option<Arc<dyn Fn(FixAction, String) + Send + Sync>>,
    pub post_errors: HashMap<String, String>,
    pub pending_send_card_id: Option<String>,
    pub composer_card: Option<(String, String, Option<String>)>,
    pub in_flight_comment_card: Option<(String, String, Option<String>)>,
    pub setting_busy: bool,
    pub setting_message: Option<String>,
    pub state_job: Latest<Result<ScoutState,String>>,
    pub action_job: Latest<ActionOutcome>,
    look_job: Option<Latest<LookReceipt>>,
    pub log_job: Latest<Result<ScoutLogSnapshot, String>>,
    pub opencode_job: Latest<Vec<engine::Models>>,
    pub opencode_requested: bool,
}

fn scout_textarea_resize() -> TextEdit {
    let mut edit = TextEdit::default();
    edit.begin_textarea_resize();
    edit
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            host: None,
            host_root: None,
            started: false,
            state: None,
            state_seq: 0,
            change_waker:None,
            now_ms: None,
            watch_drawn: std::cell::Cell::new(0),
            watch_visible: 0,
            watch_ms: None,
            watch_due: None,
            looking: false,
            show_all: false,
            focus_card_id: None,
            not_now: false,
            invite_open: false,
            invite_busy: false,
            invite_message: None,
            log: None,
            log_loading: false,
            log_open: false,
            log_aside_only: false,
            log_shown: SCOUT_SAW_PAGE,
            goal_draft: None,
            goal_resize: scout_textarea_resize(),
            notes_resize: scout_textarea_resize(),
            goal_pending: None,
            notes_draft: None,
            notes_opened: None,
            notes_pending: None,
            #[cfg(test)]
            notes_work_for_test: None,
            #[cfg(test)]
            look_work_for_test: None,
            #[cfg(test)]
            post_edit_work_for_test: None,
            post_edits: HashMap::new(),
            post_edit_revisions: HashMap::new(),
            post_edit_clock: 0,
            post_busy: HashSet::new(),
            fix_jobs: HashMap::new(),
            fix_errors: HashMap::new(),
            #[cfg(test)]
            fix_work_for_test: None,
            post_errors: HashMap::new(),
            pending_send_card_id: None,
            composer_card: None,
            in_flight_comment_card: None,
            setting_busy: false,
            setting_message: None,
            state_job: Latest::default(),
            action_job: Latest::default(),
            look_job: None,
            log_job: Latest::default(),
            opencode_job: Latest::default(),
            opencode_requested: false,
        }
    }
}

pub(super) fn setup_wakers(s: &mut State, waker: &rune::Waker) {
    s.scout.change_waker=Some(waker.clone());
    if let Some(host)=&s.scout.host{host.deps.set_change_waker(waker.clone());}
    s.scout.state_job.set_waker(waker.clone());
    s.scout.action_job.set_waker(waker.clone());
    if let Some(look) = &s.scout.look_job { look.set_waker(waker.clone()); }
    for work in s.scout.fix_jobs.values() {
        work.set_waker(waker.clone());
    }
    s.scout.log_job.set_waker(waker.clone());
    s.scout.opencode_job.set_waker(waker.clone());
}

pub(super) fn effective_now_ms(s: &State) -> i64 {
    s.scout
        .now_ms
        .unwrap_or_else(|| chrono::Utc::now().timestamp_millis())
}

fn watch_now_ms(s: &State) -> i64 {
    s.scout.now_ms.or(s.scout.watch_ms).unwrap_or_else(|| effective_now_ms(s))
}

/// ScoutCards.tsx:210–218,239–246: only the two last-look receipts
/// own this interval. The main view clears the drawn mark before rebuilding
/// and the actual timed text sets it, not a guessed team/status condition.
pub(super) const WATCH_TEAM: u8 = 1;
const WATCH_INBOX: u8 = 2;
pub(super) fn timed_watch(s: &State, owner: u8, words: El) -> El {
    let has_time = s.scout.state.as_ref().and_then(|state| state.last_look_at.as_deref())
        .is_some_and(|at| chrono::DateTime::parse_from_rfc3339(at).is_ok());
    if s.scout.now_ms.is_some() || !has_time {
        return words;
    }
    s.scout.watch_drawn.set(s.scout.watch_drawn.get() | owner);
    words.on_intersection(move |s: &mut State, on, tx| {
        let before = s.scout.watch_visible & s.scout.watch_drawn.get() != 0;
        if on { s.scout.watch_visible |= owner; } else { s.scout.watch_visible &= !owner; }
        let after = s.scout.watch_visible & s.scout.watch_drawn.get() != 0;
        if before != after && tx.shown() {
            // Start or retire the one shared minute deadline. The other
            // receipt entering/leaving cannot start a parallel clock.
            tx.wake_after(std::time::Duration::ZERO);
        }
        tx.live_only();
    })
}

/// The mounted receipt reads the wall clock once per minute. A left or
/// hidden Home, or a receipt replaced by a live step, never rearms it.
pub(super) fn poll_watch(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    const WATCH_EVERY: f64 = 60.0;
    if !crate::pages::is(s, crate::pages::Page::Home) || !tx.shown()
        || s.scout.watch_drawn.get() & s.scout.watch_visible == 0 || s.scout.now_ms.is_some()
    {
        s.scout.watch_due = None;
        // Keep the last sampled minute under a modal or off-screen. Re-entry
        // asks once and replaces it; an unrelated redraw cannot advance it.
        return false;
    }
    let next = match s.scout.watch_due {
        Some(due) if now < due - 1e-6 => return false,
        Some(due) => due + (1.0 + ((now - due) / WATCH_EVERY).max(0.0).floor()) * WATCH_EVERY,
        None => now + WATCH_EVERY,
    };
    let sampled = (crate::label_wall_seconds(now) * 1000.0).round() as i64;
    let changed = s.scout.watch_ms.replace(sampled) != Some(sampled);
    s.scout.watch_due = Some(next);
    tx.wake_after(std::time::Duration::from_secs_f64((next - now).max(0.0)));
    changed
}

fn workspace_folder(s: &State) -> Option<PathBuf> {
    s.home
        .folder_path
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
}

pub(super) fn ensure_host(s: &mut State) -> Option<Arc<ScoutHost>> {
    let store = s.data.clone()?;
    if s.scout.host.as_ref().is_some_and(|host|host.matches_store(&store)) {
        if let Some(host) = &s.scout.host {
            let folder = workspace_folder(s);
            if host.deps.workspace_folder_override() != folder {
                host.deps.set_folder(folder);
            }
        }
        return s.scout.host.clone();
    }
    let host = Arc::new(ScoutHost::start(store.clone()));
    if let Some(waker)=s.scout.change_waker.clone(){host.deps.set_change_waker(waker);}
    host.deps.set_folder(workspace_folder(s));
    s.scout.host = Some(host.clone());
    s.scout.host_root = Some(store.root().to_path_buf());
    s.scout.state_seq = 0;
    s.scout.state=None;
    s.scout.started = false;
    let load_host = host.clone();
    s.scout.state_job.request((), move |()| load_host.scout.state_checked());
    Some(host)
}

pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    if s.data.is_some()
        && s.data.as_ref().is_some_and(|store|s.scout.host.as_ref().is_none_or(|host|!host.matches_store(store)))
    {
        let _ = ensure_host(s);
    }
    if let Some(host) = &s.scout.host {
        let folder = workspace_folder(s);
        if host.deps.workspace_folder_override() != folder {
            host.deps.set_folder(folder);
        }
    }

    #[cfg(not(test))]
    if s.engine == Some(Kind::Native)
        && !s.scout.started
        && let Some(host) = s.scout.host.clone()
    {
        s.scout.started = true;
        std::thread::spawn(move || {let _=host.scout.start_checked(15_000);});
    }

    if !s.demo
        && s.engine == Some(Kind::Native)
        && (crate::pages::is(s, crate::pages::Page::Home) || crate::pages::is(s, crate::pages::Page::Settings))
        && !s.scout.opencode_requested
        && default_scout_route(s).is_none()
    {
        s.scout.opencode_requested = true;
        s.scout.opencode_job.request((), |()| {
            locust_core::door::list_models_here(None)
                .and_then(|text| engine::parse_models(&text))
                .unwrap_or_default()
        });
    }

    if let Some(models) = s.scout.opencode_job.take() {
        let opencode: Vec<engine::Models> = models
            .into_iter()
            .filter(|m| m.runtime == "opencode")
            .collect();
        if !opencode.is_empty() {
            s.models.insert("opencode".into(), opencode);
            changed = true;
        }
    }

    if let Some(st) = s.scout.state_job.take() {
        match st{
            Ok(st)=>s.scout.state=Some(st),
            Err(why)=>s.scout.setting_message=Some(why),
        }
        changed = true;
    }

    if let Some(outcome) = s.scout.action_job.take() {
        changed = true;
        match outcome {
            ActionOutcome::SettingFailed => {
                s.scout.setting_busy = s.scout.looking;
                s.scout.setting_message = Some(SCOUT_SETTING_FAILED.to_owned());
                if let Some(pending) = s.scout.goal_pending.take() {
                    s.scout.goal_draft.get_or_insert_with(|| TextEdit::new(&pending));
                }
                if let Some(pending)=s.scout.notes_pending.take(){
                    s.scout.notes_draft.get_or_insert_with(||TextEdit::new(&pending));
                }
            }
            ActionOutcome::State(st) => {
                s.scout.setting_busy = s.scout.looking;
                if let Some(pending) = s.scout.goal_pending.take() {
                    if s.scout
                        .goal_draft
                        .as_ref()
                        .is_some_and(|e| e.text == pending)
                    {
                        s.scout.goal_draft = None;
                    }
                }
                if let Some(pending) = s.scout.notes_pending.take() {
                    if s.scout
                        .notes_draft
                        .as_ref()
                        .is_some_and(|e| e.text == pending)
                    {
                        s.scout.notes_draft = None;
                    }
                }
                s.scout.state = Some(st);
            }
            ActionOutcome::TurnedOn { outcome, roster } => {
                s.scout.setting_busy = s.scout.looking;
                s.scout.invite_busy = false;
                match outcome {
                    TurnOnOutcome::Ok(st) => {
                        s.scout.invite_open = false;
                        s.scout.invite_message = None;
                        s.scout.setting_message = None;
                        s.scout.state = Some(st);
                        if let Some(team) = roster {
                            super::apply_team(s, team);
                        }
                    }
                    TurnOnOutcome::Refused(why) => {
                        s.scout.invite_message = Some(why.clone());
                        s.scout.setting_message = Some(why);
                    }
                }
            }
            ActionOutcome::PostEdited { card_id, revision, result } => {
                match result {
                    Ok(st) => {
                        if s.scout.post_edit_revisions.get(&card_id) == Some(&revision) {
                            s.scout.post_edits.remove(&card_id);
                            s.scout.post_edit_revisions.remove(&card_id);
                        }
                        s.scout.post_errors.remove(&card_id);
                        s.scout.state = Some(st);
                    }
                    Err(why) => {
                        s.scout.post_errors.insert(card_id, why);
                    }
                }
            }
            ActionOutcome::Posted { card_id, result } => {
                s.scout.post_busy.remove(&card_id);
                match result {
                    Ok(st) => {
                        s.scout.post_edits.remove(&card_id);
                        s.scout.post_edit_revisions.remove(&card_id);
                        s.scout.post_errors.remove(&card_id);
                        s.scout.state = Some(st);
                    }
                    Err(why) => {
                        s.scout.post_errors.insert(card_id, why);
                    }
                }
            }
        }
    }

    if let Some(receipt) = s.scout.look_job.as_ref().and_then(|job| job.take()) {
        s.scout.look_job = None;
        s.scout.looking = false;
        s.scout.setting_busy = false;
        changed = true;
        let owner_still_here = match (&receipt.owner, &s.scout.host) {
            (Some(old), Some(current)) => Arc::ptr_eq(old, current),
            (None, None) => true,
            _ => false,
        };
        if owner_still_here {
            match receipt.result {
                Ok(st) => {
                    // A clean caret draft follows the latest saved notes;
                    // a locally edited draft is retained as before.
                    if s.scout.notes_draft.as_ref().is_some_and(|draft| draft.text == receipt.previous_notes) {
                        s.scout.notes_draft = None;
                    }
                    // A dismiss (or another published change) may already
                    // be newer than the look's returned snapshot. Never draw
                    // that older snapshot over the owner's newer publication.
                    if receipt.owner.as_ref().is_some_and(|owner| owner.deps.state_seq() != receipt.began_at_seq) {
                        if let Some(latest) = receipt.owner.and_then(|owner| owner.deps.latest_state()) {
                            s.scout.state = Some(latest);
                        }
                    } else {
                        s.scout.state = Some(st);
                    }
                }
                Err(_) => s.scout.setting_message = Some(SCOUT_SETTING_FAILED.to_owned()),
            }
        }
    }

    // The host publishes its current state via state_seq. A completed fix only releases
    // its own controls; do not overwrite a newer state with its old answer.
    let held=s.scout.fix_jobs.len();
    for (id,work) in &mut s.scout.fix_jobs{
        if let Some(result)=work.take(){
            match result{Ok(())=>{s.scout.fix_errors.remove(id);},Err(why)=>{s.scout.fix_errors.insert(id.clone(),why);}}
        }
    }
    s.scout.fix_jobs.retain(|_,work|work.is_pending());
    changed|=held!=s.scout.fix_jobs.len();

    if let Some(res) = s.scout.log_job.take() {
        s.scout.log_loading = false;
        s.scout.log = Some(res);
        changed = true;
    }

    if let Some(host) = &s.scout.host {
        let seq = host.deps.state_seq();
        if seq != s.scout.state_seq {
            s.scout.state_seq = seq;
            if let Some(latest) = host.deps.latest_state() {
                s.scout.state = Some(latest);
                changed = true;
            }
        }
        let notices = host.deps.drain_notifications();
        if !notices.is_empty()
            && attention::should_notify(s.window_focused, crate::notify::supported())
        {
            for card in notices {
                let mission = match &card.fact.open {
                    Some(ScoutOpen::Conversation { mission_id, .. }) => Some(mission_id.as_str()),
                    _ => None,
                };
                crate::notify::show(
                    &card.fact.said,
                    card.fact.detail.as_deref().unwrap_or(""),
                    mission,
                );
            }
        }
    }

    changed
}

#[cfg(test)]
thread_local! { static SCOUT_CANDIDATES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// Best OpenCode free model available in `s.models` (`connectors_off::free_models_best_first`).
pub(super) fn default_scout_route(s: &State) -> Option<(ScoutRoute, String)> {
    s.models.scout_route()
}

/// "Space Bunny Free through OpenCode" (App.tsx:7901-7905 `scoutModelWords`): the model's name as the team card says it
/// (`homeRouteOf`), its agent, and ", free" when the id ends in free and the name does not say it. The invite
/// (App.tsx:10101) and Settings (App.tsx:9765) both say these words.
pub(super) fn scout_model_words(runtime: &str, model: &str, catalog: &[engine::Model]) -> String {
    let name = crate::home_panel::home_route_of(runtime, model, None, catalog).model;
    let id = model.to_ascii_lowercase();
    let costs_nothing = id == "free" || id.ends_with("-free") || id.ends_with("/free");
    let says_free = name.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').any(|word| word.eq_ignore_ascii_case("free"));
    let free = if costs_nothing && !says_free { ", free" } else { "" };
    if runtime == "opencode" { format!("{name} through OpenCode{free}") } else { format!("{name}{free}") }
}

pub(super) fn compute_scout_route<'a>(groups: impl Iterator<Item = &'a engine::Models>) -> Option<(ScoutRoute, String)> {
    let mut candidates = Vec::new();
    for group in groups.filter(|group| group.runtime == "opencode") {
        #[cfg(test)]
        SCOUT_CANDIDATES.with(|n| n.set(n.get() + group.models.len()));
        candidates.extend(group.models.iter().cloned());
    }
    let best = free_models_best_first(&candidates).into_iter().next()?;
    let label = scout_model_words("opencode", &best.id, &candidates);
    Some((
        ScoutRoute {
            runtime: "opencode".into(),
            model: best.id.clone(),
            account: None,
        },
        label,
    ))
}

pub(super) fn request_refresh_state(s: &mut State) {
    if let Some(host) = ensure_host(s) {
        s.scout.state_job.request((), move |()| host.scout.state_checked());
    }
}

pub(super) fn look_now(s: &mut State) {
    // ScoutSetting.tsx:194–201,246,273: Look now goes through the
    // same busy interval as every setting. Card actions have independent
    // receipts and cannot release the controls while the look is still held.
    if s.scout.looking || s.scout.setting_busy {
        return;
    }
    #[cfg(test)]
    let fake = s.scout.look_work_for_test.clone();
    #[cfg(not(test))]
    let fake: Option<Arc<dyn Fn() -> ScoutState + Send + Sync>> = None;
    let work: Box<dyn FnOnce() -> Result<ScoutState,String> + Send> = if let Some(work) = fake {
        Box::new(move || Ok(work()))
    } else {
        let Some(host) = ensure_host(s) else { return };
        Box::new(move || host.scout.look_checked())
    };
    s.scout.looking = true;
    s.scout.setting_busy = true;
    s.scout.setting_message = None;
    let owner = s.scout.host.clone();
    let began_at_seq = owner.as_ref().map_or(0, |owner| owner.deps.state_seq());
    let previous_notes = s.scout.state.as_ref().map(|old| old.notes.join("\n")).unwrap_or_default();
    let job = s.scout.action_job.sibling::<LookReceipt>();
    job.request((), move |()| {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work()))
            .unwrap_or_else(|_| Err(SCOUT_SETTING_FAILED.to_owned()));
        LookReceipt { owner, began_at_seq, previous_notes, result }
    });
    s.scout.look_job = Some(job);
}

pub(super) fn turn_on_scout(s: &mut State, from_invite: bool) {
    if s.scout.invite_busy || s.scout.setting_busy {
        return;
    }
    let mut route = default_scout_route(s).map(|(r, _)| r);
    let can_lookup_models = !s.demo && s.engine == Some(Kind::Native);
    let Some(host) = ensure_host(s) else {
        let msg = "Native data folder could not be read.".to_owned();
        if from_invite {
            s.scout.invite_message = Some(msg);
        } else {
            s.scout.setting_message = Some(msg);
        }
        return;
    };
    if from_invite {
        s.scout.invite_busy = true;
        s.scout.invite_message = None;
    } else {
        s.scout.setting_busy = true;
        s.scout.setting_message = None;
    }
    let store = s.data.clone();
    s.scout.action_job.request((), move |()| {
        if let Err(why)=host.scout.state_checked(){
            return ActionOutcome::TurnedOn{outcome:TurnOnOutcome::Refused(why),roster:None};
        }
        if route.is_none() && can_lookup_models {
            if let Ok(parsed) =
                locust_core::door::list_models_here(None).and_then(|t| engine::parse_models(&t))
            {
                let opencode: Vec<engine::Model> = parsed
                    .into_iter()
                    .filter(|m| m.runtime == "opencode")
                    .flat_map(|m| m.models)
                    .collect();
                if let Some(best) = free_models_best_first(&opencode).into_iter().next() {
                    route = Some(ScoutRoute {
                        runtime: "opencode".into(),
                        model: best.id.clone(),
                        account: None,
                    });
                }
            }
        }
        let outcome = host.scout.turn_on(route.as_ref());
        let roster = if matches!(outcome, TurnOnOutcome::Ok(_)) {
            store
                .as_ref()
                .and_then(|st| native::roster_in(st).ok())
        } else {
            None
        };
        ActionOutcome::TurnedOn { outcome, roster }
    });
}

const SCOUT_SETTING_FAILED: &str = "Scout’s setting was not changed. Try again.";

pub(super) fn apply_change(s: &mut State, change: ScoutChange) {
    if s.scout.setting_busy { return; }
    let Some(host) = ensure_host(s) else {
        s.scout.setting_message = Some(SCOUT_SETTING_FAILED.to_owned());
        return;
    };
    s.scout.setting_busy = true;
    s.scout.setting_message = None;
    s.scout
        .action_job
        .request((), move |()| match host.scout.set_from_settings(&change) {
            Ok(state) => ActionOutcome::State(state),
            Err(_) => ActionOutcome::SettingFailed,
        });
}

pub(super) fn save_notes(s: &mut State, text: String) {
    #[cfg(test)]
    if let Some(work) = s.scout.notes_work_for_test.clone() {
        s.scout.setting_busy = true;
        s.scout.setting_message = None;
        s.scout.action_job.request(text, move |text| ActionOutcome::State(work(text)));
        return;
    }
    let Some(host) = ensure_host(s) else { return };
    s.scout.setting_busy = true;
    s.scout.setting_message = None;
    let opened = s.scout.notes_opened.clone();
    s.scout.action_job.request((), move |()| {
        match host.scout.save_edited_notes(&text, opened.as_deref()){
            Ok(state)=>ActionOutcome::State(state),Err(_)=>ActionOutcome::SettingFailed,
        }
    });
}

pub(super) fn load_log(s: &mut State) {
    let Some(host) = ensure_host(s) else {
        s.scout.log = Some(Err("Native data folder could not be read.".into()));
        return;
    };
    s.scout.log_loading = true;
    s.scout
        .log_job
        .request((), move |()| host.scout.log_checked());
}

pub(super) fn dismiss_card(s: &mut State, card_id: String, how: Option<ScoutOutcome>) {
    dismiss_cards(s, vec![card_id], how);
}

/// Dismiss several notices in one go (a row that folded repeats dismisses all of them): one job, so the last answer
/// is the state, not whichever job finished last.
pub(super) fn dismiss_cards(s: &mut State, card_ids: Vec<String>, how: Option<ScoutOutcome>) {
    for card_id in &card_ids {
        s.scout.post_edits.remove(card_id);
        s.scout.post_edit_revisions.remove(card_id);
        s.scout.post_busy.remove(card_id);
        s.scout.post_errors.remove(card_id);
        if s.scout
            .composer_card
            .as_ref()
            .is_some_and(|(cid, _, _)| cid == card_id)
        {
            s.scout.composer_card = None;
        }
    }
    if let Some(host) = ensure_host(s) {
        s.scout.action_job.request((), move |()| {
            let mut state = None;
            for card_id in &card_ids {
                match host.scout.dismiss_checked(card_id,how){Ok(st)=>state=Some(st),Err(_)=>return ActionOutcome::SettingFailed};
            }
            match state {
                Some(state) => ActionOutcome::State(state),
                None => match host.scout.state_checked(){Ok(st)=>ActionOutcome::State(st),Err(_)=>ActionOutcome::SettingFailed},
            }
        });
    } else if let Some(st) = &mut s.scout.state {
        st.cards.retain(|c| !card_ids.contains(&c.card_id));
    }
}

const SENT_NOT_NOTED: &str = "Sent, but Scout could not note it, so its answer will not come back as a card.";

/// Its ask went out though the card is still here, so it offers no second Send.
fn sent_not_noted(panel: &Panel, card: &ScoutCard) -> bool {
    panel.post_errors.get(&card.card_id).is_some_and(|why| why == SENT_NOT_NOTED)
}

pub(super) fn sent_comment(
    s: &mut State,
    card_id: String,
    mission_id: String,
    teammate_id: String,
) {
    if let Some(host) = ensure_host(s) {
        match host.scout.sent_comment(&card_id, &mission_id, &teammate_id) {
            Ok(st) => {
                s.scout.post_errors.remove(&card_id);
                s.scout.state = Some(st);
            }
            // It went out, so it is never sent again from here: the card stays and says what will be missing.
            Err(_) => {
                s.scout.post_errors.insert(card_id, SENT_NOT_NOTED.to_owned());
            }
        }
    } else if let Some(st) = &mut s.scout.state {
        st.cards.retain(|c| c.card_id != card_id);
    }
}

fn changed_post_edit(panel: &mut Panel, card_id: &str) {
    panel.post_edit_clock = panel.post_edit_clock.wrapping_add(1);
    panel.post_edit_revisions.insert(card_id.to_owned(), panel.post_edit_clock);
}

pub(super) fn edit_post(s: &mut State, card_id: String, message: String) {
    let Some(revision) = s.scout.post_edit_revisions.get(&card_id).copied() else { return; };
    #[cfg(test)]
    if let Some(work) = s.scout.post_edit_work_for_test.clone() {
        s.scout.action_job.request((), move |()| ActionOutcome::PostEdited {
            card_id: card_id.clone(),
            revision,
            result: work(card_id, message),
        });
        return;
    }
    if let Some(host) = ensure_host(s) {
        let id = card_id.clone();
        s.scout.action_job.request((), move |()| ActionOutcome::PostEdited {
            card_id: id.clone(),
            revision,
            result: host.scout.edit_post_checked(&id, &message),
        });
    } else if let Some(st) = &mut s.scout.state {
        if message.trim().is_empty() {
            s.scout
                .post_errors
                .insert(card_id, "Write a reply before keeping it.".to_owned());
            return;
        }
        if let Some(card) = st.cards.iter_mut().find(|c| c.card_id == card_id)
            && let Some(post) = card.fact.post.as_mut()
            && post.attempted != Some(true)
            && post.posted_url.is_none()
        {
            post.message = message;
            s.scout.post_edits.remove(&card_id);
            s.scout.post_edit_revisions.remove(&card_id);
            s.scout.post_errors.remove(&card_id);
        }
    }
}

pub(super) fn post_comment(s: &mut State, card_id: String) {
    if s.scout.post_busy.contains(&card_id) {
        return;
    }
    let Some(host) = ensure_host(s) else {
        s.scout.post_errors.insert(
            card_id,
            "Posting could not be confirmed. Check GitHub before posting again.".to_owned(),
        );
        return;
    };
    s.scout.post_busy.insert(card_id.clone());
    s.scout.post_errors.remove(&card_id);
    s.scout.action_job.request((), move |()| {
        let result=host.scout.post_visible_checked(&card_id);
        ActionOutcome::Posted { card_id, result }
    });
}

pub(super) fn tune_card(s: &mut State, card_id: String) {
    if let Some(host) = ensure_host(s) {
        s.scout.action_job.request((), move |()| {
            match host.scout.tune_checked(&card_id){Ok(st)=>ActionOutcome::State(st),Err(_)=>ActionOutcome::SettingFailed}
        });
    }
}

// ScoutCards.tsx:37–64 — one action in flight on this card holds all its FixLine buttons.
fn request_fix(s: &mut State, card_id: String, action: FixAction) {
    if s.scout.fix_jobs.contains_key(&card_id) {
        return;
    }
    let job = s.scout.action_job.sibling::<Result<(),String>>();
    s.scout.fix_errors.remove(&card_id);
    #[cfg(test)]
    if let Some(work) = s.scout.fix_work_for_test.clone() {
        job.request(card_id.clone(), move |card_id| {work(action,card_id);Ok(())});
        s.scout.fix_jobs.insert(card_id, job);
        return;
    }
    let Some(host) = ensure_host(s) else { return };
    let folder=workspace_folder(s);
    job.request(card_id.clone(), move |card_id| {
        match action {
            FixAction::Apply => host.scout.apply_fix_checked(&card_id,folder.as_deref().ok_or("Choose the folder this fix was prepared for.")?),
            FixAction::Skip => host.scout.skip_fix_checked(&card_id),
            FixAction::Again => host.scout.fix_again_checked(&card_id),
        }.map(|_|())
    });
    s.scout.fix_jobs.insert(card_id, job);
}

pub(super) fn apply_fix(s: &mut State, card_id: String) {
    request_fix(s, card_id, FixAction::Apply);
}

pub(super) fn skip_fix(s: &mut State, card_id: String) {
    request_fix(s, card_id, FixAction::Skip);
}

pub(super) fn fix_again(s: &mut State, card_id: String) {
    request_fix(s, card_id, FixAction::Again);
}

pub(super) fn open_target(s: &mut State, open: ScoutOpen, tx: &mut Tx) {
    match open {
        ScoutOpen::Url { url, .. } => {
            crate::published_cards::open_web_link_later(s, &url);
        }
        ScoutOpen::Conversation { mission_id, .. } => {
            if crate::pages::is(s, crate::pages::Page::Home) {
                crate::pages::show(s, crate::pages::Page::Conversation);
            }
            if crate::pages::is(s, crate::pages::Page::Board) {
                crate::pages::show(s, crate::pages::Page::Conversation);
            }
            crate::peer_thread::open_mission_by_id(s, mission_id, tx);
        }
    }
}

fn is_comment_ask_card(s: &State, card_id: &str) -> bool {
    s.scout
        .state
        .as_ref()
        .and_then(|st| st.cards.iter().find(|c| c.card_id == card_id))
        .is_some_and(|c| c.fact.comment_ask.is_some())
}

pub(super) fn send_draft(s: &mut State, card_id: String, draft: ScoutDraft, tx: &mut Tx) {
    // App.tsx:7876–7889: do not change page, draft or card when the addressee is gone.
    if !s.teammates.iter().any(|t| t.id == draft.teammate_id) { return; }
    if crate::pages::is(s, crate::pages::Page::Board) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
    let is_comment = is_comment_ask_card(s, &card_id);
    super::select_teammate(s, &draft.teammate_id, tx);
    super::fresh_conversation(s);
    s.draft.replace_text(&draft.message);
    if is_comment {
        s.scout.pending_send_card_id = Some(card_id.clone());
    }
    super::send(s, tx);
    if crate::pages::is(s, crate::pages::Page::Home) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
    if crate::pages::is(s, crate::pages::Page::Board) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
    if !is_comment {
        dismiss_card(s, card_id, Some(ScoutOutcome::Sent));
    }
}

pub(super) fn draft_into_box(s: &mut State, card_id: String, draft: ScoutDraft, tx: &mut Tx) {
    // App.tsx:7876–7889: do not change page, draft or card when the addressee is gone.
    if !s.teammates.iter().any(|t| t.id == draft.teammate_id) { return; }
    if crate::pages::is(s, crate::pages::Page::Board) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
    let is_comment = is_comment_ask_card(s, &card_id);
    super::select_teammate(s, &draft.teammate_id, tx);
    s.draft.replace_text(&draft.message);
    s.draft.focused = true;
    if crate::pages::is(s, crate::pages::Page::Home) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
    if crate::pages::is(s, crate::pages::Page::Board) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
    if is_comment {
        s.scout.composer_card = Some((card_id, draft.teammate_id, s.home.folder_path.clone()));
    } else {
        dismiss_card(s, card_id, Some(ScoutOutcome::Changed));
    }
}

pub(super) fn on_team(s: &State, st: &ScoutState) -> bool {
    st.settings
        .teammate_id
        .as_deref()
        .is_some_and(|id| s.teammates.iter().any(|t| t.id == id))
}

/// Home's "Meet Scout" slot condition (`App.tsx:10018-10025`).
pub(super) fn invite_offer_active(s: &State) -> bool {
    let Some(st) = s.scout.state.as_ref() else {
        return false;
    };
    let has_team = !s.teammates.is_empty();
    let has_folder = workspace_folder(s).is_some();
    let has_default_model = default_scout_route(s).is_some();
    view::should_offer_scout_invite(
        &st.settings,
        s.scout.not_now,
        has_team,
        has_folder,
        has_default_model,
    )
}

/// Line replacing `mate.role` on Scout's Home team card when Scout is on, clear, and on the team.
pub(super) fn looked_line_for_teammate(s: &State, mate_id: &str) -> Option<(String, bool)> {
    let st = s.scout.state.as_ref()?;
    if !st.settings.on || !st.cards.is_empty() {
        return None;
    }
    if st.settings.teammate_id.as_deref() != Some(mate_id) {
        return None;
    }
    let line = view::looked_team_line(
        st.last_look_at.as_deref(),
        s.scout.looking,
        watch_now_ms(s),
    );
    Some((line, s.scout.looking))
}

fn chip_colors(tone: ScoutTone, l: &Look) -> (Color, Color, Color) {
    match tone {
        ScoutTone::Amber => (l.c("amber-text"), l.c("amber-tint"), l.c("amber-border")),
        ScoutTone::Red => (l.c("red-text"), l.c("red-tint"), l.c("red-border")),
        ScoutTone::Green => (l.c("green-text"), l.c("green-tint"), l.c("green-border")),
        ScoutTone::Blue => (l.c("blue-text"), l.c("blue-tint"), l.c("blue-border")),
        ScoutTone::Quiet => (l.c("text-muted"), Color::TRANSPARENT, l.c("border-hairline")),
    }
}

fn render_fix_line(card_id: &str, fix: &ScoutFix, l: &Look, busy: bool, failure: Option<&str>) -> El {
    // ScoutCards.tsx:85–89, shell.css:25097–25100. The ready receipt alone has a green edge.
    let preparing = matches!(fix, ScoutFix::Preparing { .. });
    let body = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * 1.5);
    let mut box_el = col()
        .w_full()
        .gap(l.t.px("space-2"))
        .px(l.t.px("space-3")).py(l.t.px("space-2"))
        .radius(l.t.px("radius-control"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c(if matches!(fix, ScoutFix::Ready { .. }) { "green-border" } else { "border-hairline" })).border_layout()
        .key(format!("scout-fix-{card_id}"))
        .child(
            text(view::fix_said(fix))
                .font(if preparing { type_::SCOUT_CARD_STAMP } else { body })
                .color(l.c(if preparing { "text-muted" } else { "text-primary" }))
                .key(format!("scout-fix-said-{card_id}")).role("status").wrap_anywhere(),
        );

    let files = match fix {
        ScoutFix::Ready { files, .. }
        | ScoutFix::Applied { files }
        | ScoutFix::Stale { files, .. } => Some(files.as_slice()),
        ScoutFix::Preparing { .. } | ScoutFix::Unfixed { .. } | ScoutFix::Held { .. } => None,
    };
    if let Some(files_line) = files.and_then(view::fix_files_line) {
        box_el = box_el.child(
            text(files_line)
                .font(l.ty.control.mono())
                .color(l.c("text-secondary"))
                .key(format!("scout-fix-files-{card_id}")).wrap_anywhere(),
        );
    }

    if let Some(reason) = failure {
        box_el = box_el.child(text(reason.to_owned()).font(body).color(l.c("text-primary")).role("alert").wrap_anywhere());
    }
    let mut btns = row().w_full().gap(l.t.px("space-3")).flex_wrap().center_y();
    let mut has_btns = false;

    let review_mission = match fix {
        ScoutFix::Ready { mission_id, .. } | ScoutFix::Stale { mission_id, .. } => {
            Some(mission_id.as_str())
        }
        ScoutFix::Unfixed { mission_id, .. } => mission_id.as_deref(),
        ScoutFix::Preparing { .. } | ScoutFix::Held { .. } | ScoutFix::Applied { .. } => None,
    };
    if let Some(mid) = review_mission {
        has_btns = true;
        let label = view::fix_review_label(fix);
        let open = ScoutOpen::Conversation {
            mission_id: mid.to_owned(),
            label: label.to_owned(),
        };
        let id = card_id.to_owned();
        btns = btns.child(
            controls::quiet_control(l, label, true, busy)
                .role("button")
                .label(label)
                .key(format!("scout-fix-review-{card_id}"))
                .on_press_tx(move |s: &mut State, tx| {
                    if !s.scout.fix_jobs.contains_key(&id) {
                        open_target(s, open.clone(), tx);
                    }
                }),
        );
    }

    match fix {
        ScoutFix::Ready { .. } => {
            has_btns = true;
            let id_apply = card_id.to_owned();
            let id_skip = card_id.to_owned();
            btns = btns
                .child(
                    controls::primary_button(l, "Apply", busy)
                        .role("button")
                        .label("Apply")
                        .key(format!("scout-fix-apply-{card_id}"))
                        .on_press(move |s: &mut State| apply_fix(s, id_apply.clone())),
                )
                .child(
                    controls::quiet_control(l, "Skip", true, busy)
                        .role("button")
                        .label("Skip")
                        .key(format!("scout-fix-skip-{card_id}"))
                        .on_press(move |s: &mut State| skip_fix(s, id_skip.clone())),
                );
        }
        ScoutFix::Unfixed { .. } | ScoutFix::Stale { .. } | ScoutFix::Held { .. } => {
            has_btns = true;
            let id_again = card_id.to_owned();
            btns = btns.child(
                controls::quiet_control(l, "Prepare again", true, busy)
                    .role("button")
                    .label("Prepare again")
                    .key(format!("scout-fix-again-{card_id}"))
                    .on_press(move |s: &mut State| fix_again(s, id_again.clone())),
            );
        }
        ScoutFix::Preparing { .. } | ScoutFix::Applied { .. } => {}
    }

    if has_btns {
        box_el = box_el.child(btns);
    }
    box_el
}

fn render_card(
    s: &State,
    card: &ScoutCard,
    focused: bool,
    now_ms: i64,
    panel: &Panel,
    name: &str,
    reply_size: &str,
    l: &Look,
) -> El {
    let urgent = card.fact.urgency == ScoutUrgency::Now;
    let border = if focused || urgent {
        l.c("amber-border")
    } else {
        l.c("border-card")
    };
    // ScoutCards.tsx:108–113, shell.css:1891–1895,1924–1937: an ended notice is recessed rather
    // than white, and a card that needs the person uses the raised pending surface.
    let (surface, shadow) = match card.fact.urgency {
        ScoutUrgency::Now => ("bg-pending", Some("shadow-pending")),
        ScoutUrgency::Soon => ("bg-raised", None),
        ScoutUrgency::Later => ("bg-terminal", Some("shadow-terminal")),
    };
    let kind_color = if urgent {
        l.c("amber-text")
    } else {
        l.c("text-primary")
    };
    let time = view::ago(&card.at, now_ms);
    let stamp = if time.is_empty() {
        name.to_owned()
    } else {
        format!("{name} · {time}")
    };

    // ScoutCards.tsx:114–123; shell.css:7087–7093. Use the window’s installed prose fallback
    // when Anthropic Sans is not available to Native (look/mod.rs), not bolder interface text.
    let summary_size = type_::prose_px(reply_size);
    let mate = s.scout.state.as_ref().and_then(|st| st.settings.teammate_id.as_deref())
        .and_then(|id| s.teammates.iter().find(|m| m.id == id));
    let mut box_el = col()
        .w_full()
        .gap(l.t.px("space-3")).px(l.t.px("space-5")).py(l.t.px("space-4"))
        .radius(l.t.px("radius-card")).fill(l.c(surface))
        .border(if focused { 1.5 } else { 1.0 }, border).border_layout()
        .key(format!("scout-card-{}", card.card_id))
        .child(
            row()
                .w_full()
                .center_y().gap(l.t.px("space-3"))
                .children(mate.map(|m| crate::look::faces::worn_face(s, &format!("scout-home-face-{}", card.card_id), &m.id, &m.name, s.looks.get(&m.id), 20.0, l)
                    .key(format!("scout-home-face-{}", card.card_id))))
                .child(
                    text(view::card_kind(card).to_owned())
                        .font(type_::SCOUT_CARD_KIND)
                        .color(kind_color)
                        .grow(1.0),
                )
                .child(
                    text(stamp)
                        .font(type_::SCOUT_CARD_STAMP)
                        .color(l.c("text-muted")).no_wrap(),
                ),
        )
        .child(
            text(card.fact.said.clone())
                .font(rune::TextStyle::new(summary_size, 400.0).lh(summary_size * type_::LEADING).prose())
                .color(l.c("text-primary"))
                .pretty_lines().wrap_anywhere(),
        );
    if let Some(shadow) = shadow {
        for layer in l.t.shadows(shadow) { box_el = box_el.box_shadow(layer); }
    }
    if urgent {
        // .lc-card.is-pending.is-amber (shell.css:1929–1932).
        box_el = box_el.box_shadow(rune::Shadow {
            spread: 3.0, color: l.c("amber-tint"), ..Default::default()
        });
    }

    // Weekly receipts (and morning briefs) keep a plain-text copy of their bullets for Scout's
    // model and notifications. ScoutCards.tsx:119–123 draws the bullets, not that second copy.
    if let Some(detail) = card
        .fact
        .detail
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty() && *d != card.fact.said.trim())
        .filter(|d| !card.fact.lines.as_deref().is_some_and(|lines| {
            d.lines().map(str::trim).eq(lines.iter().map(|line| line.trim()))
        }))
    {
        box_el = box_el.child(
            text(detail.to_owned())
                .font(rune::TextStyle::new(crate::look::type_::SCOUT_CARD_DETAIL_PX, 400.0))
                .color(l.c("text-secondary"))
                .wrap(),
        );
    }

    if let Some(lines) = &card.fact.lines
        && !lines.is_empty()
    {
        // ScoutCards.tsx:119–123; shell.css:25109: the 18px padding goes to the evidence text.
        // The marker sits *outside* its list item rather than taking another column of that padding.
        let evidence = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::SCOUT_CARD_LIST_LEADING);
        let mut lines_col = col().w_full().role("list").key(format!("scout-lines-{}", card.card_id))
            .gap(l.t.px("space-1")).pl(18.0);
        for line in lines {
            lines_col = lines_col.child(row().w_full().role("listitem")
                .child(text("•").font(evidence).color(l.c("text-primary")).a11y_hidden().absolute(-16.0, 0.0))
                .child(text(line.clone()).font(evidence)
                    .color(l.c("text-primary")).shrink().wrap()));
        }
        box_el = box_el.child(lines_col);
    }

    if let Some(quote) = card
        .fact
        .quote
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
    {
        // ScoutCards.tsx:124, shell.css:7092: plain mono evidence, not another card.
        box_el = box_el.child(text(quote.to_owned())
            .key(format!("scout-quote-{}", card.card_id))
            .font(type_::SCOUT_CARD_STAMP).color(l.c("text-secondary")).wrap_anywhere());
    }

    if let Some(chips) = &card.fact.chips
        && !chips.is_empty()
    {
        // ScoutCards.tsx:125–126 / .lc-status (shell.css:8235–8263,8291–8294).
        let mut chips_row = row().gap(l.t.px("space-2")).flex_wrap();
        for chip in chips {
            let (fg, bg, brd) = chip_colors(chip.tone, l);
            chips_row = chips_row.child(
                row()
                    .px(8.0).py(1.0)
                    .radius(crate::look::shape::SCOUT_CARDS_RENDER_CARD_ACTION_CHIP)
                    .fill(bg)
                    .border(1.0, brd).border_layout()
                    .child(
                        text(chip.text.clone())
                            .font(type_::BODY.lh(type_::BODY.size * type_::SCOUT_CARD_LIST_LEADING))
                            .color(fg),
                    ),
            );
        }
        box_el = box_el.child(chips_row);
    }

    if let Some(take) = card
        .take
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        box_el = box_el.child(
            text(format!("{name}: {take}"))
                .font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING))
                .color(l.c("text-secondary"))
                .spans(vec![rune::Span::new(0, name.len() + 1).weight(600.0).color(l.c("text-primary"))])
                .key(format!("scout-take-{}", card.card_id)).pretty_lines().wrap_anywhere(),
        );
    }
    if card.reading {
        box_el = box_el.child(
            text(format!("{name} is reading it…"))
                .font(type_::SCOUT_CARD_STAMP)
                .color(l.c("text-muted"))
                .wrap(),
        );
    }

    if let Some(fix) = &card.fix {
        box_el = box_el.child(render_fix_line(&card.card_id, fix, l, panel.fix_jobs.contains_key(&card.card_id), panel.fix_errors.get(&card.card_id).map(String::as_str)));
    }

    if view::card_shows_draft(card)
        && let Some(draft) = &card.fact.draft
    {
        box_el = box_el.child(
            col()
                .w_full()
                .gap(l.t.px("space-2"))
                .px(l.t.px("space-4")).py(l.t.px("space-3"))
                .radius(l.t.px("radius-button"))
                .fill(l.c("bg-terminal"))
                .border(1.0, l.c("border-hairline")).border_layout()
                .key(format!("scout-draft-box-{}", card.card_id))
                .child(
                    text(format!("Drafted for {}", draft.name))
                        .font(rune::TextStyle { weight: 600.0, ..type_::LABEL })
                        .color(l.c("text-secondary")),
                )
                .child(
                    text(draft.message.clone())
                        .font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING))
                        .color(l.c("text-secondary"))
                        .wrap_anywhere(),
                ),
        );
    }

    let editing_post = panel.post_edits.get(&card.card_id);
    if let Some(post) = &card.fact.post {
        let mut post_box = col()
            .w_full()
            .gap(l.t.px("space-2"))
            .px(l.t.px("space-4")).py(l.t.px("space-3"))
            .radius(l.t.px("radius-button"))
            .fill(l.c("bg-terminal"))
            .border(1.0, l.c("border-hairline")).border_layout()
            .key(format!("scout-post-box-{}", card.card_id));
        if let Some(edit) = editing_post {
            let id_edit = card.card_id.clone();
            let id_keep = card.card_id.clone();
            let id_changed = card.card_id.clone();
            let initial_msg = post.message.clone();
            let keep_msg = edit.text.clone();
            post_box = post_box
                .child(
                    text_input(edit, rune::TextStyle::new(crate::look::type_::SCOUT_DRAFT_EDITOR_PX, 400.0))
                        .key(format!("scout-post-input-{}", card.card_id))
                        .w_full()
                        .padding(8.0)
                        .radius(crate::look::shape::SCOUT_CARDS_RENDER_CARD_SCOUT_POST_INPUT)
                        .fill(l.c("bg-raised"))
                        .color(l.c("text-primary"))
                        .placeholder("Comment to post", l.c("text-muted"))
                        .role("textbox")
                        .label("Comment to post")
                        .on_edit(move |s: &mut State| {
                            if !s.scout.post_edits.contains_key(&id_edit) {
                                changed_post_edit(&mut s.scout, &id_edit);
                            }
                            s.scout
                                .post_edits
                                .entry(id_edit.clone())
                                .or_insert_with(|| TextEdit::new(&initial_msg))
                        })
                        .on_input_change(move |s: &mut State, _| {
                            changed_post_edit(&mut s.scout, &id_changed);
                        }),
                )
                .child(
                    row().child(
                        controls::quiet_control(l, "Keep this text", true, false)
                            .role("button")
                            .label("Keep this text")
                            .key(format!("scout-post-keep-{}", card.card_id))
                            .on_press(move |s: &mut State| {
                                let text_now = s
                                    .scout
                                    .post_edits
                                    .get(&id_keep)
                                    .map(|e| e.text.clone())
                                    .unwrap_or_else(|| keep_msg.clone());
                                edit_post(s, id_keep.clone(), text_now);
                            }),
                    ),
                );
        } else {
            post_box = post_box.child(
                text(post.message.clone())
                    .font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING))
                    .color(l.c("text-secondary"))
                    .wrap_anywhere(),
            );
        }
        if let Some(url) = &post.posted_url {
            let open_comment = ScoutOpen::Url {
                url: url.clone(),
                label: "Open the comment".to_owned(),
            };
            post_box = post_box
                .child(
                    text("Posted on GitHub.".to_owned())
                        .font(type_::BODY_INHERITED)
                        .color(l.c("text-primary")),
                )
                .child(
                    // At its own width: `.lc-scoutcard__draft > button { align-self: flex-start }`, shell.css:7099.
                    controls::quiet_control(l, "Open the comment", true, false)
                        .self_start()
                        .role("button")
                        .label("Open the comment")
                        .key(format!("scout-post-open-{}", card.card_id))
                        .on_press_tx(move |s: &mut State, tx| {
                            open_target(s, open_comment.clone(), tx);
                        }),
                );
        }
        if let Some(failed) = &post.failed {
            post_box = post_box.child(
                text(failed.clone())
                    .font(type_::BODY_INHERITED)
                    .color(l.c("text-primary"))
                    .wrap(),
            );
        }
        if let Some(err) = panel.post_errors.get(&card.card_id) {
            post_box = post_box.child(
                text(err.clone())
                    .font(type_::BODY_INHERITED)
                    .color(l.c("text-primary"))
                    .wrap(),
            );
        }
        box_el = box_el.child(post_box);
    } else if let Some(err) = panel.post_errors.get(&card.card_id) {
        box_el = box_el.child(
            text(err.clone())
                .font(type_::BODY_INHERITED)
                .color(l.c("text-primary"))
                .wrap(),
        );
    }

    let mut actions = row().w_full().gap(l.t.px("space-3")).center_y().flex_wrap();
    if let Some(post) = &card.fact.post
        && post.attempted != Some(true)
        && editing_post.is_none()
    {
        let busy = panel.post_busy.contains(&card.card_id);
        let post_label = if busy {
            "Posting...".to_owned()
        } else {
            format!("Post it on #{}", post.number)
        };
        let id_post = card.card_id.clone();
        let mut post_btn = controls::primary_button(l, &post_label, busy)
            .role("button")
            .label(post_label)
            .key(format!("scout-post-send-{}", card.card_id));
        if !busy {
            post_btn = post_btn.on_press(move |s: &mut State| {
                post_comment(s, id_post.clone());
            });
        }
        let id_edit_btn = card.card_id.clone();
        let msg_for_edit = post.message.clone();
        let edit_btn = controls::quiet_control(l, "Change it first", true, false)
            .role("button")
            .label("Change it first")
            .key(format!("scout-post-edit-{}", card.card_id))
            .on_press(move |s: &mut State| {
                s.scout.post_errors.remove(&id_edit_btn);
                changed_post_edit(&mut s.scout, &id_edit_btn);
                s.scout
                    .post_edits
                    .insert(id_edit_btn.clone(), TextEdit::new(&msg_for_edit));
            });
        actions = actions.child(post_btn).child(edit_btn);
    }
    if view::card_shows_draft(card)
        && !sent_not_noted(panel, card)
        && let Some(draft) = card.fact.draft.clone()
    {
        let send_label = format!("Send to {}", draft.name);
        let id_send = card.card_id.clone();
        let d_send = draft.clone();
        actions = actions.child(
            controls::primary_button(l, &send_label, false)
                .role("button")
                .label(send_label)
                .key(format!("scout-send-{}", card.card_id))
                .on_press_tx(move |s: &mut State, tx| {
                    send_draft(s, id_send.clone(), d_send.clone(), tx);
                }),
        );
        let id_box = card.card_id.clone();
        actions = actions.child(
            controls::quiet_control(l, "Change it first", true, false)
                .role("button")
                .label("Change it first")
                .key(format!("scout-draft-{}", card.card_id))
                .on_press_tx(move |s: &mut State, tx| {
                    draft_into_box(s, id_box.clone(), draft.clone(), tx);
                }),
        );
    }
    if let Some(open) = card.fact.open.clone() {
        let open_label = match &open {
            ScoutOpen::Url { label, .. } | ScoutOpen::Conversation { label, .. } => label.clone(),
        };
        actions = actions.child(
            (if urgent && !view::card_shows_draft(card) { controls::primary_button_wrapped(l, &open_label, false) }
             else { controls::quiet_control(l, &open_label, true, false) })
                .role("button")
                .label(open_label)
                .key(format!("scout-open-{}", card.card_id))
                .on_press_tx(move |s: &mut State, tx| {
                    open_target(s, open.clone(), tx);
                }),
        );
    }
    if let Some(tune) = &card.fact.tune {
        let tune_label = tune.label.clone();
        let id_tune = card.card_id.clone();
        actions = actions.child(
            controls::primary_button(l, &tune_label, false)
                .role("button")
                .label(tune_label)
                .key(format!("scout-tune-{}", card.card_id))
                .on_press(move |s: &mut State| {
                    tune_card(s, id_tune.clone());
                }),
        );
    }
    let id_dismiss = card.card_id.clone();
    actions = actions.child(el().grow(1.0)).child(
        controls::ghost_button(l, "Dismiss")
            .role("button")
            .label("Dismiss")
            .key(format!("scout-dismiss-{}", card.card_id))
            .on_press(move |s: &mut State| {
                dismiss_card(s, id_dismiss.clone(), None);
            }),
    );

    box_el.child(actions)
}

// ScoutCards.tsx:191,222 uses the same decorative eye for both headings.
fn scout_heading_eye(l: &Look) -> El {
    let glyph = &icons::EYE;
    controls::glyph(l, glyph, l.t.px("text-description"), Some(l.c("text-muted")))
        .key("scout-heading-eye").trace_name(glyph.name).mr(-2.0)
}

/// Home Scout cards section, or watching fallback when Scout is off the team and clear.
pub(super) fn home_section(s: &State, l: &Look) -> Option<El> {
    let st = s.scout.state.as_ref()?;
    if !st.settings.on {
        return None;
    }
    // ScoutCards.tsx:188,219: resolve the configured teammate by ID, not the name “Scout”.
    let name = st.settings.teammate_id.as_deref()
        .and_then(|id| s.teammates.iter().find(|teammate| teammate.id == id))
        .map_or("Scout", |teammate| teammate.name.as_str());
    let now_ms = effective_now_ms(s);
    // A limit notice is gone once that limit has reset, and repeats are one row (`noticed_rows`).
    let now = chrono::DateTime::from_timestamp_millis(now_ms).unwrap_or_else(chrono::Utc::now);
    let ordered = noticed_rows::ordered(&st.cards, now);
    if ordered.is_empty() {
        if on_team(s, st) {
            return None;
        }
        let line = view::watching_line(st.last_look_at.as_deref(), watch_now_ms(s));
        let look_label = if s.scout.looking {
            "Looking…"
        } else {
            "Look now"
        };
        let mut look_btn = controls::ghost_button(l, look_label)
            .opacity(if s.scout.looking { 0.5 } else { 1.0 }).disabled(s.scout.looking).focusable(!s.scout.looking)
            .role("button")
            .label(look_label)
            .key("scout-watching-look-now");
        if !s.scout.looking {
            look_btn = look_btn.on_press(|s: &mut State| look_now(s));
        }
        return Some(
            row()
                .w_full()
                .center_y()
                .gap(l.t.px("space-3")).min_h(24.0)
                .key("scout-watching").role("region").label("Scout keeps watch")
                .child(scout_heading_eye(l))
                .child(
                    text(format!("{name} keeps watch")).key("scout-watching-heading")
                        .font(rune::TextStyle { weight: 600.0, ..type_::LABEL })
                        .color(l.c("text-secondary")).no_wrap(),
                )
                .child(
                    timed_watch(s, WATCH_INBOX, text(line).key("scout-watching-receipt")
                        .font(type_::SCOUT_CARD_STAMP)
                        .color(l.c("text-muted")).min_w(0.0).grow(1.0).shrink().truncate()),
                )
                .child(look_btn),
        );
    }

    let (shown, total) = noticed_rows::visible(
        noticed_rows::entries(&ordered, now),
        s.scout.show_all,
        s.scout.focus_card_id.as_deref(),
    );
    let mut header = row()
        .w_full()
        .center_y()
        .gap(l.t.px("space-3")).min_h(24.0)
        .child(scout_heading_eye(l))
        .child(
            text(format!("{name} noticed · {total}")).key("scout-inbox-heading")
                .font(rune::TextStyle { weight: 600.0, ..type_::LABEL })
                .color(l.c("text-secondary"))
                .grow(1.0),
        );
    if total > SCOUT_SHOWN_CARDS {
        let toggle_label = if s.scout.show_all {
            "Show fewer".to_owned()
        } else {
            format!("Show all {total}")
        };
        header = header.child(
            controls::ghost_button(l, &toggle_label)
                .role("button")
                .label(toggle_label)
                .key("scout-show-all")
                .on_press(|s: &mut State| {
                    s.scout.show_all = !s.scout.show_all;
                    s.scout.focus_card_id = None;
                }),
        );
    }

    let mut sec = col().w_full().gap(l.t.px("space-3")).key("scout-cards")
        .role("region").label(format!("{name} noticed")).child(header);
    if let Some(why) = st
        .model_said
        .as_deref()
        .map(str::trim)
        .filter(|w| !w.is_empty())
    {
        sec = sec.child(
            row()
                .w_full()
                .key("scout-model-said")
                .child(
                    text(view::model_said_banner(why)).key("scout-model-said-text")
                        .font(type_::SCOUT_CARD_STAMP)
                        .color(l.c("text-muted"))
                        .wrap(),
                ),
        );
    }

    let mut list = col().w_full().gap(l.t.px("space-3"));
    for entry in shown {
        let focused = s.scout.focus_card_id.as_deref().is_some_and(|id| entry.holds(id));
        list = list.child(match entry {
            noticed_rows::Entry::Card(card) => render_card(s, card, focused, now_ms, &s.scout, name, &s.settings_panel.settings.reply_size, l),
            noticed_rows::Entry::Row(notice) => noticed_rows::row_view(&notice, focused, now_ms, l),
        });
    }
    Some(sec.child(list))
}

/// ScoutCards.tsx:173–180 centres the chosen card on opening, not on every paint.
pub(super) fn reveal_card(s: &mut State, id: &str, tx: &mut Tx) {
    s.scout.focus_card_id = Some(id.to_owned());
    crate::home_panel::open_home(s);
    // Native also folds repeated notices. Scroll to the row that actually owns the id.
    if let Some(state) = s.scout.state.as_ref() {
        let now = chrono::DateTime::from_timestamp_millis(effective_now_ms(s)).unwrap_or_else(chrono::Utc::now);
        let ordered = noticed_rows::ordered(&state.cards, now);
        for entry in noticed_rows::entries(&ordered, now) {
            if entry.holds(id) {
                let key = match entry {
                    noticed_rows::Entry::Card(card) => format!("scout-card-{}", card.card_id),
                    noticed_rows::Entry::Row(notice) => format!("scout-card-{}", notice.newest().card_id),
                };
                tx.scroll_center_in_instant("home-pane", key);
                break;
            }
        }
    }
}

/// Urgent (`Urgency::Now`) Scout cards shown at the top of Board > "Needs you" (`BoardScreen.tsx`).
pub(super) fn board_waiting_cards(s: &State) -> Vec<&ScoutCard> {
    let Some(st) = s.scout.state.as_ref() else {
        return Vec::new();
    };
    if !st.settings.on {
        return Vec::new();
    }
    let filter_name = s.home.board_teammate.as_deref();
    st.cards
        .iter()
        .filter(|c| c.fact.urgency == ScoutUrgency::Now)
        .filter(|c| match filter_name {
            None => true,
            Some("Scout") => true,
            Some(name) => c.fact.draft.as_ref().is_some_and(|d| d.name == name),
        })
        .collect()
}

/// Render a Scout urgent card on the Board ("Needs you" column above conversations).
pub(super) fn board_wait_card(s: &State, card: &ScoutCard, l: &Look) -> El {
    let tid = s
        .scout
        .state
        .as_ref()
        .and_then(|st| st.settings.teammate_id.as_deref());
    let mate = tid.and_then(|id| s.teammates.iter().find(|t| t.id == id));
    // BoardScreen.tsx:129-134, 210-217: the card's open button holds the face, the fact and its status.
    let face = mate.map(|m| crate::look::faces::worn_face(s, &format!("scout-card-{}", card.card_id), &m.id, &m.name, s.looks.get(&m.id), 20.0, l));
    let focus_id = card.card_id.clone();
    let open = crate::conversation_board::wait_open(l, &card.card_id, face, &card.fact.said, Some(mate.map_or("Scout", |m| m.name.as_str())), "Needs you")
        .key(format!("board-scout-{}", card.card_id))
        .on_press_tx(move |s: &mut State, tx| reveal_card(s, &focus_id, tx));

    let mut actions = Vec::new();
    if view::card_shows_draft(card)
        && !sent_not_noted(&s.scout, card)
        && let Some(draft) = &card.fact.draft
    {
        let send_label = format!("Send to {}", draft.name);
        let d_send = draft.clone();
        let id_send = card.card_id.clone();
        actions.push(
            controls::primary_button_wrapped(l, &send_label, false)
                .role("button")
                .label(send_label)
                .key(format!("board-scout-send-{}", card.card_id))
                .on_press_tx(move |s: &mut State, tx| {
                    send_draft(s, id_send.clone(), d_send.clone(), tx);
                }),
        );

        let d_edit = draft.clone();
        let id_edit = card.card_id.clone();
        actions.push(
            crate::conversation_board::wait_boxed(l, "Change it first")
                .key(format!("board-scout-change-{}", card.card_id))
                .on_press_tx(move |s: &mut State, tx| {
                    draft_into_box(s, id_edit.clone(), d_edit.clone(), tx);
                }),
        );
    }

    let id_dismiss = card.card_id.clone();
    actions.push(
        controls::ghost_button_wrapped(l, "Dismiss")
            .role("button")
            .label("Dismiss")
            .key(format!("board-scout-dismiss-{}", card.card_id))
            .on_press(move |s: &mut State| {
                dismiss_card(s, id_dismiss.clone(), None);
            }),
    );

    crate::conversation_board::wait_card(l, format!("board-scout-panel-{}", card.card_id), open, Vec::new(), actions)
}

/// Home team grid invite tile ("Meet Scout") with separate Not now button (`HomeTeam.tsx`).
pub(super) fn invite_team_tile(s: &State, l: &Look) -> El {
    // HomeTeam.tsx:194–212 and shell.css:7339–7402,7111–7120.
    // It is the same grid seat as every teammate, with the dismiss sitting over it.
    let (min_h, pad_y, pad_l) = crate::home_panel::card_box(crate::home_panel::window_short(), s.home.fit.tight);
    let muted = l.c("text-muted");
    let raised = l.c("bg-raised");
    let card_btn = row()
        .w_full().min_w(0.0).min_h(min_h).gap(12.0)
        .py(pad_y).pr(10.0).pl(pad_l).center_y()
        .radius(l.t.px("radius-card"))
        .border(1.0, l.c("border-card")).border_dash(4.0, 3.0).border_layout()
        .hover(l.c("hover-surface")).hover_border(l.c("hover-border")).hover_group_focus()
        .role("button").label(SCOUT_INVITE_NAME).focusable(true)
        .focus_ring(2.0, 2.0, l.c("lime-border-strong"))
        .key("scout-invite-card")
        .on_press(|s: &mut State| {
            s.scout.invite_open = true;
            s.scout.invite_message = None;
        })
        .child(el().size(46.0, 46.0).center().key("scout-invite-tile")
            .radius(crate::look::shape::SCOUT_CARDS_INVITE_TEAM_TILE_CORNER)
            .fill(controls::mix_in(raised, muted.alpha(1.0), 0.11))
            .border(1.0, muted.alpha(0.20)).a11y_hidden()
            .child(controls::glyph(l, &icons::EYE, 16.0, Some(l.c("text-secondary"))).key("scout-invite-eye")))
        .child(col().gap(2.0).min_w(0.0).grow(1.0).shrink()
            .child(text(SCOUT_INVITE_NAME).font(rune::TextStyle::new(crate::look::type_::SCOUT_INVITE_NAME_PX, 600.0))
                .color(l.c("text-name")).min_w(0.0).shrink().truncate())
            .child(text(SCOUT_INVITE_ROLE).font(rune::TextStyle::new(crate::look::type_::SCOUT_INVITE_ROLE_PX, 400.0))
                .color(l.c("text-secondary")).min_w(0.0).shrink().truncate())
            .child(text(SCOUT_INVITE_ROUTE).font(rune::TextStyle::new(crate::look::type_::SCOUT_INVITE_ROUTE_PX, 400.0))
                .color(muted).min_w(0.0).shrink().truncate()))
        .child(row().center().key("scout-invite-go").group_opacity(0.0, 1.0).a11y_hidden()
            .child(controls::glyph(l, &icons::CHEVRON_RIGHT, 13.0, Some(muted))));

    let dismiss_btn = row().size(22.0, 22.0).center()
        .pin(None, Some(6.0), Some(6.0), None)
        .radius(crate::look::shape::SCOUT_CARDS_INVITE_TEAM_TILE_DISMISS_BTN)
        .hover(l.c("hover-surface")).hover_group()
        .role("button").label(SCOUT_NOT_NOW_LABEL).help("Not now")
        .focusable(true).focus_ring(2.0, 1.0, l.c("lime-border-strong"))
        .key("scout-not-now")
        .on_press(|s: &mut State| {
            s.scout.not_now = true;
            s.scout.invite_open = false;
        })
        .child(controls::glyph(l, &icons::CLOSE, 12.0, Some(muted)).group_color(l.c("text-primary")));

    col().w_full().min_w(0.0).child(card_btn).child(dismiss_btn)
}

/// Modal dialog opened from Home's `Meet Scout` tile.
pub(super) fn invite_dialog(s: &State, p: &Palette) -> El {
    let l = crate::window_glass::dialog_look(s, p.dark);
    let mut body = col()
        .w_full()
        .gap(l.t.px("space-3"))
        .child(
            text(SCOUT_INVITE_LEDE)
                .font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING))
                .color(l.c("text-secondary"))
                .wrap(),
        );
    if let Some((_, model_name)) = default_scout_route(s) {
        body = body.child(
            text(view::invite_sends_line(&model_name))
                .font(type_::BODY)
                .color(l.c("text-muted"))
                .wrap(),
        );
    }
    if let Some(msg) = &s.scout.invite_message {
        body = body.child(
            text(msg.clone())
                .font(type_::BODY)
                .color(l.c("amber-text")).role("status")
                .wrap(),
        );
    }

    let turn_on_label = "Turn on Scout";
    let mut turn_on_btn = controls::primary_button(&l, turn_on_label, s.scout.invite_busy)
        .role("button")
        .label(turn_on_label)
        .key("scout-invite-turn-on");
    if !s.scout.invite_busy {
        turn_on_btn = turn_on_btn.on_press(|s: &mut State| turn_on_scout(s, true));
    }

    let not_now_btn = controls::button(&l, "Not now", Tone::Neutral, false)
        .role("button")
        .label("Not now")
        .key("scout-invite-not-now")
        .on_press(|s: &mut State| {
            s.scout.not_now = true;
            s.scout.invite_open = false;
            s.scout.invite_message = None;
        });

    // ScoutCards.tsx:270–286, shell.css:7105–7109: the ordinary dialog
    // frame with Scout’s 520px measure, head Close and right-aligned foot.
    let foot = row().w_full().gap(10.0).center_y().justify_end().child(not_now_btn).child(turn_on_btn);
    crate::window_glass::frosted_surface(s, p.dark, controls::dialog(&l, SCOUT_INVITE_TITLE, None, body, foot, |close| close
        .key("scout-invite-close")
        .on_press(|s: &mut State| {
            s.scout.invite_open = false;
            s.scout.invite_message = None;
        })))
        .max_w(520.0)
        .key("scout-invite-dialog").label(SCOUT_INVITE_NAME)
}

#[cfg(test)]
#[path = "scout_fix_tests.rs"]
mod scout_fix_tests;

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use locust_core::engine::Model;
    use locust_core::scout::types::{ScoutChip, ScoutFact, ScoutTune, ScoutWatchKey};
    use rune::{Env, Runtime};

    #[test]
    fn job217_scout_idle_poll_compares_the_override_without_reading_the_saved_workspace() {
        let root = std::env::temp_dir().join(format!("scout-override-{}", locust_core::invariants::unique_nanos()));
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let project = root.join("project");
        std::fs::create_dir_all(&project).unwrap();
        store.save_json("workspace.json", &serde_json::json!({"path": project})).unwrap();
        let mut s = State::default();
        s.demo = true;
        s.data = Some(store);
        let host = ensure_host(&mut s).unwrap();
        assert_eq!(host.deps.workspace_folder(), Some(project.clone()));
        let before = host.deps.workspace_fallback_reads_for_test();
        let mut rt = Box::new(render_state(s, home_sec_el));
        for _ in 0..3 {
            rt.update(|s, _| { poll(s); ensure_host(s); });
            rt.frame(0.0);
        }
        assert_eq!(host.deps.workspace_fallback_reads_for_test(), before, "idle window does not resolve the stored fallback");
        rt.update(|s, _| { s.home.folder_path = Some(project.to_string_lossy().into_owned()); poll(s); });
        assert_eq!(host.deps.workspace_folder_override(), Some(project.clone()));
        rt.update(|s, _| { s.home.folder_path = None; poll(s); });
        assert_eq!(host.deps.workspace_folder_override(), None);
        assert_eq!(host.deps.workspace_fallback_reads_for_test(), before);
        assert_eq!(host.deps.workspace_folder(), Some(project), "a real Scout action can still resolve the saved fallback");
        drop(rt);
        drop(host);
        let _ = std::fs::remove_dir_all(root);
    }

    fn home_sec_el(s: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .child(home_section(s, &Look::new(true)).unwrap_or_else(el))
    }

    fn invite_dlg_el(s: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .child(invite_dialog(s, &Palette::new(true)))
    }

    pub(crate) fn render_state(
        state: State,
        build: fn(&State, &mut Cx<State>) -> El,
    ) -> Runtime<State> {
        let mut rt = Runtime::new(state, build, (960.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    pub(crate) fn click_key(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt
            .find(key)
            .unwrap_or_else(|| panic!("no element {key} on screen"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    pub(crate) fn collect_rt_text(rt: &Runtime<State>) -> String {
        let mut out = Vec::new();
        for node in rt.elements() {
            if let Some(t) = node.text {
                out.push(t);
            }
            if let Some(l) = node.label
                && !out.contains(&l)
            {
                out.push(l);
            }
        }
        out.join("\n")
    }

    fn base_state(on: bool) -> State {
        let mut s = State::default();
        s.scout.now_ms = Some(1_776_000_000_000);
        s.scout.state = Some(ScoutState {
            settings: ScoutSettings {
                on,
                ..ScoutSettings::default()
            },
            cards: Vec::new(),
            look_ids: Vec::new(),
            last_look_at: None,
            model_said: None,
            today: None,
            notes: Vec::new(),
        });
        s
    }

    // ScoutCards.tsx:37–64: the four FixLine buttons share only this card's busy interval.
    #[test]
    fn a_fix_action_holds_its_card_buttons_until_the_worker_replies() {
        use std::sync::{Mutex, atomic::{AtomicUsize, Ordering}, mpsc};
        use std::time::{Duration, Instant};
        let mut s = base_state(true);
        let mut ready = make_card("ready", ScoutUrgency::Now, "A fix is ready.");
        ready.fix = Some(ScoutFix::Ready {
            fix_id: "fix-1".into(), name: "Wren".into(), files: vec!["example.rs".into()],
            added: Some(1), removed: None, mission_id: "m_fix".into(),
        });
        let mut stale = make_card("stale", ScoutUrgency::Now, "A stale fix.");
        stale.fix = Some(ScoutFix::Stale {
            fix_id: "fix-2".into(), name: "Wren".into(), files: vec!["example.rs".into()],
            mission_id: "m_stale".into(),
        });
        s.scout.state.as_mut().unwrap().cards = vec![ready, stale];
        crate::pages::show(&mut s, crate::pages::Page::Home);
        let calls = Arc::new(AtomicUsize::new(0));
        let (started, began) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Arc::new(Mutex::new(held));
        s.scout.fix_work_for_test = Some(Arc::new({
            let calls = calls.clone();
            move |kind, id| {
                calls.fetch_add(1, Ordering::SeqCst);
                let _ = started.send((kind, id));
                let _ = held.lock().unwrap().recv_timeout(Duration::from_secs(30));
            }
        }));
        let mut rt = render_state(s, home_sec_el);
        let disabled = |rt: &Runtime<State>, key: &str| {
            rt.accessibility_tree().nodes.into_iter()
                .find(|(_, n)| n.author_id() == Some(key))
                .expect("the real fix control").1.is_disabled()
        };
        click_key(&mut rt, "scout-fix-apply-ready");
        assert_eq!(began.recv_timeout(Duration::from_secs(30)).unwrap(), (FixAction::Apply, "ready".into()));
        for key in ["scout-fix-review-ready", "scout-fix-skip-ready", "scout-fix-apply-ready"] {
            assert!(disabled(&rt, key), "{key} holds");
            click_key(&mut rt, key);
        }
        assert!(crate::pages::is(&rt.state, crate::pages::Page::Home), "Review cannot navigate while applying");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(!disabled(&rt, "scout-fix-again-stale"), "the other card stays available");
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while rt.state.scout.fix_jobs.contains_key("ready") {
            rt.update(|s, _| { poll(s); });
            assert!(Instant::now() < deadline, "the fix reply was not taken");
            std::thread::yield_now();
        }
        rt.frame(0.0);
        assert!(!disabled(&rt, "scout-fix-skip-ready"));

        click_key(&mut rt, "scout-fix-again-stale");
        assert_eq!(began.recv_timeout(Duration::from_secs(30)).unwrap(), (FixAction::Again, "stale".into()));
        assert!(disabled(&rt, "scout-fix-again-stale"));
        click_key(&mut rt, "scout-fix-again-stale");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(!disabled(&rt, "scout-fix-apply-ready"));
        release.send(()).unwrap();
    }

    fn make_card(id: &str, urgency: ScoutUrgency, said: &str) -> ScoutCard {
        ScoutCard {
            card_id: id.into(),
            at: "2026-04-12T10:00:00.000Z".into(),
            reading: false,
            take: None,
            fix: None,
            fact: ScoutFact::simple(id, urgency, said),
        }
    }

    fn home_sec_el_in_theme(s: &State, cx: &mut Cx<State>) -> El {
        col().w_full().h_full().child(home_section(s, &Look::new(cx.system_dark())).unwrap_or_else(el))
    }

    fn scout_element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
    }

    // ScoutCards.tsx:114–157; shell.css:7087–7103,25097–25100.
    // Exercise the actual Home card, both surfaces, not a replica of the controls.
    #[test]
    fn job233_scout_card_evidence_and_actions_have_their_own_seats() {
        for dark in [true, false] {
            let l = Look::new(dark);
            let mut card = make_card("seats", ScoutUrgency::Now, "Check needs you");
            card.fact.quote = Some("check detail".into());
            card.take = Some("One failing test.".into());
            card.reading = true;
            card.fact.open = Some(ScoutOpen::Conversation { mission_id: "fixture".into(), label: "Open it".into() });
            card.fix = Some(ScoutFix::Ready {
                fix_id: "fixture".into(), name: "Scout".into(), files: vec!["src/a.rs".into()],
                added: Some(1), removed: Some(0), mission_id: "fixture".into(),
            });
            let s = board_test_state(vec![card], false);
            let mut rt = Runtime::with_text(s, home_sec_el_in_theme, (500.0, 900.0), Env::new(dark, 1.0),
                rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
            rt.frame(0.0);
            let e = |key: &str| scout_element(&rt, key);
            let close = |a:f32,b:f32| assert!((a-b).abs()<0.6, "{a} vs {b}");
            let head=e("scout-home-face-seats"); close(head.target[2],20.0);
            let quote=e("scout-quote-seats"); assert_eq!(quote.text_style, Some(type_::SCOUT_CARD_STAMP));
            assert_eq!(quote.text_color,Some(l.c("text-secondary")));
            let fix=e("scout-fix-seats");
            assert_eq!(fix.fill,l.c("bg-raised")); assert_eq!(fix.border,l.c("green-border"));
            let said=e("scout-fix-said-seats"); close(said.target[0]-fix.target[0],7.0); close(said.target[1]-fix.target[1],5.0);
            let files=e("scout-fix-files-seats");
            assert_eq!(files.text_style,Some(l.ty.control.mono()));
            assert_eq!(files.text_color,Some(l.c("text-secondary")));
            let skip=e("scout-fix-skip-seats");
            assert_eq!(skip.fill,l.c("bg-control")); assert_eq!(skip.border,l.c("border-control"));
            close(skip.target[3],l.ty.control.line_px()+10.0);
            let review=e("scout-fix-review-seats"); let apply=e("scout-fix-apply-seats");
            close(apply.target[0]-review.target[0]-review.target[2],6.0);
            let open=e("scout-open-seats"); let primary=e("scout-fix-apply-seats");
            assert_eq!(open.fill,primary.fill,"urgent next step is filled");
            assert_eq!(e("scout-take-seats").text_color,Some(l.c("text-secondary")));
            let reading=rt.elements().into_iter().find(|e|e.text.as_deref()==Some("Scout is reading it…")).unwrap();
            assert_eq!(reading.text_style,Some(type_::SCOUT_CARD_STAMP));
            // A separately mounted preparing receipt measures its own palette.
            // A Ready→Preparing animation still blends the previous green border.
            // This test is about both exact endpoint styles, not spring duration.
            drop(rt);
            preparing_scout_receipt(dark);
        }
    }

    #[inline(never)]
    fn preparing_scout_receipt(dark: bool) {
        let l=Look::new(dark);
        let mut card=make_card("seats",ScoutUrgency::Now,"Check needs you");
        card.fix=Some(ScoutFix::Preparing {
            fix_id:"fixture".into(),name:"Scout".into(),since:"2026-01-01T00:00:00Z".into(),
        });
        let mut rt=Runtime::with_text(board_test_state(vec![card],false),home_sec_el_in_theme,(500.0,900.0),
            Env::new(dark,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES));
        rt.frame(0.0);
        assert_eq!(scout_element(&rt,"scout-fix-seats").border,l.c("border-hairline"));
        let reading=scout_element(&rt,"scout-fix-said-seats");
        assert_eq!(reading.text_style,Some(type_::SCOUT_CARD_STAMP));
        assert_eq!(reading.text_color,Some(l.c("text-muted")));
    }

    #[test]
    fn job233_scout_draft_is_recessed_and_actions_wrap_without_losing_dismiss() {
        let l=Look::new(true);
        let mut card=board_wait_card_now(true);
        card.fact.draft.as_mut().unwrap().name="Long teammate name".into();
        let mut rt=Runtime::with_text(board_test_state(vec![card],false),home_sec_el,(300.0,900.0),Env::new(true,1.0),
            rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES));
        rt.frame(0.0);
        let draft=scout_element(&rt,"scout-draft-box-card_now");
        assert_eq!(draft.fill,l.c("bg-terminal"));
        assert_eq!(draft.radius,l.t.px("radius-button"));
        let els=rt.elements();
        let child=els.iter().find(|e| e.text.as_deref()==Some("Drafted for Long teammate name")).unwrap();
        assert!((child.target[0]-draft.target[0]-9.0).abs()<0.6);
        assert!((child.target[1]-draft.target[1]-7.0).abs()<0.6);
        assert_eq!(child.text_color,Some(l.c("text-secondary")));
        let box_=scout_element(&rt,"scout-card-card_now");
        for key in ["scout-send-card_now","scout-draft-card_now","scout-dismiss-card_now"] {
            let e=scout_element(&rt,key);
            assert!(e.target[0]+e.target[2]<=box_.target[0]+box_.target[2]+0.5,"{key} exceeds card");
        }
        assert!(scout_element(&rt,"scout-dismiss-card_now").target[1] > scout_element(&rt,"scout-send-card_now").target[1]);
    }

    #[test]
    fn job233_scout_invite_uses_shared_head_body_and_foot() {
        let mut rt=Runtime::with_text(eligible_invite_state(),invite_dlg_el,(960.0,900.0),Env::new(true,1.0),
            rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES));
        rt.frame(0.0);
        let frame=scout_element(&rt,"scout-invite-dialog");
        let close=scout_element(&rt,"scout-invite-close");
        let head=scout_element(&rt,"dialog-head");
        let foot=scout_element(&rt,"dialog-foot");
        // The foot is square; the frame's own clip cuts it to the inside of the rounded edge.
        let inner=crate::look::shape::CONTROLS_DIALOG_SURFACE-1.0;
        assert!(rt.instances.iter().any(|i|(0..4).all(|k|(i.rect[k]-foot.rect[k]).abs()<=1.0)&&i.radii==[0.0;4]
            &&rune::render::unpack_clip_radii(i.fade[3])==[inner;4]),
            "the foot stays inside the frame's rounded edge");
        let later=scout_element(&rt,"scout-invite-not-now");
        let on=scout_element(&rt,"scout-invite-turn-on");
        assert!((frame.target[2]-520.0).abs()<0.6);
        assert_eq!(frame.fill,Look::new(true).c("bg-raised-2"));
        assert_eq!(close.target[2],28.0); assert_eq!(close.target[3],28.0);
        assert!(close.target[1]>=head.target[1]&&close.target[1]+28.0<=head.target[1]+head.target[3]+0.6);
        assert!(later.target[0]+later.target[2]<on.target[0]);
        assert!((on.target[0]-later.target[0]-later.target[2]-10.0).abs()<0.6);
        assert!(later.target[1]>=foot.target[1]);
        rt.state.scout.invite_open=true;
        click_key(&mut rt,"scout-invite-close");
        assert!(!rt.state.scout.invite_open);
    }

    // case: ScoutCards.tsx:117,128–129,195 — the card's byline, take and reading words all credit the configured teammate.
    #[test]
    fn the_home_scout_card_credits_the_renamed_teammate_for_its_take_and_reading() {
        let mut notice = make_card("check-seven", ScoutUrgency::Now, "PR #7 needs you.");
        notice.take = Some("Two checks failed.".into());
        notice.reading = true;
        let mut s = board_test_state(vec![notice], false);
        // The configured Scout is renamed without changing its ID.
        s.teammates.iter_mut().find(|mate| mate.id == "tm_scout").unwrap().name = "Wren's watch".into();
        s.scout.now_ms = Some(chrono::DateTime::parse_from_rfc3339("2026-04-12T10:06:00Z").unwrap().timestamp_millis());
        let rt = render_state(s, home_sec_el);
        let card = scout_element(&rt, "scout-card-check-seven");
        let card_words: Vec<_> = rt.elements().into_iter().filter(|e| e.path.starts_with(&format!("{}/", card.path)))
            .filter_map(|e| e.text).collect();
        let take = card_words.iter().position(|line| line == "Wren's watch: Two checks failed.").expect("the take credits the configured Scout");
        let reading = card_words.iter().position(|line| line == "Wren's watch is reading it…").expect("the reading note also credits them");
        assert!(take < reading);
        assert!(card_words.iter().any(|line| line == "Wren's watch · 6 min ago"), "the byline credits the same teammate");
    }

    // ScoutCards.tsx:117 and shell.css:7090: the byline occupies one
    // unwrapped mono-caption line, at its own advance and on the right.
    #[test]
    fn job235_home_scout_byline_is_drawn_once_at_its_unwrapped_advance() {
        let name="A longer name for the watcher";
        let fonts=||rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
        let rt=job235_scout_byline_window(name);
        let all=rt.elements();
        let stamp=all.iter().find(|e|e.text.as_deref().is_some_and(|t|t.starts_with(&format!("{name} · ")))).unwrap();
        let kind=all.iter().find(|e|e.text.as_deref()==Some("Needs you")).unwrap();
        let caption=type_::SCOUT_CARD_STAMP;
        assert_eq!(stamp.text_style,Some(caption));
        assert_eq!(stamp.text_color,Some(Look::new(true).c("text-muted")));
        let (w,h)=fonts().measure(stamp.text.as_deref().unwrap(),caption,1.0);
        assert!((stamp.rect[2]-w).abs()<0.75 && (stamp.rect[3]-h).abs()<0.75,"stamp {:?}, unwrapped {w}x{h}",stamp.rect);
        assert!(kind.rect[0]+kind.rect[2]<=stamp.rect[0]+0.5,"kind {:?}, stamp {:?}",kind.rect,stamp.rect);
        assert!((kind.rect[1]+kind.rect[3]/2.0-stamp.rect[1]-stamp.rect[3]/2.0).abs()<0.75);
        assert!(stamp.visible.iter().zip(stamp.rect).all(|(a,b)|(a-b).abs()<0.75),"stamp is clipped");
        eprintln!("scout byline {:?}, unwrapped font advance {w}x{h}",stamp.rect);
    }

    #[inline(never)]
    fn job235_scout_byline_window(name:&str)->Box<Runtime<State>> {
        let mut s=board_test_state(vec![make_card("stamp",ScoutUrgency::Now,"A waiting check")],false);
        s.teammates.iter_mut().find(|m|m.id=="tm_scout").unwrap().name=name.into();
        s.scout.now_ms=Some(chrono::DateTime::parse_from_rfc3339("2026-04-12T10:06:00Z").unwrap().timestamp_millis());
        let mut rt=Box::new(Runtime::with_text(s,home_sec_el_in_theme,(500.0,900.0),Env::new(true,1.0),
            rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
        rt.frame(0.0);
        rt
    }

    // case: ScoutCards.tsx:188–192 — a named region headed by the counted notices and a decorative eye.
    #[test]
    fn scout_inbox_names_its_region_and_uses_the_renamed_scout_in_its_eyed_heading() {
        let mut s = board_test_state(vec![make_card("c1", ScoutUrgency::Soon, "PR ready")], false);
        s.teammates.iter_mut().find(|mate| mate.id == "tm_scout").unwrap().name = "Watchkeeper".into();
        let rt = render_state(s, home_sec_el);
        let region = scout_element(&rt, "scout-cards");
        assert_eq!((region.role, region.label.as_deref()), ("region", Some("Watchkeeper noticed")));
        let heading = scout_element(&rt, "scout-inbox-heading");
        assert_eq!(heading.text.as_deref(), Some("Watchkeeper noticed · 1"));
        let eye = scout_element(&rt, "scout-heading-eye");
        assert_eq!((eye.role, eye.trace_name), ("icon", Some("eye")));
        assert_eq!(eye.parent, heading.parent, "the eye and count belong to the same header");
        assert!((heading.target[0]-eye.target[0]-eye.target[2]-4.0).abs()<0.6);
        assert_eq!(heading.text_color,Some(Look::new(true).c("text-secondary")));
        let all=rt.elements();
        assert!(all[heading.parent.unwrap()].target[3]>=24.0);
        let tree = rt.accessibility_tree();
        let (_, named_region) = tree.nodes.iter().find(|(_, node)| node.author_id() == Some("scout-cards"))
            .expect("the named region reaches accessibility");
        assert_eq!(named_region.label(), Some("Watchkeeper noticed"));
        assert!(tree.nodes.iter().all(|(_, node)| node.author_id() != Some("scout-heading-eye")));
    }

    // case: ScoutCards.tsx:220–225 — watching shows the decorative eye, statement and separate last-look receipt before Look now.
    #[test]
    fn the_watching_region_says_keeps_watch_separately_from_the_last_look() {
        let mut s = base_state(true);
        s.scout.now_ms = Some(chrono::DateTime::parse_from_rfc3339("2026-04-12T10:12:00Z").unwrap().timestamp_millis());
        s.scout.state.as_mut().unwrap().last_look_at = Some("2026-04-12T10:00:00.000Z".into());
        let mut rt = render_state(s, home_sec_el);
        let watching = scout_element(&rt, "scout-watching");
        assert_eq!((watching.role, watching.label.as_deref()), ("region", Some("Scout keeps watch")));
        assert_eq!(watching.fill,Color::TRANSPARENT);
        assert_eq!(watching.border_width,0.0);
        let heading = scout_element(&rt, "scout-watching-heading");
        let receipt = scout_element(&rt, "scout-watching-receipt");
        let eye = scout_element(&rt, "scout-heading-eye");
        let look = scout_element(&rt, "scout-watching-look-now");
        assert_eq!(heading.text.as_deref(), Some("Scout keeps watch"));
        assert_eq!(receipt.text.as_deref(), Some("looked 12 min ago · nothing needs you"));
        assert_eq!(receipt.text_style,Some(type_::SCOUT_CARD_STAMP));
        assert_eq!(receipt.text_color,Some(Look::new(true).c("text-muted")));
        assert_eq!(eye.trace_name, Some("eye"));
        assert_eq!(look.label.as_deref(), Some("Look now"));
        // ScoutCards.tsx:224; the ghost is 32 high, transparent, border-strong.
        assert_eq!(look.fill, rune::Color::TRANSPARENT);
        assert_eq!(look.target[3],32.0);
        assert_eq!(look.border, Look::new(true).c("border-strong"));
        assert_eq!(eye.parent, heading.parent);
        assert_eq!(heading.parent, receipt.parent);
        assert!(eye.rect[0] < heading.rect[0] && heading.rect[0] < receipt.rect[0] && receipt.rect[0] < look.rect[0]);
        rt.update(|s, _| s.scout.looking = true);
        rt.frame(0.0);
        let tree = rt.accessibility_tree();
        let (_, look) = tree.nodes.iter().find(|(_, n)| n.author_id() == Some("scout-watching-look-now")).unwrap();
        assert!(look.is_disabled(), "Looking… holds the watch action");
        assert_eq!(scout_element(&rt, "scout-watching-look-now").label.as_deref(), Some("Looking…"));
    }

    // case: ScoutCards.tsx:194–195; shell.css:7069 — the model fallback is muted normal text, before the notice.
    #[test]
    fn scout_model_failure_is_a_muted_receipt_above_the_notice_in_both_themes() {
        for dark in [true, false] {
            let mut s = base_state(true);
            let st = s.scout.state.as_mut().unwrap();
            st.cards = vec![make_card("c1", ScoutUrgency::Now, "Review PR #7.")];
            st.model_said = Some("OpenCode free limit reached.".into());
            let mut rt = Runtime::new(s, home_sec_el_in_theme, (960.0, 900.0), Env::new(dark, 1.0));
            rt.frame(0.0);
            let banner = scout_element(&rt, "scout-model-said");
            let words = scout_element(&rt, "scout-model-said-text");
            let look = Look::new(dark);
            assert_eq!(words.text.as_deref(), Some("OpenCode free limit reached. The cards below are in Locust’s words."));
            assert_eq!(words.text_color.unwrap().hex(), look.c("text-muted").hex());
            assert_eq!(words.text_style,Some(type_::SCOUT_CARD_STAMP));
            assert_eq!(banner.fill,Color::TRANSPARENT);
            assert_eq!(banner.border_width,0.0);
            assert_ne!(banner.fill.hex(), look.c("amber-tint").hex(), "a provider fallback is not an amber warning surface");
            assert_ne!(banner.border.hex(), look.c("amber-border").hex(), "a provider fallback is not an amber warning border");
            assert!(scout_element(&rt, "scout-inbox-heading").rect[1] < words.rect[1]);
            assert!(words.rect[1] < scout_element(&rt, "scout-card-c1").rect[1]);
        }
    }

    // --- 1:1 ports of `scout-says-what-needs-you.test.tsx` (13 Part-2a cases) ---

    // case: raise what needs the person now, first, whenever it was found
    #[test]
    fn renders_cards_puts_now_first_shows_the_drafted_message_and_dims_the_notice_below_it() {
        let mut s = base_state(true);
        let mut soon = make_card("soon-1", ScoutUrgency::Soon, "PR #7 failing");
        soon.at = "2026-04-12T11:00:00Z".into();
        soon.fact.detail = Some("Tests failed on main".into());
        let mut now = make_card("now-1", ScoutUrgency::Now, "Lin waiting on design question");
        now.fact.quote = Some("pnpm test --filter desktop".into());
        now.fact.draft = Some(ScoutDraft {
            teammate_id: "lin".into(),
            name: "Lin".into(),
            message: "Use the small token table.".into(),
        });
        s.scout.state.as_mut().unwrap().cards = vec![soon, now];

        let rt = render_state(s, home_sec_el);
        let all = collect_rt_text(&rt);
        let now_pos = all.find("Lin waiting on design question").unwrap();
        let soon_pos = all.find("PR #7 failing").unwrap();
        assert!(now_pos < soon_pos, "Now urgency must render before Soon");
        assert!(all.contains("Needs you"));
        assert!(all.contains("pnpm test --filter desktop"));
        // Review change 4 (docs/REVIEW-ui-changes-2026-11-26.md): a plain notice is a row now, with no "Noticed" title
        // under the "Scout noticed" heading it sits beneath (Electron's `ScoutCards.tsx:116-117`).
        assert!(!all.lines().any(|line| line == "Noticed"), "{all}");
        assert!(rt.find("scout-row-title-soon-1").is_some(), "the plain notice is a row");
        assert!(all.contains("Drafted for Lin"));
        assert!(all.contains("Use the small token table."));
        // Raised, in amber: `lc-card is-pending is-amber` (ScoutCards.tsx:113; shell.css:1924-1932).
        let look = Look::new(true);
        let raised = scout_element(&rt, "scout-card-now-1");
        assert_eq!((raised.border.hex(), raised.border_width), (look.c("amber-border").hex(), 1.0));
        assert_eq!(raised.fill.hex(), look.c("bg-pending").hex());
    }

    // case: lead with Locust’s sentence, say who noticed it and when, and open what it is about
    #[test]
    fn a_plain_notice_leads_with_locusts_sentence_and_opens_its_target() {
        let mut s = base_state(true);
        s.scout.now_ms = Some(chrono::DateTime::parse_from_rfc3339("2026-04-12T10:06:00Z").unwrap().timestamp_millis());
        let sentence = "Someone asked you to review pull request #214, Rename the call log.";
        let mut card = make_card("pr", ScoutUrgency::Soon, sentence);
        card.fact.open = Some(ScoutOpen::Url {
            url: "https://github.com/acme/app/pull/214".into(),
            label: "Open the pull request".into(),
        });
        s.scout.state.as_mut().unwrap().cards = vec![card];
        let mut rt = render_state(s, home_sec_el);
        let text = collect_rt_text(&rt);
        assert!(text.contains("Scout noticed · 1"), "{text}");
        assert!(text.contains(sentence), "{text}");
        assert!(text.contains("6 min ago"), "{text}");
        assert!(text.contains("Open the pull request"));
        assert!(text.contains("Dismiss"));
        assert!(rt.find("scout-send-pr").is_none());
        click_key(&mut rt, "scout-open-pr");
        assert_eq!(rt.state.opened_links, ["https://github.com/acme/app/pull/214"]);
    }

    // case: show Scout’s take and draft as Scout’s, with Send and Change it first, and say while it is still reading
    #[test]
    fn a_take_credits_scout_and_a_read_in_progress_says_so() {
        let mut s = base_state(true);
        let mut drafted = make_card("drafted", ScoutUrgency::Soon, "A review needs you.");
        drafted.take = Some("Ada renamed the file the call log reads.".into());
        drafted.fact.draft = Some(ScoutDraft {
            teammate_id: "tm_atlas".into(),
            name: "Atlas".into(),
            message: "Review #214 before I do.".into(),
        });
        let mut reading = make_card("reading", ScoutUrgency::Soon, "A check needs you.");
        reading.reading = true;
        s.scout.state.as_mut().unwrap().cards = vec![drafted, reading];

        let rt = render_state(s, home_sec_el);
        let text = collect_rt_text(&rt);
        for words in ["Scout: Ada renamed the file the call log reads.", "Drafted for Atlas",
            "Review #214 before I do.", "Send to Atlas", "Change it first", "Noticed, and drafted",
            "Scout is reading it…"] {
            assert!(text.contains(words), "missing {words:?} in {text}");
        }
        assert!(rt.find("scout-send-drafted").is_some());
        assert!(rt.find("scout-draft-drafted").is_some());
        assert!(rt.find("scout-send-reading").is_none());
    }

    #[test]
    fn calls_on_open_on_send_on_draft_into_box_and_on_dismiss_when_their_buttons_are_pressed() {
        let mut s = base_state(true);
        let mut card = make_card("c1", ScoutUrgency::Now, "Review asked");
        card.fact.open = Some(ScoutOpen::Url {
            url: "https://github.com/org/repo/pull/4".into(),
            label: "Open PR".into(),
        });
        card.fact.draft = Some(ScoutDraft {
            teammate_id: "lin".into(),
            name: "Lin".into(),
            message: "Please review PR #4.".into(),
        });
        s.scout.state.as_mut().unwrap().cards = vec![card];

        let mut rt = render_state(s, home_sec_el);
        assert!(rt.find("scout-send-c1").is_some());
        assert!(rt.find("scout-draft-c1").is_some());
        assert!(rt.find("scout-open-c1").is_some());
        assert!(rt.find("scout-dismiss-c1").is_some());

        click_key(&mut rt, "scout-open-c1");
        assert_eq!(rt.state.opened_links, vec!["https://github.com/org/repo/pull/4"]);

        click_key(&mut rt, "scout-dismiss-c1");
        assert!(rt.state.scout.state.as_ref().unwrap().cards.is_empty());
    }

    // case: keeps a card brought into view even when it is past the first three
    #[test]
    fn limits_to_three_cards_until_show_all_is_clicked_and_keeps_a_focused_card_in_sight() {
        let mut s = base_state(true);
        s.scout.state.as_mut().unwrap().cards = (1..=5)
            .map(|i| make_card(&format!("c{i}"), ScoutUrgency::Soon, &format!("Notice {i}")))
            .collect();
        s.scout.focus_card_id = Some("c5".into());

        let mut rt = render_state(s, home_sec_el);
        assert!(rt.find("scout-card-c1").is_some());
        assert!(rt.find("scout-card-c3").is_some());
        assert!(rt.find("scout-card-c4").is_none());
        assert!(rt.find("scout-card-c5").is_some());
        assert!(rt.find("scout-show-all").is_some());

        click_key(&mut rt, "scout-show-all");
        assert!(rt.find("scout-card-c4").is_some());
        assert!(rt.find("scout-card-c5").is_some());
    }

    // case: before its first look, says one is on its way
    #[test]
    fn says_first_look_is_on_its_way_before_the_first_look() {
        let s = base_state(true);
        let rt = render_state(s, home_sec_el);
        let text = collect_rt_text(&rt);
        assert!(text.contains("its first look is on its way"));
    }

    // case: says it keeps watch, when it last looked, and that nothing needs the person
    #[test]
    fn says_when_it_last_looked_once_a_look_has_happened() {
        let mut s = base_state(true);
        s.scout.now_ms = Some(
            chrono::DateTime::parse_from_rfc3339("2026-04-12T10:12:00.000Z")
                .unwrap()
                .timestamp_millis(),
        );
        s.scout.state.as_mut().unwrap().last_look_at = Some("2026-04-12T10:00:00.000Z".into());
        let mut rt = render_state(s, home_sec_el);
        let text = collect_rt_text(&rt);
        assert!(rt.find("scout-watching").is_some());
        assert!(text.contains("looked 12 min ago · nothing needs you"));
        assert!(text.contains("Look now"));
        rt.update(|s, _| s.scout.looking = true);
        rt.frame(0.0);
        assert!(collect_rt_text(&rt).contains("Looking…"));
    }

    // case: say why its model added nothing, and show three until asked for all
    #[test]
    fn shows_the_model_reason_banner_when_the_model_failed() {
        let mut s = base_state(true);
        let st = s.scout.state.as_mut().unwrap();
        st.cards = (1..=4).map(|i| make_card(&format!("c{i}"), ScoutUrgency::Soon, &format!("Fallback card {i}"))).collect();
        st.model_said = Some("OpenCode free limit reached.".into());
        let mut rt = render_state(s, home_sec_el);
        assert!(rt.find("scout-model-said").is_some());
        let text = collect_rt_text(&rt);
        assert!(text.contains("OpenCode free limit reached. The cards below are in Locust’s words."));
        assert_eq!(rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("scout-card-"))).count(), 3);
        assert!(text.contains("Show all 4"));
        click_key(&mut rt, "scout-show-all");
        assert!(rt.find("scout-card-c4").is_some());
    }

    fn eligible_invite_state() -> State {
        let mut s = base_state(false);
        s.teammates.push(Teammate {
            id: "lin".into(),
            name: "Lin".into(),
            role: "Engineer".into(),
            runtime: Some("codex".into()),
            model: None,
            account: None,
            busy: false,
            runs_in: "ask".into(),
            folder: None,
        });
        s.home.folder_path = Some("/tmp/proj".into());
        s.models.insert(
            "opencode".into(),
            vec![engine::Models {
                teammate: None,
                runtime: "opencode".into(),
                model: None,
                effort: None,
                models: vec![Model {
                    id: "opencode/qwen3-free".into(),
                    name: "Qwen 3 Free".into(),
                    efforts: vec![],
                }],
            }],
        );

        s
    }

    // case: is offered as a card on the team, in the slot Scout will take, with Not now as its x
    #[test]
    fn the_home_team_offers_scout_after_the_teammates_and_lets_you_dismiss_it() {
        let s = eligible_invite_state();
        assert!(invite_offer_active(&s));
        let mut home = render_state(s, |s, _| crate::home_panel::home_view(s, &Palette::new(true)));
        // Read the settled painted card, after its entrance opacity has landed.
        for _ in 0..30 { home.frame(0.05); }
        let elements = home.elements();
        let card = |key| elements.iter().position(|e| e.key.as_deref() == Some(key)).unwrap();
        assert!(card("home-card-lin") < card("scout-invite-card"));
        assert_eq!(elements[card("scout-not-now")].label.as_deref(), Some("Not now: do not offer Scout again"));
        // HomeTeam.tsx:209: the short title is independent of the spoken description.
        assert_eq!(elements[card("scout-not-now")].help.as_deref(), Some("Not now"));
        assert!(elements.iter().any(|e| e.text.as_deref() == Some("Meet Scout")), "the card's own words");
        let tile = elements[card("scout-invite-tile")].rect;
        let eye = elements[card("scout-invite-eye")].rect;
        let dismiss = elements[card("scout-not-now")].rect;
        let seat = elements[card("scout-invite-card")].rect;
        assert_eq!([tile[2],tile[3]], [46.0,46.0]);
        assert_eq!([eye[2],eye[3]], [16.0,16.0]);
        assert_eq!([dismiss[2],dismiss[3]], [22.0,22.0]);
        assert!((seat[0]+seat[2]-dismiss[0]-dismiss[2]-6.0).abs() < 0.6);
        assert!((dismiss[1]-seat[1]-6.0).abs() < 0.6);
        assert!(elements[card("scout-invite-go")].opacity < 0.01);
        // The painter snaps the two edges separately at 1x. Compare the
        // resulting pixel seat, not a fractional width rounded in isolation.
        let snapped = [seat[0].round(), seat[1].round(),
            (seat[0]+seat[2]).round()-seat[0].round(),
            (seat[1]+seat[3]).round()-seat[1].round()];
        assert!(home.instances.iter().any(|i| i.params[1] == rune::render::KIND_DASHED &&
            i.rect == snapped), "invitation's painted dashed outline: seat {seat:?}; dashed instances {:?}", home.instances.iter().filter(|i|i.params[1]==rune::render::KIND_DASHED).map(|i|i.rect).collect::<Vec<_>>());

        click_key(&mut home, "scout-invite-card");
        assert!(home.state.scout.invite_open);
        click_key(&mut home, "scout-not-now");
        assert!(home.state.scout.not_now);
        assert!(!home.state.scout.invite_open);
        assert!(home.find("scout-invite-card").is_none());

        // Urgency grouping must not remove the invitation when nobody is Ready.
        let mut busy = eligible_invite_state();
        busy.teammates[0].busy = true;
        let home = render_state(busy, |s, _| crate::home_panel::home_view(s, &Palette::new(true)));
        assert!(home.find("scout-invite-card").is_some());
    }

    // case: says what it reads, with which model, and that it never acts by itself
    #[test]
    fn renders_the_meet_scout_invite_with_the_free_model_name_and_turn_on_button() {
        let dlg = render_state(eligible_invite_state(), invite_dlg_el);
        let joined = collect_rt_text(&dlg);
        assert!(joined.contains(SCOUT_INVITE_TITLE));
        // routeName.ts:248,259-261: the id spelt out; the catalogue's "Qwen 3 Free" is another spelling, never taken.
        assert!(joined.contains("Qwen3 Free"));
        assert!(joined.contains("pull requests and their checks"));
        assert!(joined.contains("It never sends, merges or changes anything: you press."));
        assert!(dlg.find("scout-invite-turn-on").is_some());
        assert!(dlg.find("scout-invite-not-now").is_some());
        assert!(joined.contains("That model is Qwen3 Free through OpenCode."), "{joined}");
        let dialog = scout_element(&dlg, "scout-invite-dialog");
        assert_eq!((dialog.role, dialog.label.as_deref()), ("dialog", Some("Meet Scout")));
    }

    // App.tsx:7901-7905: "through OpenCode" only for OpenCode, ", free" only when the name does not say it.
    #[test]
    fn scouts_model_is_said_with_its_agent_and_what_it_costs() {
        assert_eq!(scout_model_words("opencode", "opencode/space-bunny-free", &[]), "Space Bunny Free through OpenCode");
        assert_eq!(scout_model_words("opencode", "opencode/big-pickle", &[]), "Big Pickle through OpenCode");
        assert_eq!(scout_model_words("antigravity", "flash", &[]), "Gemini 3.8 Flash");
        let own = "own-1a2b3c4d/acme-70b-free";
        locust_core::teammate_tooltip::remember_own_models([("opencode", own, "Acme 70B")]);
        assert_eq!(scout_model_words("opencode", own, &[]), "Acme 70B through OpenCode, free");
    }

    #[test]
    fn hides_meet_scout_invite_when_no_folder_or_no_free_model_or_already_on() {
        let mut s = base_state(false);
        s.teammates.push(Teammate {
            id: "lin".into(),
            name: "Lin".into(),
            role: "Engineer".into(),
            runtime: Some("codex".into()),
            model: None,
            account: None,
            busy: false,
            runs_in: "ask".into(),
            folder: None,
        });
        assert!(!invite_offer_active(&s));

        s.home.folder_path = Some("/tmp/proj".into());
        assert!(!invite_offer_active(&s));

        s.models.insert(
            "opencode".into(),
            vec![engine::Models {
                teammate: None,
                runtime: "opencode".into(),
                model: None,
                effort: None,
                models: vec![Model {
                    id: "opencode/qwen3-free".into(),
                    name: "Qwen 3 Free".into(),
                    efforts: vec![],
                }],
            }],
        );
        assert!(invite_offer_active(&s));

        s.scout.state.as_mut().unwrap().settings.on = true;
        assert!(!invite_offer_active(&s));
    }

    #[test]
    fn shows_the_invite_error_when_turn_on_refuses() {
        let mut s = base_state(false);
        s.scout.invite_open = true;
        s.scout.invite_message = Some("OpenCode could not add Scout.".into());
        let dlg = render_state(s, invite_dlg_el);
        assert!(collect_rt_text(&dlg).contains("OpenCode could not add Scout."));
    }

    // case: are not there while Scout is off, or has nothing to say
    #[test]
    fn dims_scout_cards_into_watching_when_cards_clear() {
        let mut s = base_state(true);
        s.scout.state.as_mut().unwrap().cards = vec![make_card("c1", ScoutUrgency::Soon, "PR ready")];
        let mut rt = render_state(s, home_sec_el);
        assert!(rt.find("scout-cards").is_some());

        rt.update(|st, _| st.scout.state.as_mut().unwrap().cards.clear());
        rt.frame(0.0);
        assert!(rt.find("scout-watching").is_some());
        assert!(rt.find("scout-cards").is_none());

        rt.update(|s, _| {
            let state = s.scout.state.as_mut().unwrap();
            state.settings.on = false;
            state.cards.push(make_card("off", ScoutUrgency::Now, "Do not draw this"));
        });
        rt.frame(0.0);
        assert!(rt.find("scout-card-off").is_none());
        assert!(rt.find("scout-watching").is_none());
    }

    #[test]
    fn shows_look_now_button_in_scout_watching_and_triggers_on_look_now() {
        let s = base_state(true);
        let rt = render_state(s, home_sec_el);
        assert!(rt.find("scout-watching-look-now").is_some());
    }

    #[test]
    fn renders_chip_tones_quote_lines_and_detail_on_a_card() {
        let mut s = base_state(true);
        let mut card = make_card("c1", ScoutUrgency::Soon, "Build status");
        card.fact.detail = Some("Two checks ran".into());
        card.fact.quote = Some("error: flaky test".into());
        card.fact.lines = Some(vec!["unit tests passed".into(), "lint failed".into()]);
        card.fact.chips = Some(vec![
            ScoutChip::new("2 passed", ScoutTone::Green),
            ScoutChip::new("1 failed", ScoutTone::Red),
        ]);
        s.scout.state.as_mut().unwrap().cards = vec![card];
        let rt = render_state(s, home_sec_el);
        let joined = collect_rt_text(&rt);
        for expected in [
            "Two checks ran",
            "error: flaky test",
            "unit tests passed",
            "lint failed",
            "2 passed",
            "1 failed",
        ] {
            assert!(joined.contains(expected), "missing {expected}");
        }
    }

    #[test]
    fn shows_looked_line_on_scout_team_card_when_on_team_and_clear_with_look_now_eye_button() {
        let mut s = base_state(true);
        s.scout.now_ms = Some(
            chrono::DateTime::parse_from_rfc3339("2026-04-12T10:05:00.000Z")
                .unwrap()
                .timestamp_millis(),
        );
        let st = s.scout.state.as_mut().unwrap();
        st.settings.teammate_id = Some("scout-tm".into());
        st.last_look_at = Some("2026-04-12T10:00:00.000Z".into());
        s.teammates.push(Teammate {
            id: "scout-tm".into(),
            name: "Scout".into(),
            role: "Scout".into(),
            runtime: Some("opencode".into()),
            model: Some("opencode/qwen3-free".into()),
            account: None,
            busy: false,
            runs_in: "ask".into(),
            folder: None,
        });
        assert!(home_section(&s, &Look::new(true)).is_none());
        let (line, looking) = looked_line_for_teammate(&s, "scout-tm").unwrap();
        assert!(!looking);
        assert_eq!(line, "Looked 5 min ago · all clear");
    }

    // --- 1:1 ports of `a-week-with-scout-is-one-card.test.tsx` (2 cases) ---

    #[test]
    fn renders_your_week_card_with_weekly_lines_and_tune_action_button() {
        let mut s = base_state(true);
        let mut card = make_card("week:1", ScoutUrgency::Soon, "Quiet week: 14 looks, 1 card.");
        card.fact.lines = Some(vec!["Checks stayed green.".into()]);
        card.fact.tune = Some(ScoutTune {
            label: "Stop watching checks".into(),
            watch_off: Some(ScoutWatchKey::Check),
            every_minutes: None,
        });
        s.scout.state.as_mut().unwrap().cards = vec![card];
        let rt = render_state(s, home_sec_el);
        let joined = collect_rt_text(&rt);
        assert!(joined.contains("Your week"));
        assert!(joined.contains("Quiet week: 14 looks, 1 card."));
        assert!(joined.contains("Checks stayed green."));
        assert!(joined.contains("Stop watching checks"));
        assert!(rt.find("scout-tune-week:1").is_some());
    }

    #[test]
    fn pressing_tune_button_on_your_week_card_calls_tune() {
        let root = std::env::temp_dir().join(format!("scout-tune-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let st = store::Store::new(root.join("n"), root.join("e")).unwrap();
        let mut week = make_card("week:2", ScoutUrgency::Soon, "Quiet week");
        week.fact.tune = Some(ScoutTune {
            label: "Stop watching checks".into(),
            watch_off: Some(ScoutWatchKey::Check),
            every_minutes: None,
        });
        let seed = serde_json::json!({
            "settings": { "on": true },
            "cards": [week.to_json(true)],
        });
        std::fs::create_dir_all(st.root()).unwrap();
        std::fs::write(
            st.root().join("scout.json"),
            serde_json::to_string_pretty(&seed).unwrap(),
        )
        .unwrap();
        let host = ScoutHost::start(st.clone());
        let updated = host.scout.tune("week:2");
        assert!(!updated.settings.watches.check);
        assert!(updated.cards.is_empty());
        drop(host);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn job127_draw_week(week: &locust_core::scout::types::ScoutWeek, every_minutes: u32, dark: bool) -> Runtime<State> {
        let mut s = base_state(true);
        let state = s.scout.state.as_mut().unwrap();
        state.cards.push(locust_core::scout::types::card_of(
            locust_core::scout::types::week_fact(week, every_minutes, state.settings.watches),
            "card_week",
            chrono::DateTime::parse_from_rfc3339("2026-10-29T13:00:00Z").unwrap(),
            false,
        ));
        let _fonts = rune::text::with_families("Figtree", "Geist Mono");
        let mut rt = Runtime::new(s, home_sec_el_in_theme, (960.0, 900.0), Env::new(dark, 1.0));
        rt.frame(0.0);
        rt
    }

    // apps/desktop/src/renderer/src/a-week-with-scout-is-one-card.test.tsx:20
    // case: is one card, its lines under its sentence, its one suggestion as its button
    #[test]
    fn a_week_draws_one_card_with_its_two_ordered_bullets_and_primary_tune() {
        use locust_core::scout::types::{ScoutWeekWatch, empty_week};
        let mut week = empty_week("2026-10-22");
        week.looks = 410;
        week.asked = 6;
        week.dismissed = 4;
        week.github = ScoutWeekWatch { raised: 4, used: 0, dismissed: 4 };
        for dark in [true, false] {
            let rt = job127_draw_week(&week, 10, dark);
            let els = rt.elements();
            let line = |words: &str| {
                let matches: Vec<_> = els.iter().filter(|e| e.text.as_deref() == Some(words)).collect();
                assert_eq!(matches.len(), 1, "expected one visible {words}");
                assert!(matches[0].visible[3] > 0.0, "the card must not be clipped");
                matches[0]
            };
            let title = line("Your week");
            let summary = line("This week: 410 looks, 6 of them read by its model.");
            let first = line("It raised 4 cards. You dismissed 4.");
            let second = line("You dismissed all 4 GitHub cards and sent none on.");
            assert!(title.rect[1] < summary.rect[1] && summary.rect[1] < first.rect[1] && first.rect[1] < second.rect[1]);
            let first_item = &els[first.parent.expect("first evidence item")];
            let second_item = &els[second.parent.expect("second evidence item")];
            let list = &els[first_item.parent.expect("common evidence list")];
            assert_eq!((first_item.role, second_item.role, list.role), ("listitem", "listitem", "list"));
            assert_eq!(first_item.parent, second_item.parent);
            assert_eq!(first.text_color, Some(Look::new(dark).c("text-primary")));
            assert_eq!(second.text_color, first.text_color);
            let tune = scout_element(&rt, "scout-tune-card_week");
            let dismiss = scout_element(&rt, "scout-dismiss-card_week");
            assert_eq!(tune.label.as_deref(), Some("Stop watching GitHub"));
            assert_eq!(dismiss.label.as_deref(), Some("Dismiss"));
            assert_eq!(tune.fill, Look::new(dark).c("primary-bg"));
            assert!(second.rect[1] < tune.rect[1] && tune.rect[0] < dismiss.rect[0]);
        }
    }

    // apps/desktop/src/renderer/src/a-week-with-scout-is-one-card.test.tsx:29
    // case: has no button but Dismiss when there is nothing to change
    #[test]
    fn a_week_that_needs_no_change_draws_the_receipt_and_only_dismiss() {
        use locust_core::scout::types::{ScoutWeekWatch, empty_week};
        let mut week = empty_week("2026-10-22");
        week.looks = 40;
        week.sent = 2;
        week.teammates = ScoutWeekWatch { raised: 2, used: 2, dismissed: 0 };
        for dark in [true, false] {
            let rt = job127_draw_week(&week, 30, dark);
            let els = rt.elements();
            assert!(els.iter().any(|e| e.text.as_deref() == Some("It raised 2 cards. You sent 2 on.") && e.visible[3] > 0.0));
            let buttons: Vec<_> = els.iter().filter(|e| e.role == "button").filter_map(|e| e.label.as_deref()).collect();
            assert_eq!(buttons, ["Dismiss"]);
        }
    }

    fn quiet_week_home(every_minutes: u32, dark: bool) -> State {
        use locust_core::scout::types::{card_of, empty_week, week_fact};
        let mut s = base_state(true);
        crate::home_panel::home_reference_scene(&mut s);
        s.appearance = Some(dark);
        s.scene_live_now_ms = Some(1_790_015_760_000);
        s.scout.now_ms = s.scene_live_now_ms;
        let mut week = empty_week("2026-09-15");
        week.looks = 40;
        let st = s.scout.state.as_mut().unwrap();
        st.settings.every_minutes = every_minutes;
        st.cards.push(card_of(week_fact(&week, every_minutes, st.settings.watches), "card_quiet_week",
            chrono::DateTime::parse_from_rfc3339("2026-09-22T14:35:00Z").unwrap(), false));
        s
    }

    // case: ScoutCards.tsx:119–123,155–157 and shared/scout.ts:805–827 — only the evidence bullets,
    // never the duplicate detail used when Scout's model reads the receipt.
    #[test]
    fn quiet_week_is_said_once_in_the_real_home_card() {
        for dark in [true, false] {
            for minutes in [10, 30] {
                let s = quiet_week_home(minutes, dark);
                let fact = &s.scout.state.as_ref().unwrap().cards[0].fact;
                let lines = fact.lines.as_ref().unwrap().clone();
                assert_eq!(fact.detail.as_deref(), Some(lines.join("\n").as_str()), "keep the receipt for prompt and notification consumers");
                let mut rt = Runtime::with_text(s, crate::view, (1215.0, 1400.0), Env::new(dark, 1.0),
                    rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
                for _ in 0..3 { rt.frame(0.05); }
                let card = scout_element(&rt, "scout-card-card_quiet_week");
                let children = rt.elements();
                let prefix = format!("{}/", card.path);
                let shown: Vec<_> = children.iter().filter(|e| e.path.starts_with(&prefix) && e.visible[3] > 0.0).collect();
                let text: Vec<_> = shown.iter().filter_map(|e| e.text.as_deref()).collect();
                let quiet = "Nothing needed you.";
                let cadence = "Looking every 30 minutes would have found the same, with fewer looks.";
                assert_eq!(text.iter().map(|word| word.matches(quiet).count()).sum::<usize>(), 1, "{text:?}");
                assert_eq!(text.iter().map(|word| word.matches(cadence).count()).sum::<usize>(), usize::from(minutes < 30), "{text:?}");
                assert_eq!(text.iter().filter(|&&word| word == "This week: 40 looks, none of them needing its model.").count(), 1);
                let evidence = scout_element(&rt, "scout-lines-card_quiet_week");
                assert_eq!(evidence.role, "list");
                let rows: Vec<_> = shown.iter().filter(|e| e.role == "listitem").collect();
                assert_eq!(rows.len(), lines.len());
                for (row, line) in rows.into_iter().zip(&lines) {
                    assert!(shown.iter().any(|e| e.path.starts_with(&format!("{}/", row.path))
                        && e.text.as_deref() == Some(line.as_str())), "{line}");
                }
                let buttons: Vec<_> = shown.iter().filter(|e| e.role == "button").filter_map(|e| e.label.as_deref()).collect();
                assert_eq!(buttons, if minutes < 30 { vec!["Look every 30 minutes", "Dismiss"] } else { vec!["Dismiss"] });
            }
        }
    }

    #[test]
    fn scout_does_not_remove_a_detail_just_because_some_of_it_matches() {
        let mut s = base_state(true);
        let a = "The first check passed.";
        let b = "The second check failed.";
        let distinct_details = format!("{a}\nIt failed on main.");
        let mut separate = make_card("separate", ScoutUrgency::Soon, "Two checks ran");
        separate.fact.detail = Some(distinct_details.clone());
        separate.fact.lines = Some(vec![a.into(), b.into()]);
        // An urgent receipt stays a card even with no bullets. A plain Soon notice instead
        // routes to noticed_rows::row_view, which intentionally doesn't mount card detail.
        let mut only_detail = make_card("detail", ScoutUrgency::Now, "Another check ran");
        only_detail.fact.detail = Some(a.into());
        only_detail.fact.lines = Some(vec![]);
        s.scout.state.as_mut().unwrap().cards = vec![separate, only_detail];
        let rt = render_state(s, home_sec_el);
        let elements = rt.elements();
        let child_words = |key: &str| {
            let prefix = format!("{}/", scout_element(&rt, key).path);
            elements.iter().filter(|e| e.path.starts_with(&prefix)).filter_map(|e| e.text.as_deref()).collect::<Vec<_>>()
        };
        assert!(child_words("scout-card-separate").contains(&distinct_details.as_str()));
        assert!(child_words("scout-card-detail").contains(&"Needs you"));
        assert!(child_words("scout-card-detail").contains(&a));
    }

    // case: ScoutCards.tsx:113–127 and shell.css:1891–1895,1924–1937,7087–7093,8235–8242,25109
    // at Electron 3f8b2e0b2. Draw Later, Soon and Now through the real mounted Home.
    #[test]
    fn home_scout_cards_use_electrons_type_evidence_chip_and_weight() {
        let sheet = include_str!("../../../desktop/src/renderer/src/shell.css");
        let rule = |selector: &str, property: &str| {
            sheet.split_once(selector).unwrap().1.split('}').next().unwrap()
                .split_once(property).unwrap().1.split(';').next().unwrap().trim()
        };
        let px = |s: &str| s.trim_end_matches("px").parse::<f32>().unwrap();
        let v = |s: &str| s.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap().to_owned();
        for dark in [true, false] {
            for (urgency, surface_rule, head) in [
                (ScoutUrgency::Later, ".lc-card.is-terminal {", "Your week"),
                (ScoutUrgency::Soon, ".lc-card {", "Your week"),
                (ScoutUrgency::Now, ".lc-card.is-pending {", "Needs you"),
            ] {
                let mut state = quiet_week_home(30, dark);
                state.scout.state.as_mut().unwrap().cards[0].fact.urgency = urgency;
                let mut rt = Runtime::with_text(state, crate::view, (1215.0, 1400.0), Env::new(dark, 1.0),
                    rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
                for _ in 0..3 { rt.frame(0.05); }
                let card = scout_element(&rt, "scout-card-card_quiet_week");
                let elements = rt.elements();
                let prefix = format!("{}/", card.path);
                let item = |word: &str| elements.iter().find(|e| e.path.starts_with(&prefix)
                    && e.text.as_deref() == Some(word)).unwrap();
                let title = item("This week: 40 looks, none of them needing its model.");
                let kind = item(head);
                let stamp = item("Scout · just now");
                let evidence = item("Nothing needed you.");
                let chip_text = item("weekly tune-up");
                let chip = &elements[chip_text.parent.unwrap()];
                let l = Look::new(dark);
                let close = |actual: f32, wanted: f32, which: &str| {
                    assert!((actual - wanted).abs() < 0.65, "{which}: {actual} vs {wanted}");
                };
                assert_eq!(card.fill.hex(), l.c(&v(rule(surface_rule, "background:"))).hex(), "{head} surface");
                assert_eq!(kind.text_color.unwrap().hex(), l.c(if matches!(urgency, ScoutUrgency::Now) {
                    "amber-text"
                } else { "text-primary" }).hex());
                let leading = l.t.raw("leading-prose").parse::<f32>().unwrap();
                close(kind.rect[3], l.t.px(&v(rule(".lc-scoutcard__kind {", "font-size:"))) * leading, "card kind line");
                let ts = l.t.px(&v(rule(".lc-scoutcard__when {", "font-size:")));
                close(stamp.rect[3], ts * leading, "byline height");
                // Geist Mono has a known fixed advance; compare the mounted byline to its length with app fonts.
                let mut mono = Runtime::with_text(ts, |size, _| {
                    row().child(text("Scout · just now").font(rune::TextStyle::new(*size, 400.0).mono()).key("mono"))
                }, (300.0, 80.0), Env::new(dark, 1.0), rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
                mono.frame(0.0);
                close(stamp.rect[2], mono.elements().into_iter().find(|e| e.key.as_deref() == Some("mono")).unwrap().rect[2], "byline mono advance");
                let title_rule = ".lc-scoutcard__said {";
                assert_eq!(rule(title_rule, "font-size:"), "var(--lc-text-prose)");
                close(title.rect[3], crate::look::reading_size::px("standard") * rule(title_rule, "line-height:").parse::<f32>().unwrap(), "summary line");
                close(evidence.rect[0] - title.rect[0], px(rule(".lc-scoutcard__lines {", "padding-left:")), "list text inset");
                close(chip.radius, px(rule(".lc-status {", "border-radius:")), "status pill radius");
                fn ink_right<S: 'static>(runtime: &Runtime<S>, rect: [f32; 4], ink: Color) -> f32 {
                    let [x, y, w, h] = rect;
                    let premul = ink.premul(1.0);
                    runtime.instances.iter()
                        .filter(|instance| {
                            let [ix, iy, iw, ih] = instance.rect;
                            ix >= x - 1.0 && iy >= y - 1.0 && ix + iw <= x + w + 1.0 && iy + ih <= y + h + 1.0
                                && iw > 0.0 && iw < w - 1.0 && ih > 0.0
                                && instance.fill.iter().zip(premul).all(|(a,b)| (*a-b).abs() < 0.001)
                        })
                        .map(|instance| instance.rect[0] + instance.rect[2] - x)
                        .reduce(f32::max).expect("the heading painted its glyphs")
                }
                assert!(!sheet.split_once(title_rule).unwrap().1.split('}').next().unwrap().contains("font-weight:"));
                let want_size = crate::look::reading_size::px("standard");
                let want_weight: f32 = rule(".lc-scoutcard__kind {", "font-weight:").parse().unwrap();
                let kind_size = l.t.px(&v(rule(".lc-scoutcard__kind {", "font-size:")));
                // Use the same installed fonts but lay out independent CSS-weight references. Read
                // pixels' glyph extents, not ElementInfo's text box, which can grow to the card width.
                let mut expected = Runtime::with_text(((), head, kind_size, want_weight, want_size, dark), |item, _| {
                    let look = Look::new(item.5);
                    col().w_full()
                        .child(text(item.1).font(rune::TextStyle::new(item.2, item.3).lh(item.2 * type_::LEADING))
                            .color(look.c(if item.1 == "Needs you" { "amber-text" } else { "text-primary" })).key("kind"))
                        .child(text("This week: 40 looks, none of them needing its model.")
                            .font(rune::TextStyle::new(item.4, 400.0).lh(item.4 * type_::LEADING))
                            .color(look.c("text-primary")).key("summary"))
                }, (700.0, 100.0), Env::new(dark, 1.0), rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
                expected.frame(0.0);
                let reference = expected.elements();
                // Compare the real rendered heading and summary, rather than a declared font token.
                for (actual, reference_key) in [(kind, "kind"), (title, "summary")] {
                    let rect = reference.iter().find(|r| r.key.as_deref() == Some(reference_key)).unwrap().rect;
                    let ink = actual.text_color.unwrap();
                    let reference_ink = ink_right(&expected, rect, ink);
                    assert!((ink_right(&rt, actual.rect, ink) - reference_ink).abs() < 1.0,
                        "Scout {reference_key} uses Electron's weight; glyph advance differs");
                }
                let chip_y = px(rule(".lc-status {", "padding:").split_whitespace().next().unwrap());
                close(chip.rect[3], l.t.px(&v(rule(".lc-status {", "font-size:"))) * rule(".lc-status {", "line-height:").parse::<f32>().unwrap()
                    + 2.0 * (chip_y + chip.border_width), "status pill height");
            }
        }
    }

    #[test]
    #[ignore = "Job 158 capture: LOCUST_JOB158_WEEK_PNG and LOCUST_JOB158_THEME"]
    fn render_job158_quiet_week() {
        let Ok(out) = std::env::var("LOCUST_JOB158_WEEK_PNG") else { return };
        let theme = std::env::var("LOCUST_JOB158_THEME").unwrap_or_else(|_| "dark".into());
        let spec = rune::tooling::AppSpec {
            fonts: crate::look::FONTS,
            families: crate::look::FAMILIES,
            ..rune::tooling::AppSpec::new("Your week", (720.0, 340.0),
                || quiet_week_home(30, std::env::var("LOCUST_JOB158_THEME").as_deref() != Ok("light")),
                |s, cx| {
                    let l = Look::new(cx.system_dark());
                    col().w_full().h_full().padding(20.0).fill(l.c("bg-window")).child(home_section(s, &l).unwrap())
                })
        };
        let app = rune::App::new(spec).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
        let args = ["--snap", &out, "--at", "0.6", "--scale", "1", "--theme", &theme].into_iter().map(str::to_owned).collect();
        rune::tooling::headless(app, rune::tooling::Args::parse_from(args));
    }

    #[test]
    fn a_mounted_scout_invite_does_not_walk_the_catalogue_again() {
        let mut s = State::default();
        s.models.insert("opencode".into(), vec![engine::Models {
            teammate: None, runtime: "opencode".into(), model: None, effort: None,
            models: (0..1000).map(|i| Model {
                id: format!("sample/{i}-free"), name: format!("Choice {i}"), efforts: vec![],
            }).collect(),
        }]);
        let mut rt = render_state(s, invite_dlg_el);
        SCOUT_CANDIDATES.with(|n| n.set(0));
        rt.update(|_, _| {});
        rt.frame(0.0);
        assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("Sample/0 Free"))));
        assert_eq!(SCOUT_CANDIDATES.with(|n| n.replace(0)), 0, "redraw rescanned the Scout catalogue");
        rt.update(|s, _| {
            s.models.remove("opencode");
            s.models.insert("opencode".into(), vec![engine::Models {
                teammate: None, runtime: "opencode".into(), model: None, effort: None,
                models: vec![Model { id: "sample/updated-free".into(), name: "New choice".into(), efforts: vec![] }],
            }]);
        });
        rt.frame(0.0);
        assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("Sample/Updated Free"))));
        assert_eq!(SCOUT_CANDIDATES.with(|n| n.replace(0)), 1, "catalogue edit did not refresh the route");
    }

    #[test]
    fn free_model_selection_prefers_ranked_opencode_free_models() {
        let mut s = State::default();
        s.models.insert(
            "opencode".into(),
            vec![engine::Models {
                teammate: None,
                runtime: "opencode".into(),
                model: None,
                effort: None,
                models: vec![
                    Model {
                        id: "opencode/other-free".into(),
                        name: "Other Free".into(),
                        efforts: vec![],
                    },
                    Model {
                        id: "opencode/qwen3-coder-free".into(),
                        name: "Qwen 3 Coder".into(),
                        efforts: vec![],
                    },
                ],
            }],
        );
        let (route, name) = default_scout_route(&s).unwrap();
        assert_eq!(route.runtime, "opencode");
        assert!(route.model.ends_with("-free"));
        assert!(!name.is_empty());
    }

    // --- 1:1 ports of `a-scout-card-that-needs-you-is-on-the-board.test.tsx` (6 cases) ---

    pub(crate) fn board_test_state(cards: Vec<ScoutCard>, with_asking_mission: bool) -> State {
        let mut s = base_state(true);
        s.scout.state.as_mut().unwrap().settings.teammate_id = Some("tm_scout".into());
        s.scout.state.as_mut().unwrap().cards = cards;
        s.teammates.push(Teammate {
            id: "tm_scout".into(),
            name: "Scout".into(),
            role: "Custom".into(),
            runtime: Some("opencode".into()),
            model: Some("opencode/qwen3-coder-free".into()),
            account: None,
            busy: false,
            runs_in: "ask".into(),
            folder: None,
        });
        s.teammates.push(Teammate {
            id: "tm_wren".into(),
            name: "Wren".into(),
            role: "Code & Migrations".into(),
            runtime: Some("codex".into()),
            model: None,
            account: None,
            busy: false,
            runs_in: "edit".into(),
            folder: None,
        });
        if with_asking_mission {
            s.recent.push(engine::ConversationRow {
                id: "asks".into(),
                teammate: "Wren".into(),
                title: "Rename the invoices".into(),
                started_by: "the person".into(),
                state: "running".into(),
                updated: "2026-10-04T05:58:00.000Z".into(),
            });
            s.home.asks.insert(
                "asks".into(),
                crate::home_panel::BoardAsk {
                    approval_id: "ap_asks".into(),
                    kind: "command".into(),
                    command: Some("git mv invoices old-invoices".into()),
                    where_: None,
                    shown: std::time::Instant::now(),
                },
            );
        }
        s.recent.push(engine::ConversationRow {
            id: "old".into(),
            teammate: "Wren".into(),
            title: "Yesterday".into(),
            started_by: "the person".into(),
            state: "completed".into(),
            updated: "2026-10-03T05:00:00.000Z".into(),
        });
        s
    }

    fn draw_board_dark(s: &State, _cx: &mut Cx<State>) -> El {
        crate::home_panel::board_view(s, &Palette::new(true))
    }

    fn draw_board_light(s: &State, _cx: &mut Cx<State>) -> El {
        crate::home_panel::board_view(s, &Palette::new(false))
    }

    pub(crate) fn board_wait_card_now(with_draft: bool) -> ScoutCard {
        let mut card = make_card(
            "card_now",
            ScoutUrgency::Now,
            "Atlas has waited 25 minutes for your OK.",
        );
        if with_draft {
            card.fact.draft = Some(ScoutDraft {
                teammate_id: "tm_atlas".into(),
                name: "Atlas".into(),
                message: "Go ahead with the migration.".into(),
            });
        }
        card
    }

    #[test]
    fn job231_d_board_scout_long_action_wraps_inside_card() {
        let mut card=board_wait_card_now(true);
        card.fact.draft.as_mut().unwrap().name="A rather long made-up teammate name".into();
        let s=board_test_state(vec![card],false);
        let mut rt=Runtime::new(s,|s,_| {
            let card=&s.scout.state.as_ref().unwrap().cards[0];
            col().w_full().child(board_wait_card(s,card,&Look::new(true)))
        },
            (180.0,800.0),Env::new(true,1.0));
        rt.frame(0.0);
        let send=scout_element(&rt,"board-scout-send-card_now");
        let panel=scout_element(&rt,"board-scout-panel-card_now");
        assert!(send.target[3]>32.0, "{:?}",send.target);
        assert!(send.target[0]+send.target[2]<=panel.target[0]+panel.target[2]+0.5);
    }

    // apps/desktop/src/renderer/src/a-scout-card-that-needs-you-is-on-the-board.test.tsx:55
    // case: sits above the conversation that is waiting, with Scout’s face and the actions Home gives a draft
    #[test]
    fn board_scout_card_sits_above_waiting_conversation_with_actions_and_count() {
        let s = board_test_state(vec![board_wait_card_now(true)], true);
        let rt = render_state(s, draw_board_dark);
        let all = collect_rt_text(&rt);
        let scout_pos = all
            .find("Atlas has waited 25 minutes for your OK.")
            .expect("Scout wait card");
        let conv_pos = all
            .find("Rename the invoices")
            .expect("Waiting conversation card");
        assert!(scout_pos < conv_pos, "Scout wait card must render above waiting conversation");
        assert!(all.contains("Scout"));
        assert!(all.contains("Send to Atlas"));
        assert!(all.contains("Change it first"));
        assert!(all.contains("Dismiss"));
        assert!(all.contains("2 waiting on you"));
        assert!(rt.find("board-needs-you-count").is_some());
        let nodes = rt.elements();
        let open = nodes.iter().find(|e| e.key.as_deref() == Some("board-scout-card_now")).unwrap();
        assert_eq!(open.role, "button");
        assert_eq!(open.label.as_deref(), Some("Atlas has waited 25 minutes for your OK. Scout Needs you"));
        for (key, name) in [
            ("board-scout-send-card_now", "Send to Atlas"),
            ("board-scout-change-card_now", "Change it first"),
            ("board-scout-dismiss-card_now", "Dismiss"),
        ] {
            let button = nodes.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
            assert_eq!(button.label.as_deref(), Some(name));
        }
    }

    // App.tsx:7876–7889 refuses either action when the addressee is no longer on the team.
    #[inline(never)]
    fn missing_scout_recipient_through_board(key: &str) {
        let mut s = board_test_state(vec![board_wait_card_now(true)], false);
        s.demo = true;
        crate::pages::show(&mut s, crate::pages::Page::Board);
        s.draft.replace_text("Unrelated words");
        let mut rt = Box::new(render_state(s, draw_board_dark));
        assert!(!rt.state.teammates.iter().any(|t| t.id == "tm_atlas"));
        for _ in 0..40 { rt.frame(0.05); }
        let (x,y) = rt.find(key).expect("the real Board action");
        let hit = rt.element_at(x,y).expect("action is reachable");
        assert!(hit.key() == Some(key) || hit.path().contains(&format!("/{key}")));
        click_key(&mut rt,key);
        assert!(crate::pages::is(&rt.state,crate::pages::Page::Board), "the missing recipient must not change pages");
        assert_eq!(rt.state.draft.text,"Unrelated words");
        assert!(rt.state.flight.is_none());
        assert!(rt.state.scout.pending_send_card_id.is_none());
        assert!(rt.state.scout.state.as_ref().unwrap().cards.iter().any(|c| c.card_id == "card_now"));
    }

    #[test]
    fn job254_c301_scout_send_to_removed_teammate_stays_on_board() {
        missing_scout_recipient_through_board("board-scout-send-card_now");
    }

    #[test]
    fn job254_c301_scout_change_removed_teammate_stays_on_board() {
        missing_scout_recipient_through_board("board-scout-change-card_now");
    }

    // apps/desktop/src/renderer/src/a-scout-card-that-needs-you-is-on-the-board.test.tsx:67
    // case: offers Dismiss alone when the card has no draft, which is what Home does
    #[test]
    fn board_scout_card_offers_dismiss_alone_without_draft() {
        let s = board_test_state(vec![board_wait_card_now(false)], true);
        let rt = render_state(s, draw_board_dark);
        let all = collect_rt_text(&rt);
        assert!(all.contains("Dismiss"));
        assert!(!all.contains("Send to "));
        assert!(!all.contains("Change it first"));
        assert!(rt.find("board-scout-dismiss-card_now").is_some());
        assert!(rt.find("board-scout-send-card_now").is_none());
        assert!(rt.find("board-scout-change-card_now").is_none());
    }

    // apps/desktop/src/renderer/src/a-scout-card-that-needs-you-is-on-the-board.test.tsx:75
    // case: is a Needs you column of its own when no conversation is waiting, and the board is not quiet
    #[test]
    fn board_scout_card_forms_needs_you_column_when_no_conversation_waits() {
        let s = board_test_state(vec![board_wait_card_now(false)], false);
        let rt = render_state(s, draw_board_dark);
        let all = collect_rt_text(&rt);
        assert!(all.contains("Needs you"));
        assert!(all.contains("Atlas has waited 25 minutes for your OK."));
        assert!(all.contains("1 waiting on you"));
        assert!(!all.contains("all quiet"));
        assert!(all.contains("Yesterday"));
    }

    // apps/desktop/src/renderer/src/a-scout-card-that-needs-you-is-on-the-board.test.tsx:87
    // case: leaves the board as it was when nothing of Scout’s is waiting (control)
    #[test]
    fn board_leaves_column_as_before_when_no_urgent_scout_card_waits() {
        let soon = make_card("card_soon", ScoutUrgency::Soon, "FYI notice");
        let s = board_test_state(vec![soon], true);
        let rt = render_state(s, draw_board_dark);
        let all = collect_rt_text(&rt);
        assert!(rt.find("board-scout-card_soon").is_none());
        assert!(all.contains("1 waiting on you"));
        assert!(all.find("Needs you").unwrap() < all.find("Rename the invoices").unwrap());
    }

    #[test]
    fn board_shows_no_scout_card_while_scout_is_off() {
        // App.tsx: `scoutCards: scout?.settings.on === true ? scout.cards : []`.
        let mut s = board_test_state(vec![board_wait_card_now(true)], true);
        s.scout.state.as_mut().unwrap().settings.on = false;
        let rt = render_state(s, draw_board_dark);
        assert!(rt.find("board-scout-card_now").is_none());
        assert!(collect_rt_text(&rt).contains("1 waiting on you"), "the conversation waiting still counts, Scout's card does not");
    }

    // apps/desktop/src/renderer/src/a-scout-card-that-needs-you-is-on-the-board.test.tsx:100
    // case: wraps its actions inside the column and takes its colour from both themes
    #[test]
    fn board_scout_card_uses_theme_tokens_in_both_dark_and_light_modes() {
        let _families = rune::text::with_families("Figtree", "Geist Mono");
        fn narrow(s: &State, dark: bool) -> El {
            let l = Look::new(dark);
            let card = board_waiting_cards(s)[0];
            // Runtime assigns its root the window box. Bound a child, as a Board column does.
            col().w_full().items_start().child(
                col().w(180.0).child(board_wait_card(s, card, &l)),
            )
        }
        let narrow_dark = render_state(board_test_state(vec![board_wait_card_now(true)], false),
            |s, _| narrow(s, true));
        let narrow_light = render_state(board_test_state(vec![board_wait_card_now(true)], false),
            |s, _| narrow(s, false));
        for (rt, dark) in [(&narrow_dark, true), (&narrow_light, false)] {
            let nodes = rt.elements();
            let elem = |key| nodes.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
            let panel = elem("board-scout-panel-card_now");
            assert!((panel.rect[2] - 180.0).abs() < 0.5, "actual narrow card: {:?}", panel.rect);
            let look = Look::new(dark);
            assert_eq!(panel.fill, look.c("bg-raised"), "shell.css:12066");
            assert_eq!(panel.border, look.c("amber-tint"), "shell.css:12065");
            assert_eq!(panel.border_width, 1.0);
            let send = elem("board-scout-send-card_now");
            let change = elem("board-scout-change-card_now");
            let dismiss = elem("board-scout-dismiss-card_now");
            assert!(dismiss.rect[1] > send.rect[1],
                "at 180pt action buttons wrap: panel {:?}, send {:?}, change {:?}, dismiss {:?}",
                panel.rect, send.rect, change.rect, dismiss.rect);
            for action in [send, change, dismiss] {
                assert!(action.rect[0] >= panel.rect[0] - 0.5);
                assert!(action.rect[0] + action.rect[2] <= panel.rect[0] + panel.rect[2] + 0.5);
            }
        }
        let dark_rt = render_state(
            board_test_state(vec![board_wait_card_now(true)], true),
            draw_board_dark,
        );
        let light_rt = render_state(
            board_test_state(vec![board_wait_card_now(true)], true),
            draw_board_light,
        );
        assert_ne!(
            Look::new(true).c("amber-tint"),
            Look::new(false).c("amber-tint")
        );
        assert!(dark_rt.find("board-scout-card_now").is_some());
        assert!(light_rt.find("board-scout-card_now").is_some());
    }

    // apps/desktop/src/renderer/src/a-scout-card-that-needs-you-is-on-the-board.test.tsx:113
    // case: sends a title-bar row to Home with that card in view, and the Board’s buttons are Home’s
    #[test]
    fn title_bar_scout_menu_opens_home_at_the_requested_card() {
        let mut s = board_test_state(vec![board_wait_card_now(false)], false);
        crate::pages::show(&mut s, crate::pages::Page::Board);
        let mut rt = render_state(s, crate::view);
        // Match window_drive_tests::click: let the anchored menu and its hit tree settle.
        let click_wait = |rt: &mut Runtime<State>, key: &str| {
            for _ in 0..40 {
                rt.frame(0.05);
            }
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} to press"));
            let hit = rt.element_at(x, y).expect("pointer reaches a laid-out target");
            assert!(hit.key() == Some(key) || hit.path().contains(&format!("/{key}")),
                "{key} is covered by {}", hit.path());
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for _ in 0..40 {
                rt.frame(0.05);
            }
        };
        click_wait(&mut rt, "titlebar-needs-you");
        let label = "Scout noticed: Atlas has waited 25 minutes for your OK.";
        let menu_row = rt.elements().into_iter()
            .find(|e| e.role == "menuitem" && e.label.as_deref() == Some(label))
            .expect("the title bar exposes this specific Scout card");
        click_wait(&mut rt, &menu_row.key.unwrap());
        assert!(
            crate::pages::is(&rt.state, crate::pages::Page::Home),
            "the actual menu route enters Home, not only closing its context menu"
        );
        assert_eq!(rt.state.scout.focus_card_id.as_deref(), Some("card_now"));
        assert!(rt.state.row_menu.is_none());
        let card = scout_element(&rt, "scout-card-card_now");
        assert!(card.visible[2] > 0.0 && card.visible[3] > 0.0);
        assert_eq!(card.border_width, 1.5, "Home marks the requested Scout card");
    }

    // ScoutCards.tsx:173-180: the actual Board and title-bar presses centre the requested card.
    #[test]
    fn job205_scout_card_is_centred_on_every_press_but_manual_scroll_wins() {
        let mut cards = vec![
            make_card("first", ScoutUrgency::Now, "Another urgent notice that comes before the target."),
            board_wait_card_now(false),
        ];
        cards.extend((0..8).map(|i| make_card(&format!("other-{i}"), ScoutUrgency::Soon, &format!("Another notice {i}"))));
        let mut s = board_test_state(cards, false);
        s.scout.show_all = true;
        crate::pages::show(&mut s, crate::pages::Page::Board);
        let mut rt = Runtime::new(s, crate::view, (1219.0, 650.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let settle = |rt: &mut Runtime<State>| { for _ in 0..60 { rt.frame(0.05); } };
        let centre_error = |rt: &Runtime<State>| {
            let card = scout_element(rt, "scout-card-card_now");
            let pane = scout_element(rt, "home-pane");
            (card.rect[1] + card.rect[3] / 2.0 - pane.rect[1] - pane.rect[3] / 2.0).abs()
        };
        settle(&mut rt);
        click_key(&mut rt, "board-scout-card_now");
        settle(&mut rt);
        assert!(centre_error(&rt) < 2.0, "Board press centres the card: {}; card {:?}, pane {:?}, column {:?}",
            centre_error(&rt), scout_element(&rt, "scout-card-card_now").rect,
            scout_element(&rt, "home-pane").rect, scout_element(&rt, "home-column").rect);
        for _ in 0..2 {
            let pane = scout_element(&rt, "home-pane").rect;
            rt.wheel(pane[0] + pane[2] / 2.0, pane[1] + pane[3] / 2.0, 5000.0);
            settle(&mut rt);
            assert!(centre_error(&rt) > 20.0, "manual scroll is not pulled back");
            click_key(&mut rt, "titlebar-needs-you");
            settle(&mut rt);
            let label = "Scout noticed: Atlas has waited 25 minutes for your OK.";
            let key = rt.elements().into_iter().find(|e| e.role == "menuitem" && e.label.as_deref() == Some(label))
                .expect("Scout menu item").key.unwrap();
            click_key(&mut rt, &key);
            settle(&mut rt);
            assert!(centre_error(&rt) < 2.0, "title-bar press centres the same card again: {}; card {:?}, pane {:?}",
                centre_error(&rt), scout_element(&rt, "scout-card-card_now").rect, scout_element(&rt, "home-pane").rect);
        }
    }

    #[test]
    fn clicking_board_scout_card_opens_home_with_card_focused() {
        let s = board_test_state(vec![board_wait_card_now(false)], true);
        let mut s = s;
        crate::pages::show(&mut s, crate::pages::Page::Board);
        let mut rt = render_state(s, draw_board_dark);
        click_key(&mut rt, "board-scout-card_now");
        assert!(!crate::pages::is(&rt.state, crate::pages::Page::Board));
        assert!(crate::pages::is(&rt.state, crate::pages::Page::Home));
        assert_eq!(rt.state.scout.focus_card_id.as_deref(), Some("card_now"));
    }

    // --- 1:1 ports of `a-scout-fix-says-where-it-stands.test.tsx` (2 Fix card cases) ---

    #[test]
    fn fix_line_shows_preparing_ready_applied_stale_unfixed_and_held_on_cards() {
        let mut s = base_state(true);
        let variants = [
            (
                "c-prep",
                ScoutFix::Preparing {
                    fix_id: "rt_scoutfix_1".into(),
                    name: "Wren".into(),
                    since: "2026-10-22T12:00:00.000Z".into(),
                },
            ),
            (
                "c-ready",
                ScoutFix::Ready {
                    fix_id: "rt_scoutfix_2".into(),
                    name: "Wren".into(),
                    files: vec![
                        "src/a.rs".into(),
                        "src/b.rs".into(),
                        "src/c.rs".into(),
                        "src/d.rs".into(),
                        "src/e.rs".into(),
                    ],
                    added: Some(3),
                    removed: Some(1),
                    mission_id: "ms_ready".into(),
                },
            ),
            (
                "c-applied",
                ScoutFix::Applied {
                    files: vec!["src/a.rs".into()],
                },
            ),
            (
                "c-stale",
                ScoutFix::Stale {
                    fix_id: "rt_scoutfix_3".into(),
                    name: "Wren".into(),
                    files: vec!["src/a.rs".into()],
                    mission_id: "ms_stale".into(),
                },
            ),
            (
                "c-unfixed",
                ScoutFix::Unfixed {
                    name: "Wren".into(),
                    why: "tests need network".into(),
                    mission_id: Some("ms_unfixed".into()),
                },
            ),
            (
                "c-held",
                ScoutFix::Held {
                    why: "Prepared 2 fixes today; raise the limit in Settings or send a teammate."
                        .into(),
                },
            ),
        ];

        for (cid, fix) in variants {
            let mut card = make_card(cid, ScoutUrgency::Soon, "Check npm test started failing");
            card.fix = Some(fix);
            s.scout.state.as_mut().unwrap().cards = vec![card];
            let rt = render_state(base_clone_with(&s), home_sec_el);
            let words = collect_rt_text(&rt);
            assert!(rt.find(&format!("scout-fix-{cid}")).is_some());
            match cid {
                "c-prep" => {
                    assert!(words.contains("Wren is preparing a fix in a copy of the folder…"));
                    assert!(rt.find("scout-fix-apply-c-prep").is_none());
                }
                "c-ready" => {
                    assert!(words.contains("Fix ready: 5 files changed (+3 \u{2212}1), the check passes."));
                    assert!(words.contains("src/a.rs · src/b.rs · src/c.rs · src/d.rs · and 1 more"));
                    assert!(rt.find("scout-fix-review-c-ready").is_some());
                    assert!(rt.find("scout-fix-apply-c-ready").is_some());
                    assert!(rt.find("scout-fix-skip-c-ready").is_some());
                }
                "c-applied" => {
                    assert!(words.contains(
                        "Applied: 1 file in your folder, beside your own changes. Opening a pull request is yours."
                    ));
                    assert!(rt.find("scout-fix-apply-c-applied").is_none());
                }
                "c-stale" => {
                    assert!(words.contains(
                        "Not applied: the fix was made on an older copy, and you changed that file since."
                    ));
                    assert!(rt.find("scout-fix-review-c-stale").is_some());
                    assert!(rt.find("scout-fix-again-c-stale").is_some());
                }
                "c-unfixed" => {
                    assert!(words.contains("Wren could not prepare a fix: tests need network"));
                    assert!(words.contains("Open it"));
                    assert!(rt.find("scout-fix-review-c-unfixed").is_some());
                    assert!(rt.find("scout-fix-again-c-unfixed").is_some());
                }
                "c-held" => {
                    assert!(words.contains(
                        "Prepared 2 fixes today; raise the limit in Settings or send a teammate."
                    ));
                    assert!(rt.find("scout-fix-again-c-held").is_some());
                }
                _ => unreachable!(),
            }
        }
    }

    fn base_clone_with(src: &State) -> State {
        let mut s = base_state(true);
        s.scout.state = src.scout.state.clone();
        s
    }

    #[test]
    fn hides_draft_while_fix_is_preparing_ready_or_applied_and_reveals_on_stale_or_unfixed() {
        let make_fix_card = |fix: Option<ScoutFix>| {
            let mut card = make_card("c_draft_fix", ScoutUrgency::Now, "Check failed");
            card.fact.draft = Some(ScoutDraft {
                teammate_id: "tm_wren".into(),
                name: "Wren".into(),
                message: "Fix failing test".into(),
            });
            card.fix = fix;
            let mut s = base_state(true);
            s.scout.state.as_mut().unwrap().cards = vec![card];
            s
        };

        for hidden in [
            ScoutFix::Preparing {
                fix_id: "f1".into(),
                name: "Wren".into(),
                since: "2026-10-22T12:00:00.000Z".into(),
            },
            ScoutFix::Ready {
                fix_id: "f1".into(),
                name: "Wren".into(),
                files: vec!["src/a.rs".into()],
                added: Some(1),
                removed: Some(0),
                mission_id: "ms_1".into(),
            },
            ScoutFix::Applied {
                files: vec!["src/a.rs".into()],
            },
        ] {
            let rt = render_state(make_fix_card(Some(hidden)), home_sec_el);
            let words = collect_rt_text(&rt);
            assert!(!words.contains("Drafted for Wren"));
            assert!(rt.find("scout-send-c_draft_fix").is_none());
            assert!(rt.find("scout-draft-c_draft_fix").is_none());
        }

        for visible in [
            None,
            Some(ScoutFix::Unfixed {
                name: "Wren".into(),
                why: "stopped".into(),
                mission_id: None,
            }),
            Some(ScoutFix::Stale {
                fix_id: "f1".into(),
                name: "Wren".into(),
                files: vec!["src/a.rs".into()],
                mission_id: "ms_1".into(),
            }),
        ] {
            let rt = render_state(make_fix_card(visible), home_sec_el);
            let words = collect_rt_text(&rt);
            assert!(words.contains("Drafted for Wren"));
            assert!(rt.find("scout-send-c_draft_fix").is_some());
            assert!(rt.find("scout-draft-c_draft_fix").is_some());
        }
    }

    // --- 1:1 ports of `scout-says-what-needs-you.test.tsx` (2 Part-2b Post card cases) ---

    // case: shows the full reply, editable attribution, Post and Dismiss
    #[test]
    fn comment_answer_post_card_shows_full_reply_editable_attribution_post_and_dismiss() {
        let mut card = make_card("c_post_1", ScoutUrgency::Now, "Ada answered your ask on #212");
        card.fact.post = Some(locust_core::scout::types::ScoutPost {
            repository: "acme/app".into(),
            number: 212,
            message: "Found the race in session reload.\n\nWritten by Ada, a Locust teammate.".into(),
            attempted: None,
            posted_url: None,
            failed: None,
        });
        card.fact.open = Some(ScoutOpen::Conversation {
            mission_id: "m-212".into(),
            label: "Open it".into(),
        });

        let mut s = base_state(true);
        s.scout.state.as_mut().unwrap().cards = vec![card];
        let mut rt = render_state(s, home_sec_el);
        let words = collect_rt_text(&rt);
        assert!(words.contains("Ada answered your ask on #212"));
        assert!(words.contains("Found the race in session reload.\n\nWritten by Ada, a Locust teammate."));
        assert!(words.contains("Post it on #212"));
        assert!(words.contains("Change it first"));
        assert!(words.contains("Dismiss"));
        assert!(!words.contains("Send to "));
        let post=scout_element(&rt,"scout-post-box-c_post_1");
        let l=Look::new(true);
        assert_eq!(post.fill,l.c("bg-terminal"));
        assert_eq!(post.radius,l.t.px("radius-button"));
        let body=rt.elements().into_iter().find(|e|e.text.as_deref()==Some("Found the race in session reload.\n\nWritten by Ada, a Locust teammate.")).unwrap();
        assert_eq!(body.text_color,Some(l.c("text-secondary")));
        assert!((body.target[0]-post.target[0]-9.0).abs()<0.6);
        assert!((body.target[1]-post.target[1]-7.0).abs()<0.6);
        let edit=scout_element(&rt,"scout-post-edit-c_post_1");
        assert!((edit.target[3]-l.ty.control.line_px()-10.0).abs()<0.6);

        click_key(&mut rt, "scout-post-edit-c_post_1");
        assert!(rt.find("scout-post-input-c_post_1").is_some());
        assert!(rt.find("scout-post-keep-c_post_1").is_some());
        assert!(rt.find("scout-post-send-c_post_1").is_none());

        rt.update(|s, _| {
            s.scout
                .post_edits
                .get_mut("c_post_1")
                .unwrap()
                .replace_text("Updated reply text.");
        });
        rt.frame(0.25);
        click_key(&mut rt, "scout-post-keep-c_post_1");
        rt.frame(0.25);
        assert!(rt.find("scout-post-input-c_post_1").is_none());
        let updated_words = collect_rt_text(&rt);
        assert!(updated_words.contains("Updated reply text."));
        assert!(updated_words.contains("Post it on #212"));
    }

    #[test]
    fn an_ask_that_was_sent_but_could_not_be_noted_says_so_on_its_card() {
        let root = std::env::temp_dir().join(format!("scout-not-noted-{}", locust_core::invariants::unique_nanos()));
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("scout.json", &serde_json::json!({"settings":{"on":false},"cards":[
            {"cardId":"c_ask","at":"2026-12-20T12:00:00Z","key":"comment-ask:fixture","urgency":"now","said":"You asked on #2",
             "draft":{"teammateId":"tm_fixture","name":"Ada","message":"Made-up ask."},
             "commentAsk":{"id":"7","repository":"acme/app","number":2,"url":"https://github.com/acme/app/issues/2","message":"Made-up ask."}}
        ]})).unwrap();
        let mut s = base_state(true);
        s.demo = true;
        s.data = Some(store.clone());
        let host = ensure_host(&mut s).unwrap();
        let mut state = host.scout.state_checked().unwrap();
        state.settings.on = true;
        s.scout.state = Some(state);
        std::fs::write(store.root().join("scout.json"), b"damaged").unwrap();
        sent_comment(&mut s, "c_ask".into(), "m_fixture".into(), "tm_fixture".into());
        let rt = render_state(s, home_sec_el);
        let words = collect_rt_text(&rt);
        assert!(words.contains("You asked on #2"), "{words}");
        assert!(words.contains(SENT_NOT_NOTED), "{words}");
        assert!(rt.find("scout-send-c_ask").is_none(), "it went out once, so it is not offered again");
        assert!(rt.find("scout-draft-c_ask").is_none());
        assert!(rt.find("scout-dismiss-c_ask").is_some());
        drop(rt);
        drop(host);
        let _ = std::fs::remove_dir_all(root);
    }

    // case: says when posted or failed and never offers Post again
    #[test]
    fn comment_answer_post_card_says_when_posted_or_failed_and_never_offers_post_again() {
        let mut posted = make_card("c_posted", ScoutUrgency::Now, "Ada answered your ask on #212");
        posted.fact.post = Some(locust_core::scout::types::ScoutPost {
            repository: "acme/app".into(),
            number: 212,
            message: "Reply body".into(),
            attempted: Some(true),
            posted_url: Some("https://github.com/acme/app/issues/212#issuecomment-55".into()),
            failed: None,
        });
        let mut s1 = base_state(true);
        s1.scout.state.as_mut().unwrap().cards = vec![posted];
        let rt1 = render_state(s1, home_sec_el);
        let w1 = collect_rt_text(&rt1);
        assert!(w1.contains("Posted on GitHub."));
        assert!(w1.contains("Open the comment"));
        assert!(!w1.contains("Post it on #212"));
        assert!(!w1.contains("Change it first"));
        assert!(rt1.find("scout-post-open-c_posted").is_some());
        assert!(rt1.find("scout-post-send-c_posted").is_none());
        // At its own width, not across the card (shell.css:7099). ScoutCards.tsx:140 uses
        // lc-control--boxed, so CSS9095–9131 gives 6px padding and the 1px edge per side,
        // not the 12px button padding the previous assertion pinned.
        let open = scout_element(&rt1, "scout-post-open-c_posted").rect;
        let words = rt1.elements().into_iter().find(|e| e.text.as_deref() == Some("Open the comment")).unwrap().rect;
        assert!((open[2] - words[2] - 14.0).abs() < 1.0, "{open:?} around {words:?}");

        let mut failed = make_card("c_failed", ScoutUrgency::Now, "Ada answered your ask on #212");
        failed.fact.post = Some(locust_core::scout::types::ScoutPost {
            repository: "acme/app".into(),
            number: 212,
            message: "Reply body".into(),
            attempted: Some(true),
            posted_url: None,
            failed: Some("GitHub returned 500".into()),
        });
        let mut s2 = base_state(true);
        s2.scout.state.as_mut().unwrap().cards = vec![failed];
        let rt2 = render_state(s2, home_sec_el);
        let w2 = collect_rt_text(&rt2);
        assert!(w2.contains("GitHub returned 500"));
        assert!(!w2.contains("Post it on #212"));
        assert!(!w2.contains("Change it first"));
        assert!(rt2.find("scout-post-send-c_failed").is_none());
    }

    // An ask that went out but could not be noted offers no Send on the board either: a press there would send it twice.
    #[test]
    fn the_board_offers_no_send_for_an_ask_that_went_out_but_could_not_be_noted() {
        let mut s = board_test_state(vec![board_wait_card_now(true)], false);
        s.scout.post_errors.insert("card_now".into(), SENT_NOT_NOTED.to_owned());
        let rt = render_state(s, draw_board_dark);
        assert!(collect_rt_text(&rt).contains("Atlas has waited 25 minutes for your OK."), "the card stays");
        assert!(rt.find("board-scout-send-card_now").is_none(), "it went out once, so it is not offered again");
        assert!(rt.find("board-scout-change-card_now").is_none());
        assert!(rt.find("board-scout-dismiss-card_now").is_some());
    }

    #[test]
    fn dismissing_a_home_card_during_look_now_does_not_lose_the_look_completion() {
        use std::sync::{mpsc, Mutex};
        use std::time::{Duration, Instant};
        #[inline(never)]
        fn draw(s: &State, cx: &mut Cx<State>) -> El {
            if crate::pages::is(s, crate::pages::Page::Settings) {
                col().w_full().h_full().child(crate::scout_setting::section(s, &Palette::new(true), None))
            } else {
                home_sec_el(s, cx)
            }
        }
        let root = std::env::temp_dir().join(format!("scout-look-dismiss-{}", locust_core::invariants::unique_nanos()));
        let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let mut s = base_state(true);
        s.demo = true;
        let card = make_card("c_dismiss_look", ScoutUrgency::Now, "A notice to dismiss");
        s.scout.state.as_mut().unwrap().cards = vec![card];
        let old = s.scout.state.clone().unwrap();
        let mut kept = locust_core::scout::store::Kept::default();
        kept.settings = old.settings.clone();
        kept.cards = old.cards.clone();
        store.save_json("scout.json", &kept.to_json()).unwrap();
        let host = Arc::new(ScoutHost::start_with_scheduler(store.clone(), locust_core::scout::scheduler::FakeScheduler::new(0)));
        s.data = Some(store.clone());
        s.scout.host = Some(host.clone());
        s.scout.host_root = Some(store.root().to_path_buf());
        let (started, began) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        s.scout.look_work_for_test = Some(Arc::new(move || {
            started.send(()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            old.clone()
        }));
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        let mut rt = Box::new(render_state(s, draw));
        click_key(&mut rt, "scout-setting-look-now");
        began.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(rt.state.scout.looking);
        rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Home));
        rt.frame(0.0);
        assert!(rt.accessibility_action("scout-dismiss-c_dismiss_look",rune::accesskit::Action::Click,None),"the card has a reachable Dismiss action");
        rt.frame(0.0);
        let until = Instant::now() + Duration::from_secs(30);
        while rt.state.scout.action_job.is_pending()
            || rt.state.scout.state.as_ref().is_none_or(|st| !st.cards.is_empty())
        {
            rt.update_if(|s, _| poll(s));
            assert!(Instant::now() < until, "dismissal never landed");
            std::thread::yield_now();
        }
        rt.update_if(|s, _| poll(s));
        assert!(rt.state.scout.looking && rt.state.scout.setting_busy, "the dismissal released another owner's controls");
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        while rt.state.scout.look_job.is_some() {
            rt.update_if(|s, _| poll(s));
            assert!(Instant::now() < until, "look never landed");
            std::thread::yield_now();
        }
        assert!(rt.state.scout.state.as_ref().unwrap().cards.is_empty(), "an older look resurrected the dismissed card");
        assert!(!rt.state.scout.looking, "the look's own completion was dropped");
        assert!(!rt.state.scout.setting_busy);
        assert!(host.scout.state_checked().unwrap().cards.is_empty(), "dismissal was kept for a fresh read");
        rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Settings));
        rt.frame(0.0);
        assert!(!rt.accessibility_tree().nodes.into_iter().find(|(_, n)| n.author_id() == Some("scout-setting-look-now")).unwrap().1.is_disabled());
        drop(rt);
        drop(host);
        std::fs::remove_dir_all(root).unwrap();
    }


    #[test]
    fn a_look_receipt_cannot_replace_the_scout_cards_of_a_new_profile() {
        use std::sync::{mpsc, Mutex};
        use std::time::{Duration, Instant};
        fn draw(s: &State, _: &mut Cx<State>) -> El {
            col().w_full().h_full().child(crate::scout_setting::section(s, &Palette::new(true), None))
        }
        let root = std::env::temp_dir().join(format!("scout-look-profile-{}", locust_core::invariants::unique_nanos()));
        let first = store::Store::new(root.join("first"), root.join("old-electron")).unwrap();
        let second = store::Store::new(root.join("second"), root.join("new-electron")).unwrap();
        let mut s = base_state(true);
        s.demo = true;
        let mut kept = locust_core::scout::store::Kept::default();
        kept.settings = s.scout.state.as_ref().unwrap().settings.clone();
        kept.cards = vec![make_card("c_first_profile", ScoutUrgency::Now, "The old profile")];
        first.save_json("scout.json", &kept.to_json()).unwrap();
        kept.cards = vec![make_card("c_second_profile", ScoutUrgency::Now, "The new profile")];
        second.save_json("scout.json", &kept.to_json()).unwrap();
        let owner = Arc::new(ScoutHost::start_with_scheduler(first.clone(), locust_core::scout::scheduler::FakeScheduler::new(0)));
        s.scout.state = Some(owner.scout.state_checked().unwrap());
        let old = s.scout.state.clone().unwrap();
        s.data = Some(first.clone());
        s.scout.host = Some(owner.clone());
        s.scout.host_root = Some(first.root().to_path_buf());
        let (entered, began) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        s.scout.look_work_for_test = Some(Arc::new(move || {
            entered.send(()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            old.clone()
        }));
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        let mut rt = Box::new(render_state(s, draw));
        click_key(&mut rt, "scout-setting-look-now");
        began.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.update(|s, _| s.data = Some(second.clone()));
        let end = Instant::now() + Duration::from_secs(30);
        while rt.state.scout.state.as_ref().is_none_or(|st| st.cards.first().is_none_or(|c| c.card_id != "c_second_profile")) {
            rt.update_if(|s, _| poll(s));
            assert!(Instant::now() < end, "the new profile never loaded");
            std::thread::yield_now();
        }
        release.send(()).unwrap();
        let end = Instant::now() + Duration::from_secs(30);
        while rt.state.scout.look_job.is_some() {
            rt.update_if(|s, _| poll(s));
            assert!(Instant::now() < end, "the old look never answered");
            std::thread::yield_now();
        }
        let state = rt.state.scout.state.as_ref().unwrap();
        assert_eq!(state.cards.iter().map(|c| c.card_id.as_str()).collect::<Vec<_>>(), ["c_second_profile"]);
        assert!(!rt.state.scout.looking && !rt.state.scout.setting_busy);
        drop(rt);
        drop(owner);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_kept_scout_comment_does_not_discard_words_typed_during_its_save() {
        use std::sync::{mpsc, Mutex};
        use std::time::{Duration, Instant};
        let mut s = base_state(true);
        let mut card = make_card("c_edit_held", ScoutUrgency::Now, "A comment is ready");
        card.fact.post = Some(locust_core::scout::types::ScoutPost {
            repository: "fixture/project".into(), number: 1, message: "Draft".into(),
            attempted: None, posted_url: None, failed: None,
        });
        s.scout.state.as_mut().unwrap().cards = vec![card];
        let snapshot = s.scout.state.clone().unwrap();
        let (entered, began) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        s.scout.post_edit_work_for_test = Some(Arc::new(move |_, words| {
            entered.send(words.clone()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            let mut state = snapshot.clone();
            state.cards[0].fact.post.as_mut().unwrap().message = words;
            Ok(state)
        }));
        let mut rt = Box::new(render_state(s, home_sec_el));
        click_key(&mut rt, "scout-post-edit-c_edit_held");
        assert!(rt.accessibility_action("scout-post-input-c_edit_held",rune::accesskit::Action::SetValue,Some(rune::accesskit::ActionData::Value("Draft first".into()))));
        rt.frame(0.0);
        assert_eq!(rt.state.scout.post_edits.get("c_edit_held").unwrap().text,"Draft first");
        assert!(rt.accessibility_action("scout-post-keep-c_edit_held",rune::accesskit::Action::Click,None),"Keep this text has a reachable action");
        rt.frame(0.0);
        let first = began.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(first, "Draft first");
        assert!(rt.accessibility_action("scout-post-input-c_edit_held",rune::accesskit::Action::SetValue,Some(rune::accesskit::ActionData::Value("Draft first second".into()))));
        rt.frame(0.0);
        assert_eq!(rt.state.scout.post_edits.get("c_edit_held").unwrap().text,"Draft first second");
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        while rt.state.scout.state.as_ref().unwrap().cards[0].fact.post.as_ref().unwrap().message != first {
            rt.update_if(|s, _| poll(s));
            assert!(Instant::now() < until, "first save did not land");
            std::thread::yield_now();
        }
        rt.frame(0.0);
        assert_eq!(rt.state.scout.post_edits.get("c_edit_held").map(|e| e.text.as_str()), Some("Draft first second"));
        assert!(rt.find("scout-post-input-c_edit_held").is_some());
        assert!(rt.find("scout-post-send-c_edit_held").is_none());
        assert!(rt.accessibility_action("scout-post-keep-c_edit_held",rune::accesskit::Action::Click,None),"Keep this text has a reachable action");
        rt.frame(0.0);
        assert_eq!(began.recv_timeout(Duration::from_secs(30)).unwrap(), "Draft first second");
        // Same words after two real editing actions still have a newer revision.
        for value in ["Draft first secondx","Draft first second"] {
            assert!(rt.accessibility_action("scout-post-input-c_edit_held",rune::accesskit::Action::SetValue,Some(rune::accesskit::ActionData::Value(value.into()))));
            rt.frame(0.0);
        }
        assert_eq!(rt.state.scout.post_edits["c_edit_held"].text,"Draft first second");
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        while rt.state.scout.action_job.is_pending() {
            rt.update_if(|s, _| poll(s));
            assert!(Instant::now() < until, "same-words save did not finish");
            std::thread::yield_now();
        }
        rt.update_if(|s, _| poll(s));
        rt.frame(0.0);
        assert!(rt.find("scout-post-input-c_edit_held").is_some(), "the later edit revision must survive even with the same words");
        assert!(rt.accessibility_action("scout-post-keep-c_edit_held",rune::accesskit::Action::Click,None));
        rt.frame(0.0);
        assert_eq!(began.recv_timeout(Duration::from_secs(30)).unwrap(), "Draft first second");
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        while rt.state.scout.post_edits.contains_key("c_edit_held") {
            rt.update_if(|s, _| poll(s));
            assert!(Instant::now() < until, "second save did not land");
            std::thread::yield_now();
        }
        rt.frame(0.0);
        assert_eq!(rt.state.scout.state.as_ref().unwrap().cards[0].fact.post.as_ref().unwrap().message, "Draft first second");
        assert!(rt.find("scout-post-send-c_edit_held").is_some());
    }

    // case: says when posted or failed and never offers Post again

    #[test]
    fn a_stale_keep_press_after_dismissing_a_scout_comment_starts_no_save() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let mut s = base_state(true);
        let mut card = make_card("c_edit_stale", ScoutUrgency::Now, "A comment is ready");
        card.fact.post = Some(locust_core::scout::types::ScoutPost {
            repository: "fixture/project".into(), number: 2, message: "Draft".into(),
            attempted: None, posted_url: None, failed: None,
        });
        s.scout.state.as_mut().unwrap().cards = vec![card];
        let count = Arc::new(AtomicUsize::new(0));
        let called = count.clone();
        s.scout.post_edit_work_for_test = Some(Arc::new(move |_, _| {
            called.fetch_add(1, Ordering::Release);
            Err("A stale editor must not save.".into())
        }));
        let mut rt = Box::new(render_state(s, home_sec_el));
        click_key(&mut rt, "scout-post-edit-c_edit_stale");
        // Both callbacks refer to this last mounted frame. Dismiss is the
        // person's first decision, so an old Keep seat cannot save it later.
        assert!(rt.accessibility_action("scout-dismiss-c_edit_stale", rune::accesskit::Action::Click, None));
        assert!(rt.accessibility_action("scout-post-keep-c_edit_stale", rune::accesskit::Action::Click, None));
        rt.frame(0.0);
        assert!(rt.state.scout.state.as_ref().unwrap().cards.is_empty());
        assert!(!rt.state.scout.action_job.is_pending());
        assert_eq!(count.load(Ordering::Acquire), 0);
    }
}
