//! Scout: a teammate that keeps watch, brings morning briefs, weekly tune-ups, and keeps notes.
//!
//! Port of Electron's `main/scout.ts`, `main/scout-folder.ts`, `main/scout-github.ts`,
//! `shared/scout.ts`, and `shared/scout-log.ts`.

pub mod comments;
pub mod fix;
pub mod folder;
pub mod github;
pub mod host;
pub mod log;
pub mod scheduler;
pub mod store;
pub mod types;
pub mod view;

#[cfg(test)]
mod unit_tests;
#[cfg(test)]
mod runner_tests;
#[cfg(test)]
mod brief_tests;
#[cfg(test)]
mod host_tests;
#[cfg(test)]
mod fix_tests;
#[cfg(test)]
mod comment_tests;
#[cfg(test)]
mod scheduler_tests;
#[cfg(test)]
mod shared_owner_tests;
#[cfg(test)]
thread_local!{static BEFORE_SHARED_SCOUT_SAVE:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const{std::cell::RefCell::new(None)};}

use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::{Arc, Mutex, Weak};
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, Duration as ChronoDuration, FixedOffset, Timelike};
use serde_json::Value;

use crate::pull_requests::{FolderPullRequest, PullRequestChecks, PullRequestReview, PullRequestState};

use self::comments::{CommentAnswer, CommentReadResult, CommentTurn, CommentWatch};
use self::fix::{FixApplyResult, ScoutFixOutcome, new_fix_id};
use self::github::{ScoutGithub, ScoutGithubUnread};
use self::log::{
    LogGithubReason, LookEntryInput, SCOUT_LOG_DAYS, ScoutAsideWhy, ScoutHeldAlert, ScoutLogAside,
    ScoutLogEntry, ScoutLogItem, ScoutLogWatch, look_entry, scout_log_brief_in, with_look,
};
use self::scheduler::{RealScheduler, ScoutScheduler};
use self::store::{
    Kept, MAX_LOOK_IDS, MAX_REPEATED, SCOUT_FILE, SCOUT_LOG_FILE, ScoutFiles, SinceBrief,
    load_kept_with, load_log_with,
};
use self::types::{
    AnswerTeammate, BriefCards, BriefCheck, BriefGithubMissed, BriefHeld, BriefPrs, BriefWaiting,
    FailedTurn, FolderCheckResult, LastCheck, MAX_SCOUT_NOTES, MAX_SCOUT_SEEN, PromptTeammate,
    SCOUT_WAIT_MOST_MS, ScoutAnswer, ScoutCard, ScoutChange, ScoutDraft, ScoutFact, ScoutFix,
    ScoutOpen, ScoutOutcome, ScoutSettings, ScoutState, ScoutToday, ScoutUrgency, ScoutWatchKey,
    ScoutWeek, WaitingCard, apply_settings_change, brief_fact, brief_span, card_of, check_facts,
    comment_answer_fact, days_between, empty_week, failed_facts, in_quiet_hours, iso_string,
    notes_from, pull_request_facts, review_facts, scout_answers, scout_day, scout_note_of,
    scout_prompt, waiting_facts, watch_of_key, week_fact, with_new_cards, new_issues, branch_facts,
};

/// How often Scout reads the person's own `/locust` comments on GitHub (`scout.ts` `COMMENT_EVERY_MS`).
pub const COMMENT_EVERY_MS: u64 = 60_000;
/// How often a look waiting for the person's own turn asks again whether it has ended.
pub const WAIT_STEP_MS: u64 = 60_000;
/// A look's turn, past this, no longer keeps its cards waiting.
pub const ANSWER_WAIT_MS: u64 = 3 * 60_000;
/// Free models a look tries after Scout's own, each when the one before it would not answer.
pub const MAX_FALLBACKS: usize = 2;
const WEEK_DAYS: i64 = 7;
const STALE_WEEK_DAYS: i64 = 14;
const OFF_SAYS: &str = "Scout was turned off, so these cards stay in Locust’s words.";
const PUSHED_OUT: &str = "Newer cards took this one's place, so the fix stopped.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoutTeammate {
    pub teammate_id: String,
    pub name: String,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoutRoute {
    pub runtime: String,
    pub model: String,
    pub account: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AskResult {
    Started { mission_id: String, run_id: String },
    Refused(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnswerResult {
    Text(String),
    Failed(String),
}

/// A named look's durable status, never inferred from whether a current running snapshot lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LookStatus {
    /// A dependency without durable ledgers (the older standalone runner seam).
    Unsupported,
    Unknown,
    Running,
    Ended,
    Refused(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BriefRuns {
    pub finished: u32,
    pub failed: u32,
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixPrepareReq {
    pub fix_id: String,
    pub teammate_id: String,
    pub name: String,
    pub command: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TodayCount {
    Looks,
    Asked,
    Fixes,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TurnOnOutcome {
    Ok(ScoutState),
    Refused(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoutLogSnapshot {
    pub entries: Vec<ScoutLogEntry>,
    pub held: Vec<ScoutHeldAlert>,
}

pub trait ScoutDeps: Send + Sync {
    fn files(&self) -> ScoutFiles;
    fn now(&self) -> DateTime<FixedOffset>;
    /// Stand-in clocks retain their fixed offset; the live host resolves the historical local offset.
    fn log_time(&self, at: DateTime<FixedOffset>) -> DateTime<FixedOffset> {
        at.with_timezone(self.now().offset())
    }
    fn github(&self) -> Result<Option<ScoutGithub>, ScoutGithubUnread>;
    fn waiting(&self) -> Result<Vec<WaitingCard>, String>;
    fn failed_turn(&self, mission_id: &str) -> Result<Option<FailedTurn>, String>;
    fn continues_from(&self, _mission_id: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn team(&self) -> Result<Vec<ScoutTeammate>, String>;
    fn ask(&self, teammate_id: &str, prompt: &str, model: Option<&str>) -> AskResult;
    fn stop(&self, run_id: &str);
    fn next_free_model(&self, teammate_id: &str, tried: &[String]) -> Option<String>;
    fn answer_of(&self, mission_id: &str) -> AnswerResult;
    fn look_status(&self, _mission_id: &str) -> LookStatus {
        LookStatus::Unsupported
    }
    fn make_teammate(&self, route: &ScoutRoute) -> Result<String, String>;
    fn teammate_exists(&self, teammate_id: &str) -> Result<bool, String>;
    fn changed(&self, _state: &ScoutState) {}
    fn notify(&self, _card: &ScoutCard) {}
    fn raised(&self, _cards: &[ScoutCard]) {}
    fn answer_wait_ms(&self) -> u64 {
        ANSWER_WAIT_MS
    }
    fn folder_mark(&self) -> Option<String> {
        None
    }
    fn run_check(&self) -> Option<FolderCheckResult> {
        None
    }
    fn has_check_support(&self) -> bool {
        false
    }
    /// The project the folder check runs in, and a fix is made from.
    fn workspace_id(&self) -> Option<String> {
        None
    }
    fn folder_busy(&self) -> bool {
        false
    }
    fn person_busy(&self) -> bool {
        false
    }
    fn brief_facts(&self, _since: &str, _looks: &[String]) -> Option<BriefRuns> {
        None
    }
    fn held_alerts(&self, _since_ms: i64) -> Vec<ScoutHeldAlert> {
        Vec::new()
    }
    fn held_alerts_checked(&self,since_ms:i64)->Result<Vec<ScoutHeldAlert>,String>{Ok(self.held_alerts(since_ms))}
    fn has_fixes(&self) -> bool {
        false
    }
    fn fix_prepare(&self, _req: &FixPrepareReq) -> ScoutFixOutcome {
        ScoutFixOutcome::Unfixed {
            why: "Fixes are not wired.".into(),
            mission_id: None,
        }
    }
    fn fix_apply(&self, _fix_id: &str) -> FixApplyResult {
        FixApplyResult::Gone
    }
    /// Refuse a definitely wrong folder before admitting Apply. The
    /// actual copy writer verifies the same authority again at write time.
    fn fix_check_folder(&self,_fix_id:&str,_folder:&std::path::Path)->Result<(),String>{Ok(())}
    /// Whether Apply would be refused before it writes anything. It compares the whole copy, so it is
    /// asked before Scout's file is held.
    fn fix_ready_to_apply(&self,_fix_id:&str,_folder:&std::path::Path)->Result<(),String>{Ok(())}
    /// Apply only to the folder named by this checked action.
    fn fix_apply_in(&self,_fix_id:&str,_folder:&std::path::Path)->Result<FixApplyResult,String>{
        Err("The fix's folder could not be checked.".into())
    }
    fn fix_discard(&self, _fix_id: &str) {}
    fn fix_stop(&self, _why: &str) {}
    fn on_fix_run_ended(&self, _mission_id: &str) {}
    fn reconcile_fix_ends(&self) {}
    fn has_comments(&self) -> bool {
        false
    }
    fn read_comments(
        &self,
        watch: &CommentWatch,
        _team: &[ScoutTeammate],
        _at: &str,
    ) -> CommentReadResult {
        CommentReadResult {
            watch: watch.clone(),
            facts: Vec::new(),
        }
    }
    fn last_teammate(&self) -> Option<String> {
        None
    }
    fn post_comment(&self, _repository: &str, _number: u64, _message: &str) -> Result<String, String> {
        Err("Posting comments is not wired.".to_owned())
    }
    fn comment_answer(&self, _mission_id: &str) -> Option<CommentAnswer> {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingLook {
    teammate_id: String,
    prompt: String,
    card_ids: Vec<String>,
    team: Vec<ScoutTeammate>,
    run_id: String,
    tried: Vec<String>,
    at: DateTime<FixedOffset>,
    deadline_ms: i64,
    stop_requested: bool,
    // A failed look has one owner of its replacement admission. If that
    // answer is lost, a reopened desktop must never start it again.
    retrying: bool,
    expires_handle: Option<u64>,
}

impl PendingLook {
    fn to_json(&self) -> Value {
        serde_json::json!({
            "teammateId": self.teammate_id,
            "prompt": self.prompt,
            "cardIds": self.card_ids,
            "team": self.team.iter().map(|m| serde_json::json!({"id":m.teammate_id,"name":m.name,"role":m.role})).collect::<Vec<_>>(),
            "runId": self.run_id,
            "tried": self.tried,
            "at": self.at.to_rfc3339(),
            "deadlineMs": self.deadline_ms,
            "stopRequested": self.stop_requested,
            "retrying": self.retrying
        })
    }

    fn from_json(value: &Value) -> Option<Self> {
        let strings = |key: &str| value[key].as_array()?.iter()
            .map(|x| x.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>();
        let run_id = value["runId"].as_str()?.to_owned();
        if !crate::ledger::safe_id(&run_id) { return None; }
        let team = value["team"].as_array()?.iter().map(|m| Some(ScoutTeammate {
            teammate_id: m["id"].as_str()?.to_owned(), name: m["name"].as_str()?.to_owned(),
            role: m["role"].as_str()?.to_owned(),
        })).collect::<Option<Vec<_>>>()?;
        Some(Self {
            teammate_id: value["teammateId"].as_str()?.to_owned(),
            prompt: value["prompt"].as_str()?.to_owned(),
            card_ids: strings("cardIds")?, team, run_id, tried: strings("tried")?,
            at: DateTime::parse_from_rfc3339(value["at"].as_str()?).ok()?,
            deadline_ms: value["deadlineMs"].as_i64()?,
            stop_requested: value["stopRequested"].as_bool().unwrap_or(false),
            retrying: value["retrying"].as_bool().unwrap_or(false),
            expires_handle: None,
        })
    }
}

struct EngineState {
    kept: Option<Kept>,
    checked_owner: bool,
    save_to_disk: bool,
    look_log: Option<Vec<ScoutLogEntry>>,
    looking: bool,
    failed_since: Vec<FailedTurn>,
    pending: HashMap<String, PendingLook>,
    owned_looks: HashSet<String>,
    restored_pending: bool,
    timer_handle: Option<u64>,
    comment_timer_handle: Option<u64>,
    first_look_handle: Option<u64>,
    deferred_handle: Option<u64>,
    held_comments: Vec<ScoutFact>,
    held_comment_watch: Option<CommentWatch>,
    fixing_fix_id: Option<String>,
}

impl EngineState {
    fn new() -> Self {
        Self {
            kept: None,
            checked_owner: false,
            save_to_disk: true,
            look_log: None,
            looking: false,
            failed_since: Vec::new(),
            pending: HashMap::new(),
            owned_looks: HashSet::new(),
            restored_pending: false,
            timer_handle: None,
            comment_timer_handle: None,
            first_look_handle: None,
            deferred_handle: None,
            held_comments: Vec::new(),
            held_comment_watch: None,
            fixing_fix_id: None,
        }
    }
}

struct GatherResult {
    facts: Vec<ScoutFact>,
    prs: Vec<FolderPullRequest>,
    folder_mark: Option<String>,
    last_check: Option<LastCheck>,
    github_read: bool,
    github_why: Option<ScoutGithubUnread>,
    check_stale: bool,
    next_comments: Option<CommentWatch>,
    repeated: Vec<String>,
    aside: Vec<ScoutLogAside>,
    /// The failed turns this look read, by conversation: let go only once the look is saved.
    failed_read: Vec<String>,
}

pub struct Scout {
    away: Mutex<Option<std::sync::Weak<crate::scout_away::ScoutAway>>>,
    deps: Arc<dyn ScoutDeps>,
    scheduler: Arc<dyn ScoutScheduler>,
    state: Mutex<EngineState>,
    write_lock: Mutex<()>,
    fix_actions: Mutex<()>,
    log_write_lock: Mutex<()>,
    comment_read_lock: Mutex<()>,
    disposed: AtomicBool,
}

fn counted(was: Option<&ScoutToday>, at: DateTime<FixedOffset>, kind: TodayCount) -> ScoutToday {
    let day = scout_day(at);
    let mut next = match was {
        Some(prev) if prev.day == day => prev.clone(),
        _ => ScoutToday {
            day,
            looks: 0,
            asked: 0,
            fixes: None,
        },
    };
    match kind {
        TodayCount::Looks => next.looks += 1,
        TodayCount::Asked => next.asked += 1,
        TodayCount::Fixes => next.fixes = Some(next.fixes.unwrap_or(0) + 1),
    }
    next
}

fn week_counted(was: Option<&ScoutWeek>, at: DateTime<FixedOffset>, asked: bool) -> ScoutWeek {
    let mut next = was.cloned().unwrap_or_else(|| empty_week(&scout_day(at)));
    if asked {
        next.asked += 1;
    } else {
        next.looks += 1;
    }
    next
}

fn week_raised(mut week: ScoutWeek, facts: &[ScoutFact]) -> ScoutWeek {
    for fact in facts {
        if let Some(watch) = watch_of_key(&fact.key) {
            week.watch_mut(watch).raised += 1;
        }
    }
    week
}

fn look_tallied(
    was: Option<&SinceBrief>,
    github_missed: bool,
    raised_facts: &[ScoutFact],
    repeated_keys: &[String],
) -> SinceBrief {
    let mut next = was.cloned().unwrap_or_default();
    for fact in raised_facts {
        match watch_of_key(&fact.key) {
            Some(ScoutWatchKey::Github) => next.raised.github += 1,
            Some(ScoutWatchKey::Teammates) => next.raised.teammates += 1,
            _ if fact.key.starts_with("comment") => next.raised.comments += 1,
            _ => {}
        }
    }
    for key in repeated_keys {
        if !next.repeated.contains(key) {
            next.repeated.push(key.clone());
        }
    }
    if next.repeated.len() > MAX_REPEATED {
        let start = next.repeated.len() - MAX_REPEATED;
        next.repeated.drain(..start);
    }
    next.looks += 1;
    if github_missed {
        next.github_missed += 1;
    }
    next
}

fn off_of(settings: &ScoutSettings) -> Vec<ScoutLogWatch> {
    let mut out = Vec::new();
    if !settings.watches.github {
        out.push(ScoutLogWatch::Github);
    }
    if !settings.watches.comments {
        out.push(ScoutLogWatch::Comments);
    }
    if !settings.watches.teammates {
        out.push(ScoutLogWatch::Teammates);
    }
    if !settings.watches.check {
        out.push(ScoutLogWatch::Check);
    }
    out
}

fn new_card_id() -> String {
    format!("card_{}", crate::invariants::unique_nanos())
}

struct LookingGuard<'a> {
    scout: &'a Scout,
}

impl Drop for LookingGuard<'_> {
    fn drop(&mut self) {
        self.scout
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .looking = false;
    }
}

// scout.ts:986–998: say this in the durable reservation before the child.
const POST_UNCONFIRMED: &str = "Posting has not been confirmed. Check GitHub before posting again.";

fn recover_unanswered_posts(kept:&mut Kept) {
    // This receipt is read from disk on a new owner, not the live card
    // while its post is still out. The durable attempted bit remains:
    // neither a panic nor a close between sending and recording can
    // turn the comment back into a retryable draft.
    for card in &mut kept.cards {
        if let Some(post)=card.fact.post.as_mut()
            && post.attempted==Some(true) && post.posted_url.is_none() && post.failed.is_none()
        {
            post.failed=Some(POST_UNCONFIRMED.into());
        }
    }
}

/// The phone uses the same exact retained look ids as Scout's view, not
/// the broad `scout` origin kind (which also describes its fix turns).
/// Missing owner receipt falls back to Electron; unreadable is unknown.
pub(crate) fn phone_look_ids(store: &crate::store::Store) -> Result<Vec<String>, String> {
    const REFUSED: &str = "Scout's saved looks could not be read.";
    for path in [store.root().join(SCOUT_FILE), store.electron().join(SCOUT_FILE)] {
        let Some(record) = self::store::checked_receipt(&path, 8 * 1024 * 1024).map_err(|_| REFUSED)? else { continue; };
        if !record.is_object() { return Err(REFUSED.into()); }
        let Some(ids) = record.get("lookIds") else { return Ok(Vec::new()); };
        let rows = ids.as_array().ok_or(REFUSED)?;
        if rows.iter().any(|row| !row.as_str().is_some_and(|id| !id.is_empty())) { return Err(REFUSED.into()); }
        return Ok(rows.iter().skip(rows.len().saturating_sub(MAX_LOOK_IDS))
            .map(|row| row.as_str().unwrap().to_owned()).collect());
    }
    Ok(Vec::new())
}

impl Scout {
    pub fn new(deps: Arc<dyn ScoutDeps>) -> Arc<Self> {
        let scheduler = RealScheduler::new();
        Self::with_scheduler(deps, scheduler)
    }

    pub fn with_scheduler(deps: Arc<dyn ScoutDeps>, scheduler: Arc<dyn ScoutScheduler>) -> Arc<Self> {
        Arc::new(Self {
            deps,
            scheduler,
            state: Mutex::new(EngineState::new()),
            write_lock: Mutex::new(()),
            fix_actions: Mutex::new(()),
            log_write_lock: Mutex::new(()),
            comment_read_lock: Mutex::new(()),
            away: Mutex::new(None),
            disposed: AtomicBool::new(false),
        })
    }

    fn load(&self) -> Kept {
        if let Some(kept) = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .kept
            .clone()
        {
            return kept;
        }
        let files = self.deps.files();
        let now = self.deps.now();
        let sched = &self.scheduler;
        let mut loaded = load_kept_with(&files, now, |p| fs::read_to_string(p), |d| sched.retry_sleep(d));
        recover_unanswered_posts(&mut loaded.kept);
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = &st.kept {
            return existing.clone();
        }
        st.save_to_disk = loaded.save_to_disk;
        st.kept = Some(loaded.kept.clone());
        loaded.kept
    }

    /// Disk is the authority for each transaction. The window may keep its
    /// last known drawing, but never use that drawing's copy as write authority.
    fn refresh_reading(&self, mut fresh: Kept) -> Kept {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for card in &mut fresh.cards {
            let pending = fresh.pending_looks.values().any(|look| !look.retrying && look.card_ids.contains(&card.card_id));
            // A newly raised card is shown as reading before the ask has
            // returned its mission address. Preserve that *local* transient
            // bit only while its durable card is still exactly the same.
            let before_address = st.kept.as_ref().is_some_and(|old| {
                !old.pending_looks.values().any(|look| look.card_ids.contains(&card.card_id))
                    && old.cards.iter().any(|was| was.card_id == card.card_id && was.reading
                        && was.to_json(false) == card.to_json(false))
            });
            card.reading = pending || before_address;
        }
        fresh
    }

    fn current_for_work(&self)->Option<Kept>{
        let _local=self.write_lock.lock().unwrap_or_else(|e|e.into_inner());
        match self.checked_kept(){
            Ok(kept)=>{
                let mut fresh=self.refresh_reading(kept);
                recover_unanswered_posts(&mut fresh);
                let mut st=self.state.lock().unwrap_or_else(|e|e.into_inner());
                st.save_to_disk=true;
                st.kept=Some(fresh.clone());
                Some(fresh)
            }
            Err(_)=>{
                let checked=self.state.lock().unwrap_or_else(|e|e.into_inner()).checked_owner;
                if checked{None}else{Some(self.load())}
            }
        }
    }

    fn mutate<F>(&self, change: F) -> ScoutState
    where
        F: FnOnce(&Kept) -> Kept,
    {
        self.try_mutate(|latest| Ok(change(latest)), false).unwrap_or_else(|_| self.state())
    }

    fn try_mutate<F>(&self, change: F, must_write: bool) -> Result<ScoutState, String>
    where
        F: FnOnce(&Kept) -> Result<Kept, String>,
    {
        const REFUSED: &str = "Scout could not save to its own file, so nothing was posted.";
        // Legacy standalone callers can still recover a corrupt file by
        // moving it aside, and can keep an initially unreadable file's
        // changes in memory. The mounted/checking owner never takes that
        // fallback and never saves over an unknown receipt.
        if !must_write { let _ = self.load(); }
        let local = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let memory_only = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            !must_write && !st.checked_owner && !st.save_to_disk
        };
        let files = self.deps.files();
        let disk = if memory_only { None } else { Some(files.gate(SCOUT_FILE, false).map_err(|_| REFUSED)?) };
        let current = if memory_only {
            self.state.lock().unwrap_or_else(|e|e.into_inner()).kept.clone().ok_or(REFUSED)?
        } else {
            // Keep the process-shared lock through this exact read, decision,
            // and durable replacement: neither window's held copy can win.
            {
                let mut latest=self.refresh_reading(self.checked_kept().map_err(|_| REFUSED)?);
                recover_unanswered_posts(&mut latest);
                latest
            }
        };
        let next = change(&current)?;
        if disk.is_some() {
            #[cfg(test)]
            BEFORE_SHARED_SCOUT_SAVE.with(|hook|{
                let callback=hook.borrow_mut().take();
                if let Some(callback)=callback{callback();}
            });
            let path = files.scout_path().map_err(|_| REFUSED)?;
            files.save_json_atomic(&path, SCOUT_FILE, &next.to_json()).map_err(|_| REFUSED)?;
        }
        let state = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if disk.is_some() { st.save_to_disk = true; }
            let state = next.state(self.deps.now());
            st.kept = Some(next);
            state
        };
        drop(disk);
        drop(local);
        self.deps.changed(&state);
        Ok(state)
    }

    fn load_log(&self) -> Vec<ScoutLogEntry> {
        if let Some(log) = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .look_log
            .clone()
        {
            return log;
        }
        let files = self.deps.files();
        let (entries, _) = load_log_with(&files, |p| fs::read_to_string(p));
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = &st.look_log {
            return existing.clone();
        }
        st.look_log = Some(entries.clone());
        entries
    }

    fn checked_log(&self) -> Result<Vec<ScoutLogEntry>,String>{
        const BAD:&str="Scout’s look record could not be read.";
        let path=match self.deps.files(){
            ScoutFiles::Store(store)=>store.root().join(SCOUT_LOG_FILE),
            ScoutFiles::Paths{log_file,..}=>log_file.ok_or(BAD)?,
        };
        match self::store::checked_receipt(&path,8*1024*1024).map_err(|_|BAD)?{
            None=>Ok(Vec::new()),
            Some(value)=>{
                let count=value.as_array().ok_or(BAD)?.len();
                let entries=crate::scout::log::scout_log_from(&value);
                if entries.len()!=count{return Err(BAD.into());}
                Ok(entries)
            }
        }
    }

    fn log_look(&self, entry: ScoutLogEntry) {
        let _ = self.load_log();
        let _local = self.log_write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let files = self.deps.files();
        let path = files.log_path().ok().flatten();
        let disk = if path.is_some(){
            let Ok(gate)=files.gate(SCOUT_LOG_FILE,false) else {return;};
            Some(gate)
        } else {None};
        let current = if disk.is_some(){
            let Ok(entries)=self.checked_log() else {return;};
            entries
        }else{
            self.state.lock().unwrap_or_else(|e|e.into_inner()).look_log.clone().unwrap_or_default()
        };
        if entry.away && current.contains(&entry) {return;}
        let next=with_look(&current,entry,self.deps.now());
        if let Some(path)=path {
            let value=Value::Array(next.iter().map(ScoutLogEntry::to_json).collect());
            if files.save_json_atomic(&path,SCOUT_LOG_FILE,&value).is_err(){return;}
        }
        self.state.lock().unwrap_or_else(|e|e.into_inner()).look_log=Some(next);
        drop(disk);
    }

    fn held_in_log(&self) -> Vec<ScoutHeldAlert> {
        let since_ms = self.deps.now().timestamp_millis() - SCOUT_LOG_DAYS * 86_400_000;
        self.deps.held_alerts(since_ms)
    }

    fn restart(self: &Arc<Self>, settings: &ScoutSettings) {
        let (prev_timer, prev_comment_timer) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            (st.timer_handle.take(), st.comment_timer_handle.take())
        };
        if let Some(h) = prev_timer {
            self.scheduler.clear(h);
        }
        if let Some(h) = prev_comment_timer {
            self.scheduler.clear(h);
        }
        if !self.disposed.load(Ordering::SeqCst)
            && settings.on
            && settings.teammate_id.is_some()
        {
            let weak: Weak<Self> = Arc::downgrade(self);
            let h = self.scheduler.schedule(
                u64::from(settings.every_minutes) * 60_000,
                Box::new(move || {
                    if let Some(me) = weak.upgrade() {
                        me.due(None);
                    }
                }),
            );
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if self.disposed.load(Ordering::SeqCst) {
                self.scheduler.clear(h);
            } else {
                st.timer_handle = Some(h);
            }
        }
        if !self.disposed.load(Ordering::SeqCst)
            && settings.on
            && settings.teammate_id.is_some()
            && settings.watches.comments
            && self.deps.has_comments()
        {
            let weak: Weak<Self> = Arc::downgrade(self);
            let ch = self.scheduler.schedule(
                COMMENT_EVERY_MS,
                Box::new(move || {
                    if let Some(me) = weak.upgrade() {
                        me.comments_now();
                    }
                }),
            );
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if self.disposed.load(Ordering::SeqCst) {
                self.scheduler.clear(ch);
            } else {
                st.comment_timer_handle = Some(ch);
            }
        }
    }

    pub fn comments_now(self: &Arc<Self>) {
        if self.disposed.load(Ordering::SeqCst) || !self.deps.has_comments() {
            return;
        }
        let from = self.load();
        if !from.settings.on
            || !from.settings.watches.comments
            || from.settings.teammate_id.is_none()
        {
            return;
        }
        let has_new = {
            let _guard = self
                .comment_read_lock
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if self.disposed.load(Ordering::SeqCst) {
                return;
            }
            let latest = self.load();
            if !latest.settings.on
                || !latest.settings.watches.comments
                || latest.settings.teammate_id.is_none()
            {
                return;
            }
            let at = iso_string(self.deps.now());
            let scout_id = latest.settings.teammate_id.as_deref();
            // Without the team a name in the comment means nothing, and the ask would go to somebody else.
            let Ok(team) = self.deps.team() else { return };
            let team: Vec<ScoutTeammate> = team
                .into_iter()
                .filter(|m| Some(m.teammate_id.as_str()) != scout_id)
                .collect();
            let held_watch = self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .held_comment_watch
                .clone();
            let base = held_watch
                .clone()
                .or_else(|| latest.comments.clone())
                .unwrap_or_else(|| CommentWatch::at(&at));
            let res = self.deps.read_comments(&base, &team, &at);
            if self.disposed.load(Ordering::SeqCst) {
                return;
            }
            if res.facts.is_empty() {
                let held_empty = self
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .held_comments
                    .is_empty();
                if held_empty {
                    if latest.comments.as_ref() != Some(&res.watch) {
                        let watch = res.watch;
                        self.mutate(|cur| {
                            let mut next = cur.clone();
                            next.comments = Some(watch.clone());
                            next
                        });
                    }
                } else {
                    self.state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .held_comment_watch = Some(res.watch);
                }
                false
            } else {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let seen: HashSet<&str> = latest.seen.iter().map(String::as_str).collect();
                let mut held_keys: HashSet<String> =
                    st.held_comments.iter().map(|f| f.key.clone()).collect();
                let mut added = false;
                for fact in res.facts {
                    if !seen.contains(fact.key.as_str()) && held_keys.insert(fact.key.clone()) {
                        st.held_comments.push(fact);
                        added = true;
                    }
                }
                st.held_comment_watch = Some(res.watch);
                added
            }
        };
        if has_new {
            self.due(None);
        }
    }

    fn due(self: &Arc<Self>, since_ms: Option<i64>) {
        if self.disposed.load(Ordering::SeqCst) {
            return;
        }
        let now_ms = self.deps.now().timestamp_millis();
        let since = since_ms.unwrap_or(now_ms);
        let already_deferred = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.deferred_handle.is_some()
        };
        if already_deferred {
            return;
        }
        let waits = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.kept
                .as_ref()
                .map_or(ScoutSettings::default().wait_while_working, |k| {
                    k.settings.wait_while_working
                })
        };
        if waits
            && self.deps.person_busy()
            && (now_ms - since) < SCOUT_WAIT_MOST_MS as i64
        {
            let weak: Weak<Self> = Arc::downgrade(self);
            let h = self.scheduler.later(
                WAIT_STEP_MS,
                Box::new(move || {
                    if let Some(me) = weak.upgrade() {
                        me.state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .deferred_handle = None;
                        me.due(Some(since));
                    }
                }),
            );
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.deferred_handle = Some(h);
            return;
        }
        let _ = self.look_mode(true);
    }

    fn still_looking(&self,scheduled:bool)->bool {
        let now=self.deps.now();
        self.current_for_work().is_some_and(|k| k.settings.on
            && !(scheduled && in_quiet_hours(k.settings.quiet,now)))
    }

    fn failed_told(&self, missions: &[String]) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .failed_since
            .retain(|f| !missions.contains(&f.mission_id));
    }

    fn gather(&self, from: &Kept, look_stamp: &str) -> GatherResult {
        let mut facts = Vec::new();
        let mut aside = Vec::new();
        let seen: HashSet<&str> = from.seen.iter().map(String::as_str).collect();
        let mut prs = from.prs.clone();
        let mut github_read = false;
        let mut github_why = None;
        let mut check_stale = false;
        let mut folder_mark = from.folder_mark.clone();
        let mut last_check = from.last_check.clone();
        let mut next_comments: Option<CommentWatch> = None;

        if from.settings.watches.check && self.deps.has_check_support() && !self.deps.folder_busy()
        {
            let workspace = self.deps.workspace_id();
            let mark = self.deps.folder_mark();
            if let Some(m) = &mark
                && mark.as_deref() != from.folder_mark.as_deref()
                && !self.deps.folder_busy()
                && let Some(result) = self.deps.run_check()
                // Another project opened meanwhile: the check may have run there, and is not said of this one.
                && self.deps.workspace_id() == workspace
                && !self.deps.folder_busy()
            {
                // Another project's check says nothing about this one's.
                let before = from
                    .last_check
                    .as_ref()
                    .and_then(|c| c.of(workspace.as_deref()))
                    .map(|c| c.passed);
                let told = check_facts(before, &result, m);
                last_check = Some(LastCheck::after(from.last_check.as_ref(), workspace, &result, &told));
                facts.extend(told);
                folder_mark = Some(m.clone());
            }
            check_stale = mark.is_some() && mark != folder_mark;
        }

        if from.settings.watches.github {
            match self.deps.github() {
                Ok(Some(github)) => {
                    github_read = true;
                    let now = self.deps.now();
                    let pr_map: HashMap<String, FolderPullRequest> =
                        from.prs.iter().map(|p| (p.url.clone(), p.clone())).collect();
                    facts.extend(pull_request_facts(&pr_map, &github.prs, look_stamp, now));
                    facts.extend(review_facts(&github.reviews));
                    if let Some(branch) = &github.branch {
                        facts.extend(branch_facts(&branch.name, &branch.runs));
                    }
                    let split = new_issues(&github.issues, now, &seen.iter().map(|s| (*s).to_owned()).collect());
                    facts.extend(split.facts);
                    for fact in split.more {
                        aside.push(ScoutLogAside::new(
                            fact.key,
                            fact.said,
                            ScoutAsideWhy::Many,
                        ));
                    }
                    prs = github.prs;
                }
                Ok(None) => {}
                Err(why) => {
                    github_why = Some(why);
                }
            }
        }

        let recent_failed: Vec<FailedTurn> = {
            // Kept until this look is saved: one that stops half way, or cannot be saved, has told nobody.
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.failed_since.clone()
        };
        if from.settings.watches.teammates {
            let waiting = self.deps.waiting().unwrap_or_default();
            facts.extend(waiting_facts(
                &waiting,
                self.deps.now(),
                types::SCOUT_WAITING_MS,
            ));
            facts.extend(failed_facts(&recent_failed));
        }

        if from.settings.watches.comments && self.deps.has_comments() {
            let _guard = self
                .comment_read_lock
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let (held, held_watch) = {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                (
                    std::mem::take(&mut st.held_comments),
                    st.held_comment_watch.take(),
                )
            };
            facts.extend(held);
            let latest_comments = self.load().comments;
            let base = held_watch
                .or(latest_comments)
                .unwrap_or_else(|| CommentWatch::at(look_stamp));
            let scout_id = from.settings.teammate_id.as_deref();
            // Without the team a name in the comment means nothing: leave the comments for the next look.
            if let Ok(team) = self.deps.team() {
                let team: Vec<ScoutTeammate> = team
                    .into_iter()
                    .filter(|m| Some(m.teammate_id.as_str()) != scout_id)
                    .collect();
                let res = self.deps.read_comments(&base, &team, look_stamp);
                facts.extend(res.facts);
                next_comments = Some(res.watch);
            } else {
                next_comments = Some(base);
            }
        } else {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.held_comments.clear();
            st.held_comment_watch = None;
        }

        let mut repeated = Vec::new();
        for fact in &facts {
            if seen.contains(fact.key.as_str()) && !repeated.contains(&fact.key) {
                repeated.push(fact.key.clone());
                aside.push(ScoutLogAside::new(
                    fact.key.clone(),
                    fact.said.clone(),
                    ScoutAsideWhy::Told,
                ));
            }
        }
        let mut unique_keys = HashSet::new();
        let fresh_facts: Vec<ScoutFact> = facts
            .into_iter()
            .filter(|fact| !seen.contains(fact.key.as_str()) && unique_keys.insert(fact.key.clone()))
            .collect();

        GatherResult {
            facts: fresh_facts,
            prs,
            folder_mark,
            last_check,
            github_read,
            github_why,
            check_stale,
            next_comments,
            repeated,
            aside,
            failed_read: recent_failed.iter().map(|f| f.mission_id.clone()).collect(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn brief_of(
        &self,
        from: &Kept,
        news: &[ScoutFact],
        prs: &[FolderPullRequest],
        last_check: Option<&LastCheck>,
        at: DateTime<FixedOffset>,
        github_read: bool,
        check_stale: bool,
        outdated: &dyn Fn(&ScoutCard) -> bool,
        looks: &SinceBrief,
    ) -> ScoutFact {
        let since = from
            .last_brief_at
            .clone()
            .unwrap_or_else(|| iso_string(at - ChronoDuration::hours(24)));
        let ran = self.deps.brief_facts(&since, &from.look_ids);
        let waiting = if from.settings.watches.teammates { self.deps.waiting().ok() } else { None };
        let waiting_unread = waiting.is_none();
        let waiting = waiting.unwrap_or_default();
        let counts = |key: &str| !key.starts_with("brief:") && !key.starts_with("waiting:");
        let others: Vec<&ScoutCard> = from
            .cards
            .iter()
            .filter(|c| counts(&c.fact.key) && !outdated(c))
            .collect();
        let told: Vec<&ScoutFact> = news.iter().filter(|f| counts(&f.key)).collect();
        let needs_work = |pr: &FolderPullRequest| {
            pr.checks == PullRequestChecks::Failing
                || pr.review == Some(PullRequestReview::ChangesRequested)
                || pr.conflicts
        };
        let open: Vec<&FolderPullRequest> = prs
            .iter()
            .filter(|pr| pr.state == PullRequestState::Open)
            .collect();
        let mut quiet = Vec::new();
        if from.settings.watches.github
            && looks.looks > looks.github_missed
            && looks.raised.github == 0
            && !open.iter().any(|pr| needs_work(pr))
        {
            quiet.push("GitHub".to_owned());
        }
        if from.settings.watches.comments
            && self.deps.has_comments()
            && looks.raised.comments == 0
        {
            quiet.push("comments asking Locust".to_owned());
        }
        if from.settings.watches.teammates
            && looks.raised.teammates == 0
            && waiting.is_empty()
            && ran.as_ref().is_none_or(|r| r.failed == 0)
        {
            quiet.push("your teammates".to_owned());
        }
        let since_ms = DateTime::parse_from_rfc3339(&since)
            .map(|d| d.timestamp_millis())
            .unwrap_or_else(|_| at.timestamp_millis() - 86_400_000);
        let held = self
            .deps
            .held_alerts(since_ms)
            .into_iter()
            .map(|one| BriefHeld {
                title: one.title,
                why: one.why,
            })
            .collect();
        let since_dt = DateTime::parse_from_rfc3339(&since)
            .map(|d| d.with_timezone(at.offset()))
            .unwrap_or(at - ChronoDuration::hours(24));
        let now_cards = others
            .iter()
            .filter(|c| c.fact.urgency == types::ScoutUrgency::Now)
            .count()
            + told
                .iter()
                .filter(|f| f.urgency == types::ScoutUrgency::Now)
                .count();
        let brief = types::ScoutBrief {
            waiting: waiting
                .into_iter()
                .map(|card| {
                    let req_ms = DateTime::parse_from_rfc3339(&card.requested_at)
                        .map(|d| d.timestamp_millis())
                        .unwrap_or_else(|_| at.timestamp_millis());
                    let mins = (((at.timestamp_millis() - req_ms) as f64) / 60_000.0)
                        .round()
                        .max(0.0) as i64;
                    BriefWaiting {
                        name: card.name,
                        minutes: mins,
                    }
                })
                .collect(),
            waiting_unread,
            finished: ran.as_ref().map_or(0, |r| r.finished),
            failed: ran.as_ref().map_or(0, |r| r.failed),
            more: ran.as_ref().is_some_and(|r| r.more),
            span: Some(brief_span(since_dt, at)),
            check: if from.settings.watches.check
                && let Some(c) = last_check
                && let Some(cmd) = &c.command
            {
                Some(BriefCheck {
                    command: cmd.clone(),
                    passed: c.passed,
                    stale: check_stale,
                })
            } else {
                None
            },
            prs: if from.settings.watches.github && github_read && !open.is_empty() {
                Some(BriefPrs {
                    open: open.len(),
                    needs_work: open.iter().filter(|pr| needs_work(pr)).count(),
                })
            } else {
                None
            },
            cards: BriefCards {
                total: others.len() + told.len(),
                now: now_cards,
            },
            quiet,
            github_missed: if from.settings.watches.github && looks.github_missed > 0 {
                Some(BriefGithubMissed {
                    missed: looks.github_missed,
                    looks: looks.looks,
                })
            } else {
                None
            },
            set_aside: if looks.repeated.is_empty() {
                None
            } else {
                Some(looks.repeated.len())
            },
            held,
        };
        brief_fact(&brief, &scout_day(at))
    }

    pub fn look(self: &Arc<Self>) -> ScoutState {
        self.look_mode(false)
    }

    pub fn look_scheduled(self: &Arc<Self>) -> ScoutState {
        self.look_mode(true)
    }

    pub fn connect_away(&self, away: &Arc<crate::scout_away::ScoutAway>) {
        *self.away.lock().unwrap() = Some(Arc::downgrade(away));
    }

    fn look_mode(self: &Arc<Self>, scheduled: bool) -> ScoutState {
        let away = self.away.lock().unwrap().as_ref().and_then(std::sync::Weak::upgrade);
        if let Some(away) = &away { away.catch_up(); }
        let result = self.look_local(scheduled);
        if let Some(away) = &away { away.leave_told(); }
        result
    }

    fn look_local(self: &Arc<Self>, scheduled: bool) -> ScoutState {
        // Only one desktop gathers a look at a time. This is a transient
        // owner lease (not the short receipt writer gate): normal card and
        // settings decisions remain usable while a provider is answering.
        let Ok(_look_owner)=self.deps.files().gate(self::store::LOOK_GATE,true) else{return self.state();};
        let Some(from)=self.current_for_work() else{return self.state();};
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.looking || !from.settings.on || from.settings.teammate_id.is_none() {
                return from.state(self.deps.now());
            }
            if scheduled && in_quiet_hours(from.settings.quiet, self.deps.now()) {
                drop(st);
                let now = self.deps.now();
                self.log_look(look_entry(&LookEntryInput {
                    at: now,
                    raised: &[],
                    aside: &[],
                    off: &[],
                    github_unread: false,
                    github: None,
                    skipped_quiet_hours: true,
                    away: false,
                }));
                return from.state(self.deps.now());
            }
            st.looking = true;
        }
        let _guard = LookingGuard { scout: self };
        let Some(teammate_id) = from.settings.teammate_id.clone() else {
            return from.state(self.deps.now());
        };
        if self.deps.teammate_exists(&teammate_id).unwrap_or(true) == false {
            let state = self.mutate(|latest| {
                let mut next = latest.clone();
                next.settings.on = false;
                next
            });
            self.restart(&state.settings);
            return state;
        }

        let at = self.deps.now();
        let stamp = iso_string(at);
        let gathered = self.gather(&from, &stamp);
        if !self.still_looking(scheduled) {
            return self.load().state(self.deps.now());
        }

        let mut facts = gathered.facts;
        let day = scout_day(at);
        let age = from
            .week
            .as_ref()
            .map_or(0, |w| days_between(&w.from, &day));
        let week_due = age >= WEEK_DAYS;
        let week = if week_due
            && age < STALE_WEEK_DAYS
            && from.week.as_ref().is_some_and(|w| w.looks > 0)
        {
            from.week.as_ref().map(|w| {
                week_fact(w, from.settings.every_minutes, from.settings.watches)
            })
        } else {
            None
        };
        let check_turned = facts.iter().any(|f| f.key.starts_with("check:"));
        let brief_due = from.settings.brief_at.is_some_and(|h| at.hour() >= h)
            && from.last_brief_day.as_deref() != Some(&day)
            && !in_quiet_hours(from.settings.quiet, at);
        // A check that turned in this project leaves another project's card, and the fix ready on it, alone.
        let checked_in = gathered.last_check.as_ref().and_then(|c| c.workspace.clone());
        let outdated = |card: &ScoutCard| -> bool {
            (check_turned
                && card.fact.key.starts_with("check:")
                && from
                    .last_check
                    .as_ref()
                    .is_none_or(|last| last.made(checked_in.as_deref(), &card.fact.key)))
                || (brief_due && card.fact.key.starts_with("brief:"))
                || (week_due && card.fact.key.starts_with("week:"))
        };
        let github_missed = from.settings.watches.github && !gathered.github_read;
        let tallied_now = look_tallied(
            from.since_brief.as_ref(),
            github_missed,
            &facts,
            &gathered.repeated,
        );
        if brief_due {
            let mut for_brief = facts.clone();
            if let Some(w) = &week {
                for_brief.push(w.clone());
            }
            let bf = self.brief_of(
                &from,
                &for_brief,
                &gathered.prs,
                gathered.last_check.as_ref(),
                at,
                gathered.github_read,
                gathered.check_stale,
                &outdated,
                &tallied_now,
            );
            facts.push(bf);
            if !self.still_looking(scheduled) {
                return self.load().state(self.deps.now());
            }
        }
        if let Some(w) = week {
            facts.push(w);
        }

        let log_reason = if from.settings.watches.github && !gathered.github_read {
            match gathered.github_why {
                Some(ScoutGithubUnread::NotOnGithub) => Some(LogGithubReason::NotOnGithub),
                Some(ScoutGithubUnread::SignedOut) => Some(LogGithubReason::SignedOut),
                Some(ScoutGithubUnread::NoCli) => Some(LogGithubReason::NoCli),
                _ => None,
            }
        } else {
            None
        };
        let github_unread_flag = from.settings.watches.github
            && !gathered.github_read
            && gathered.github_why != Some(ScoutGithubUnread::NotOnGithub);
        let write_log = |raised: &[ScoutFact]| {
            let raised_items: Vec<ScoutLogItem> = raised
                .iter()
                .map(|f| ScoutLogItem::new(f.key.clone(), f.said.clone()))
                .collect();
            self.log_look(look_entry(&LookEntryInput {
                at,
                raised: &raised_items,
                aside: &gathered.aside,
                off: &off_of(&from.settings),
                github_unread: github_unread_flag,
                github: log_reason,
                skipped_quiet_hours: false,
                away: false,
            }));
        };

        if facts.is_empty() {
            let next_prs = gathered.prs;
            let next_mark = gathered.folder_mark;
            let next_check = gathered.last_check;
            let next_comments = gathered.next_comments;
            let quiet = self.try_mutate(|latest| {
                let mut next = latest.clone();
                next.folder_mark = next_mark;
                next.last_check = next_check;
                next.prs = next_prs;
                if let Some(comments) = next_comments {
                    next.comments = Some(comments);
                }
                next.last_look_at = Some(stamp.clone());
                next.today = Some(counted(latest.today.as_ref(), at, TodayCount::Looks));
                let base_week = if week_due {
                    Some(empty_week(&day))
                } else {
                    latest.week.clone()
                };
                next.week = Some(week_counted(base_week.as_ref(), at, false));
                next.since_brief = Some(if brief_due {
                    SinceBrief::default()
                } else {
                    look_tallied(
                        latest.since_brief.as_ref(),
                        github_missed,
                        &[],
                        &gathered.repeated,
                    )
                });
                Ok(next)
            },false);
            let Ok(quiet)=quiet else{return self.state();};
            self.failed_told(&gathered.failed_read);
            write_log(&[]);
            return quiet;
        }

        let team: Vec<ScoutTeammate> = self
            .deps
            .team()
            .unwrap_or_default()
            .into_iter()
            .filter(|mate| mate.teammate_id != teammate_id)
            .collect();
        let fallback_teammate = if facts.iter().any(|f| f.comment_ask.is_some()) {
            self.deps
                .last_teammate()
                .and_then(|id| team.iter().find(|m| m.teammate_id == id))
                .or_else(|| team.first())
        } else {
            None
        };
        for fact in &mut facts {
            if let Some(ask) = &fact.comment_ask {
                let chosen = ask
                    .named_teammate_id
                    .as_deref()
                    .and_then(|id| team.iter().find(|m| m.teammate_id == id))
                    .or(fallback_teammate);
                if let Some(mate) = chosen {
                    fact.draft = Some(ScoutDraft {
                        teammate_id: mate.teammate_id.clone(),
                        name: mate.name.clone(),
                        message: ask.message.clone(),
                    });
                }
            }
        }
        let check_passes_re = crate::invariants::regex(r"^check:.*:passes$");
        let for_model = |fact: &ScoutFact| -> bool {
            !fact.key.starts_with("comment-answer:")
                && !fact
                    .comment_ask
                    .as_ref()
                    .is_some_and(|a| a.named_teammate_id.is_some())
                && !fact.key.starts_with("week:")
                && !fact.key.starts_with("brief:")
                && !check_passes_re.is_match(&fact.key)
        };
        let cards: Vec<ScoutCard> = facts
            .iter()
            .map(|fact| card_of(fact.clone(), new_card_id(), at, for_model(fact)))
            .collect();

        // A check card that goes takes its fix's copy with it (0.828).
        // The gather was outside the receipt lock. A card may have been
        // changed or admitted for Apply since then; only discard what this
        // look observed, and use the same card-action lease as Apply.
        let observed_outdated:HashSet<String>=from.cards.iter().filter(|c|outdated(c)).map(|c|c.card_id.clone()).collect();
        let action=if observed_outdated.is_empty(){None}else{
            let Ok(gate)=self.checked_fix_action() else{return self.state();};
            Some(gate)
        };
        let mut outdated_cards=Vec::new();
        let mut pushed_out=Vec::new();
        let next_prs = gathered.prs;
        let next_mark = gathered.folder_mark;
        let next_check = gathered.last_check;
        let next_comments = gathered.next_comments;
        let facts_for_log = facts.clone();
        let state = self.try_mutate(|latest| {
            let mut next = latest.clone();
            outdated_cards=latest.cards.iter().filter(|c|observed_outdated.contains(&c.card_id)
                && !c.fix.as_ref().and_then(ScoutFix::fix_id).is_some_and(|id|latest.apply_attempts.contains(id)))
                .cloned().collect();
            let outdated_ids:HashSet<_>=outdated_cards.iter().map(|c|c.card_id.as_str()).collect();
            next.folder_mark = next_mark;
            next.last_check = next_check;
            if let Some(comments) = next_comments {
                next.comments = Some(comments);
            }
            if brief_due {
                next.last_brief_day = Some(day.clone());
                next.last_brief_at = Some(stamp.clone());
            }
            let filtered_existing: Vec<ScoutCard> = latest
                .cards
                .iter()
                .filter(|c| !outdated_ids.contains(c.card_id.as_str()))
                .cloned()
                .collect();
            let new_cards:Vec<_>=cards.iter().filter(|c|!latest.seen.contains(&c.fact.key)).cloned().collect();
            next.cards = with_new_cards(&filtered_existing, &new_cards);
            pushed_out = Self::pushed_out(latest, &filtered_existing, &next.cards);
            next.seen.extend(new_cards.iter().map(|c| c.fact.key.clone()));
            if next.seen.len() > MAX_SCOUT_SEEN {
                let start = next.seen.len() - MAX_SCOUT_SEEN;
                next.seen.drain(..start);
            }
            next.prs = next_prs;
            next.last_look_at = Some(stamp.clone());
            next.today = Some(counted(latest.today.as_ref(), at, TodayCount::Looks));
            let base_week = if week_due {
                Some(empty_week(&day))
            } else {
                latest.week.clone()
            };
            let w_counted = week_counted(base_week.as_ref(), at, false);
            next.week = Some(week_raised(w_counted, &facts));
            next.since_brief = Some(if brief_due {
                SinceBrief::default()
            } else {
                look_tallied(
                    latest.since_brief.as_ref(),
                    github_missed,
                    &facts,
                    &gathered.repeated,
                )
            });
            Ok(next)
        },false);
        let Ok(state)=state else{return self.state();};
        self.failed_told(&gathered.failed_read);
        self.let_go_of(&outdated_cards,"The check passes again, so the fix stopped.");
        self.let_go_of(&pushed_out,PUSHED_OUT);
        drop(action);
        let cards:Vec<_>=cards.into_iter().filter(|c|state.cards.iter().any(|saved|saved.card_id==c.card_id)).collect();
        let facts_for_log:Vec<_>=facts_for_log.into_iter().filter(|f|cards.iter().any(|c|c.fact.key==f.key)).collect();
        write_log(&facts_for_log);
        if state.settings.notify
            && state.settings.on
            && !in_quiet_hours(state.settings.quiet, self.deps.now())
        {
            for card in &cards {
                if card.fact.urgency == types::ScoutUrgency::Now {
                    self.deps.notify(card);
                }
            }
        }
        if state.settings.on && !cards.is_empty() {
            self.deps.raised(&cards);
        }
        let failing_re = crate::invariants::regex(r"^check:.*:fails$");
        if let Some(failing) = cards.iter().find(|c| failing_re.is_match(&c.fact.key))
            && state.settings.fixes.as_ref().is_some_and(|f| f.on)
        {
            self.prepare_fix(&failing.card_id);
        }

        let asked_cards: Vec<&ScoutCard> = cards.iter().filter(|c| for_model(&c.fact)).collect();
        if asked_cards.is_empty() {
            return state;
        }
        let asked_ids: Vec<String> = asked_cards.iter().map(|c| c.card_id.clone()).collect();
        if !self.still_looking(scheduled) {
            let reason = if state.settings.on {
                "Scout’s quiet hours began, so these cards stay in Locust’s words."
            } else {
                OFF_SAYS
            };
            return self.settle(&asked_ids, None, Some(reason));
        }

        let prompt_facts: Vec<ScoutFact> = cards.iter().filter(|c|for_model(&c.fact)).map(|c|c.fact.clone()).collect();
        let prompt_team: Vec<PromptTeammate<'_>> = team
            .iter()
            .map(|m| PromptTeammate {
                name: &m.name,
                role: &m.role,
            })
            .collect();
        let prompt = scout_prompt(
            &prompt_facts,
            &prompt_team,
            state.settings.goal.as_deref(),
            &state.notes,
        );
        self.ask_for(
            teammate_id,
            prompt,
            asked_ids,
            team,
            Vec::new(),
            at,
            None,
            None,
        )
        .unwrap_or(state)
    }

    #[allow(clippy::too_many_arguments)]
    fn ask_for(
        self: &Arc<Self>,
        teammate_id: String,
        prompt: String,
        card_ids: Vec<String>,
        team: Vec<ScoutTeammate>,
        tried: Vec<String>,
        at: DateTime<FixedOffset>,
        model: Option<&str>,
        replacing: Option<&str>,
    ) -> Option<ScoutState> {
        if self.disposed.load(Ordering::SeqCst) { return None; }
        // Reconcile before the first ask even in hosts that have not yet called start. Never restore a
        // receipt as new while its live pending look is being claimed by another callback.
        if !self.state.lock().unwrap_or_else(|e| e.into_inner()).restored_pending {
            self.reconcile_pending();
        }
        if self.disposed.load(Ordering::SeqCst) { return None; }
        let asked = self.deps.ask(&teammate_id, &prompt, model);
        let (mission_id, run_id) = match asked {
            AskResult::Refused(why) => return Some(self.settle_receipt(&card_ids, None, Some(&why), replacing)),
            AskResult::Started { mission_id, run_id } => (mission_id, run_id),
        };
        let is_on = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .kept
            .as_ref()
            .is_some_and(|k| k.settings.on);
        if !is_on {
            self.deps.stop(&run_id);
            return Some(self.settle_receipt(&card_ids, None, Some(OFF_SAYS), replacing));
        }
        let deadline_ms = self.deps.now().timestamp_millis().saturating_add(self.deps.answer_wait_ms().min(i64::MAX as u64) as i64);
        let look = PendingLook { teammate_id, prompt, card_ids, team, run_id, tried, at, deadline_ms, stop_requested: false, retrying:false, expires_handle: None };
        // The provider answered before the new address was available. Keep
        // that exact address under the shared read/decide/write gate; an
        // end notice arriving just before it lands is reconciled by catch_up.
        let admitted = self.try_mutate(|current| {
            if self.disposed.load(Ordering::SeqCst) || !current.settings.on {
                return Err(OFF_SAYS.into());
            }
            let mut next = current.clone();
            if let Some(id)=replacing {
                if !current.pending_looks.get(id).is_some_and(|r|r.retrying){
                    return Err("Scout's previous look changed.".into());
                }
                next.pending_looks.remove(id);
            }
            next.pending_looks.insert(mission_id.clone(),look.clone());
            // The old receipt's claimed fallback is deliberately not
            // drawn as a known active address. Once this exact new
            // admission lands, its cards read as waiting again.
            for card in &mut next.cards {
                if look.card_ids.contains(&card.card_id){card.reading=true;}
            }
            next.look_ids.push(mission_id.clone());
            if next.look_ids.len() > MAX_LOOK_IDS {
                let start = next.look_ids.len() - MAX_LOOK_IDS;
                next.look_ids.drain(..start);
            }
            next.today = Some(counted(next.today.as_ref(), at, TodayCount::Asked));
            next.week = Some(week_counted(next.week.as_ref(), at, true));
            Ok(next)
        }, false);
        if admitted.is_err() {
            self.deps.stop(&look.run_id);
            return Some(self.settle_receipt(&look.card_ids, None, Some(OFF_SAYS), replacing));
        }
        {
            let mut st=self.state.lock().unwrap_or_else(|e|e.into_inner());
            if self.disposed.load(Ordering::SeqCst) {
                drop(st);
                self.deps.stop(&look.run_id);
                self.mutate(|current|{
                    let mut next=current.clone();
                    if let Some(receipt)=next.pending_looks.get_mut(&mission_id){receipt.stop_requested=true;}
                    next
                });
                return None;
            }
            st.owned_looks.insert(mission_id.clone());
            st.pending.insert(mission_id.clone(),look);
        }
        // Do not publish an older state after a concurrently delivered end has already settled it.
        self.deps.changed(&self.state());
        if !self.catch_up(&mission_id) {
            self.arm_answer_wait(&mission_id);
        }
        Some(self.state())
    }

    /// An end or refusal may precede receipt publication, feed attachment, or a window restart.
    /// Read only the ledgers belonging to pending looks: no running-list sample, scan, or new timer.
    fn catch_up(self: &Arc<Self>, mission_id: &str) -> bool {
        if !self.state.lock().unwrap_or_else(|e| e.into_inner()).pending.contains_key(mission_id) {
            return true;
        }
        match self.deps.look_status(mission_id) {
            LookStatus::Ended => self.ended(mission_id),
            LookStatus::Refused(why) => self.provider_refused(mission_id, &why),
            LookStatus::Running | LookStatus::Unknown | LookStatus::Unsupported => return false,
        }
        true
    }

    fn arm_answer_wait(self: &Arc<Self>, mission_id: &str) {
        let Some(deadline) = self.state.lock().unwrap_or_else(|e| e.into_inner()).pending.get(mission_id)
            .map(|look| look.deadline_ms) else { return };
        let delay = (deadline.saturating_sub(self.deps.now().timestamp_millis()).max(0) as u64)
            .min(self.deps.answer_wait_ms());
        self.arm_answer_wait_in(mission_id, delay);
    }

    /// A look whose end could not be saved is still waiting: hold it again, and try once more in a minute.
    fn hold_again(self: &Arc<Self>, mission_id: &str, look: PendingLook, owned: bool) {
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if owned { st.owned_looks.insert(mission_id.to_owned()); }
            st.pending.insert(mission_id.to_owned(), PendingLook { expires_handle: None, ..look });
        }
        self.arm_answer_wait_in(mission_id, 60_000);
    }

    fn arm_answer_wait_in(self: &Arc<Self>, mission_id: &str, delay: u64) {
        if self.disposed.load(Ordering::SeqCst) { return; }
        if !self.state.lock().unwrap_or_else(|e| e.into_inner()).pending.get(mission_id)
            .is_some_and(|look| look.expires_handle.is_none()) { return; }
        let weak = Arc::downgrade(self);
        let id = mission_id.to_owned();
        let handle = self.scheduler.later(delay, Box::new(move || {
            if let Some(me) = weak.upgrade() && !me.catch_up(&id) {
                me.gave_up(&id, "Scout’s model took too long to answer.");
            }
        }));
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(look) = st.pending.get_mut(mission_id).filter(|look| look.expires_handle.is_none()) {
            look.expires_handle = Some(handle);
        } else {
            self.scheduler.cancel(handle);
        }
    }

    /// On host start and on the feed's ready notice, restore any receipt not yet reconciled.
    pub(crate) fn reconcile_pending(self: &Arc<Self>) {
        if self.disposed.load(Ordering::SeqCst) { return; }
        let Some(kept)=self.current_for_work() else{return;};
        let restore = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.restored_pending { Vec::new() } else {
                st.restored_pending = true;
                kept.pending_looks.keys().filter(|id| !st.pending.contains_key(*id)).cloned().collect::<Vec<_>>()
            }
        };
        for id in restore {
            let Some(receipt) = kept.pending_looks.get(&id) else { continue };
            if receipt.retrying {continue;} // an admitted replacement may already have started
            if self.deps.look_status(&id) == LookStatus::Unsupported {
                // The standalone runner has no durable ledger to reconnect to. Preserve its previous
                // startup contract; an actual missing or temporarily unreadable ledger is Unknown instead.
                self.mutate(|latest| { let mut next = latest.clone(); next.pending_looks.remove(&id); next });
                continue;
            }
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if self.disposed.load(Ordering::SeqCst) || st.pending.contains_key(&id)
                || !st.kept.as_ref().is_some_and(|k| k.pending_looks.contains_key(&id)) {
                continue;
            }
            st.pending.insert(id.clone(), receipt.clone());
            if let Some(next) = st.kept.as_mut() {
                for card in &mut next.cards {
                    if receipt.card_ids.contains(&card.card_id) { card.reading = true; }
                }
            }
        }
        // A reopened running receipt also makes its cards read as waiting again.
        self.deps.changed(&self.state());
        let pending: Vec<String> = self.state.lock().unwrap_or_else(|e| e.into_inner()).pending.keys().cloned().collect();
        for id in pending {
            if !self.catch_up(&id) {
                self.arm_answer_wait(&id);
            }
        }
        // Comment answers also have a durable receipt and may have ended while the feed was absent.
        for id in kept.comment_turns.keys() {
            if matches!(self.deps.look_status(id), LookStatus::Ended | LookStatus::Refused(_)) {
                self.answer_comment(id); // the answer reader still refuses a running comment
            }
        }
        self.deps.reconcile_fix_ends();
    }

    fn stop_looks(&self, why: &str) {
        let (handles, runs, card_ids, receipts, has_fixing) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.held_comments.clear();
            st.held_comment_watch = None;
            let mut handles = Vec::new();
            if let Some(h) = st.first_look_handle.take() {
                handles.push(h);
            }
            if let Some(h) = st.deferred_handle.take() {
                handles.push(h);
            }
            let mut runs = Vec::new();
            let mut card_ids = Vec::new();
            // Include restored receipts even if the feed has not yet rejoined.
            let receipts: Vec<String> = st.kept.as_ref().map(|kept| {
                card_ids.extend(kept.pending_looks.values().flat_map(|look| look.card_ids.iter().cloned()));
                runs.extend(kept.pending_looks.iter().filter(|(id, _)| !st.pending.contains_key(*id)).map(|(_, look)| look.run_id.clone()));
                kept.pending_looks.keys().cloned().collect()
            }).unwrap_or_default();
            st.owned_looks.clear();
            for (_, look) in st.pending.drain() {
                if let Some(h) = look.expires_handle {
                    handles.push(h);
                }
                runs.push(look.run_id);
                card_ids.extend(look.card_ids);
            }
            (handles, runs, card_ids, receipts, st.fixing_fix_id.is_some())
        };
        for h in handles {
            self.scheduler.cancel(h);
        }
        for run_id in runs {
            self.deps.stop(&run_id);
        }
        if !card_ids.is_empty() || !receipts.is_empty() {
            let _ = self.settle_receipts(&card_ids, None, Some(why), &receipts.iter().map(String::as_str).collect::<Vec<_>>());
        }
        if has_fixing {
            self.deps.fix_stop("Scout was turned off, so the fix stopped.");
        }
    }

    fn gave_up(self: &Arc<Self>, mission_id: &str, why: &str) {
        let (owned,removed) = {
            let mut st=self.state.lock().unwrap_or_else(|e|e.into_inner());
            (st.owned_looks.remove(mission_id),st.pending.remove(mission_id))
        };
        let Some(local)=removed else{return;};
        if let Some(h)=local.expires_handle{self.scheduler.cancel(h);}
        let mut receipt=None;
        let mut settled=false;
        let claimed=self.try_mutate(|latest|{
            let mut next=latest.clone();
            let Some(look)=next.pending_looks.get_mut(mission_id).filter(|r|!r.retrying)else{
                settled=true;
                return Err("Scout's look was already settled or its replacement is unconfirmed.".into());
            };
            receipt=Some(look.clone());
            look.retrying=true;
            Ok(next)
        },true);
        if claimed.is_err()&&!settled{
            self.hold_again(mission_id,local,owned);
            return;
        }
        let (Ok(state),Some(look))=(claimed,receipt)else{return;};
        if !look.stop_requested{self.deps.stop(&look.run_id);}
        let next=if !self.disposed.load(Ordering::SeqCst)&&!look.stop_requested
            &&look.tried.len()<MAX_FALLBACKS&&state.settings.on{
            self.deps.next_free_model(&look.teammate_id,&look.tried)
        }else{None};
        match next {
            None => {
                let _ = self.settle_receipt(
                    &look.card_ids,
                    None,
                    Some(&format!("{why} These cards are in Locust’s words.")),
                    Some(mission_id),
                );
            }
            Some(model) => {
                let mut tried = look.tried;
                tried.push(model.clone());
                let _ = self.ask_for(
                    look.teammate_id,
                    look.prompt,
                    look.card_ids,
                    look.team,
                    tried,
                    look.at,
                    Some(&model),
                    Some(mission_id),
                );
            }
        }
    }

    fn settle(
        &self,
        card_ids: &[String],
        answers: Option<&HashMap<usize, ScoutAnswer>>,
        why: Option<&str>,
    ) -> ScoutState {
        self.settle_receipt(card_ids, answers, why, None)
    }

    fn settle_receipt(
        &self, card_ids: &[String], answers: Option<&HashMap<usize, ScoutAnswer>>, why: Option<&str>, mission_id: Option<&str>,
    ) -> ScoutState {
        self.settle_receipts(card_ids, answers, why, &mission_id.into_iter().collect::<Vec<_>>())
    }

    fn settle_receipts(
        &self, card_ids: &[String], answers: Option<&HashMap<usize, ScoutAnswer>>, why: Option<&str>, missions: &[&str],
    ) -> ScoutState {
        self.try_settle_receipts(card_ids, answers, why, missions).unwrap_or_else(|_| self.state())
    }

    fn try_settle_receipts(
        &self, card_ids: &[String], answers: Option<&HashMap<usize, ScoutAnswer>>, why: Option<&str>, missions: &[&str],
    ) -> Result<ScoutState, String> {
        self.try_mutate(|from| {
            let mut next = from.clone();
            if !missions.is_empty()&&!missions.iter().any(|id|from.pending_looks.get(*id)
                .is_some_and(|r|answers.is_none()||!r.retrying)){
                return Ok(next);
            }
            for id in missions { next.pending_looks.remove(*id); }
            next.cards = from
                .cards
                .iter()
                .map(|card| {
                    let Some(at) = card_ids.iter().position(|id| id == &card.card_id) else {
                        return card.clone();
                    };
                    let mut updated = card.clone();
                    updated.reading = false;
                    if let Some(ans) = answers.and_then(|m| m.get(&(at + 1))) {
                        if let Some(take) = &ans.take {
                            updated.fact.take_set(take.clone(), &mut updated.take);
                        }
                        if let Some(draft) = &ans.draft {
                            updated.fact.draft = if let Some(ask) = &updated.fact.comment_ask {
                                Some(ScoutDraft {
                                    teammate_id: draft.teammate_id.clone(),
                                    name: draft.name.clone(),
                                    message: ask.message.clone(),
                                })
                            } else {
                                Some(draft.clone())
                            };
                        }
                    }
                    updated
                })
                .collect();
            next.model_said = why.map(str::to_owned);
            Ok(next)
        }, false)
    }

    fn ended(self: &Arc<Self>, mission_id: &str) {
        let exists = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pending
            .contains_key(mission_id);
        if !exists {
            return;
        }
        match self.deps.answer_of(mission_id) {
            AnswerResult::Failed(why) => {
                self.gave_up(mission_id, &why);
            }
            AnswerResult::Text(text) => {
                let (owned, removed) = {
                    let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    (st.owned_looks.remove(mission_id), st.pending.remove(mission_id))
                };
                let Some(look) = removed else { return };
                if let Some(h) = look.expires_handle {
                    self.scheduler.cancel(h);
                }
                let answer_team: Vec<AnswerTeammate<'_>> = look
                    .team
                    .iter()
                    .map(|m| AnswerTeammate {
                        teammate_id: &m.teammate_id,
                        name: &m.name,
                    })
                    .collect();
                let parsed = scout_answers(&text, look.card_ids.len(), &answer_team);
                if self.try_settle_receipts(&look.card_ids, Some(&parsed), None, &[mission_id]).is_err() {
                    self.hold_again(mission_id, look, owned);
                    return;
                }
                if let Some(note) = scout_note_of(&text) {
                    let day = scout_day(self.deps.now());
                    self.mutate(|latest| {
                        if latest.notes.iter().any(|k| k.ends_with(&note)) {
                            return latest.clone();
                        }
                        let mut next = latest.clone();
                        next.notes.push(format!("{day}: {note}"));
                        if next.notes.len() > MAX_SCOUT_NOTES {
                            let start = next.notes.len() - MAX_SCOUT_NOTES;
                            next.notes.drain(..start);
                        }
                        next
                    });
                }
            }
        }
    }

    /// Presentation reads are fresh atomic snapshots, not permissions to
    /// change something. Serialize the local publication with our own
    /// writer; the checked mutator rereads again under the OS file lock.
    pub fn state_checked(&self)->Result<ScoutState,String>{
        let _local=self.write_lock.lock().unwrap_or_else(|e|e.into_inner());
        let mut checked=self.refresh_reading(self.checked_kept()?);
        recover_unanswered_posts(&mut checked);
        let mut state=self.state.lock().unwrap_or_else(|e|e.into_inner());
        state.checked_owner=true;
        state.save_to_disk=true;
        let view=checked.state(self.deps.now());
        state.kept=Some(checked);
        Ok(view)
    }

    pub fn start_checked(self:&Arc<Self>,first_look_ms:u64)->Result<(),String>{
        self.state_checked()?;self.start(first_look_ms);Ok(())
    }

    pub fn look_checked(self:&Arc<Self>)->Result<ScoutState,String>{self.state_checked()?;Ok(self.look())}
    pub fn dismiss_checked(&self,id:&str,how:Option<ScoutOutcome>)->Result<ScoutState,String>{
        self.state_checked()?;
        let _action=self.checked_fix_action()?;
        self.dismiss_saved(id,how,true)
    }
    pub fn tune_checked(self:&Arc<Self>,id:&str)->Result<ScoutState,String>{self.state_checked()?;let _action=self.checked_fix_action()?;self.tune_saved(id,true)}
    pub fn skip_fix_checked(&self,id:&str)->Result<ScoutState,String>{self.state_checked()?;let _action=self.checked_fix_action()?;self.skip_fix_saved(id,true)}
    pub fn fix_again_checked(self:&Arc<Self>,id:&str)->Result<ScoutState,String>{self.state_checked()?;let _action=self.checked_fix_action()?;self.fix_again_saved(id,true)}
    pub fn post_checked(&self,id:&str)->Result<ScoutState,String>{self.state_checked()?;let _action=self.checked_fix_action()?;self.post(id)}

    /// A refused/lost GitHub response leaves the durable attempted card and
    /// its failure for the window to display, not a retryable blank draft.
    pub fn post_visible_checked(&self,id:&str)->Result<ScoutState,String>{
        match self.post_checked(id){
            Ok(state)=>Ok(state),
            Err(why)=>{
                let Ok(latest)=self.state_checked()else{return Err(why)};
                if latest.cards.iter().find(|c|c.card_id==id).and_then(|c|c.fact.post.as_ref()).is_some_and(|p|p.failed.is_some()){
                    Ok(latest)
                }else{Err(why)}
            }
        }
    }

    pub fn state(&self) -> ScoutState {
        self.load().state(self.deps.now())
    }

    /// What Scout already told the person, without the clock (the away owner adds it after comparing).
    pub fn away_receipt(&self, repo: &str) -> crate::scout_away::AwayLetter {
        Self::away_of(self.load(),repo)
    }

    pub(crate) fn away_receipt_checked(&self,repo:&str)->Result<crate::scout_away::AwayLetter,String>{
        let _local=self.write_lock.lock().unwrap_or_else(|e|e.into_inner());
        Ok(Self::away_of(self.checked_kept()?,repo))
    }

    fn away_of(st:Kept,repo:&str)->crate::scout_away::AwayLetter{

        let mut told = st.seen;
        if told.len() > crate::scout_away::MAX_TOLD {
            told.drain(..told.len() - crate::scout_away::MAX_TOLD);
        }
        crate::scout_away::AwayLetter {
            v: crate::scout_away::AWAY_LETTER_VERSION,
            kind: crate::scout_away::AwayLetterKind::Told,
            at: String::new(),
            repo: repo.to_owned(),
            read: true,
            found: vec![],
            prs: st.prs.into_iter().filter(|pr| crate::scout_away::repo_link(repo, Some(&pr.url)).is_some()).collect(),
            told,
            brief_day: st.last_brief_day,
        }
    }

    /// Absorbs away looks' letters once the PC is back (`scout.ts` `absorb`, 0.829 / 0.838):
    /// `/locust` asks passed to the phone (`AWAY_ASK_KEY`) never become cards here because the
    /// comment itself becomes the card on the PC.
    pub fn absorb(&self, letters: &[crate::scout_away::AwayLetter]) -> ScoutState {
        self.absorb_saved(letters).unwrap_or_else(|_| self.state())
    }

    /// The relay reader must not advance its cursor unless the cards and seen keys are durable.
    pub fn absorb_saved(&self, letters: &[crate::scout_away::AwayLetter]) -> Result<ScoutState, String> {
        use crate::scout_away::{AWAY_ASK_KEY, AwayLetterKind, fact_of};
        let mut looks: Vec<&crate::scout_away::AwayLetter> = letters
            .iter()
            .filter(|l| l.kind == AwayLetterKind::Look)
            .collect();
        looks.sort_by(|a, b| a.at.cmp(&b.at));
        if looks.is_empty() {
            return Ok(self.state());
        }
        let mut newest: Vec<(String, crate::scout_away::AwayFinding, String)> = Vec::new();
        for letter in &looks {
            for finding in &letter.found {
                if finding.key.starts_with(AWAY_ASK_KEY) {
                    continue;
                }
                if let Some(pos) = newest.iter().position(|(k, _, _)| k == &finding.key) {
                    newest[pos] = (finding.key.clone(), finding.clone(), letter.at.clone());
                } else {
                    newest.push((finding.key.clone(), finding.clone(), letter.at.clone()));
                }
            }
        }
        let read_prs = looks
            .iter()
            .rev()
            .find(|l| l.read)
            .map(|l| l.prs.clone());
        let brief_day = looks
            .iter()
            .filter_map(|l| l.brief_day.as_ref())
            .max()
            .cloned();
        let mut pushed_out = Vec::new();
        let state = self.mutate_away_saved(|latest| {
            let seen: HashSet<&str> = latest.seen.iter().map(String::as_str).collect();
            let fresh: Vec<&(String, crate::scout_away::AwayFinding, String)> = newest
                .iter()
                .filter(|(k, _, _)| !seen.contains(k.as_str()))
                .collect();
            let last_brief_key = fresh
                .iter()
                .rev()
                .find(|(k, _, _)| k.starts_with("brief:"))
                .map(|(k, _, _)| k.as_str());
            let mut cards = Vec::new();
            for (k, finding, at_str) in &fresh {
                if k.starts_with("brief:") && Some(k.as_str()) != last_brief_key {
                    continue;
                }
                let mut fact = fact_of(finding);
                let mut chips = fact.chips.unwrap_or_default();
                chips.push(crate::scout::types::ScoutChip::new(
                    "while your PC was off",
                    crate::scout::types::ScoutTone::Quiet,
                ));
                fact.chips = Some(chips);
                let at = chrono::DateTime::parse_from_rfc3339(at_str)
                    .unwrap_or_else(|_| self.deps.now());
                cards.push(card_of(fact, new_card_id(), at, false));
            }
            let new_brief = cards.iter().any(|c| c.fact.key.starts_with("brief:"));
            let mut next = latest.clone();
            let existing: Vec<ScoutCard> = if new_brief {
                next.cards
                    .into_iter()
                    .filter(|c| !c.fact.key.starts_with("brief:"))
                    .collect()
            } else {
                next.cards
            };
            next.cards = with_new_cards(&existing, &cards);
            pushed_out = Self::pushed_out(latest, &existing, &next.cards);
            for letter in &looks {
                for key in &letter.told {
                    if !next.seen.iter().any(|s| s == key) {
                        next.seen.push(key.clone());
                    }
                }
            }
            for card in &cards {
                if !next.seen.iter().any(|s| s == &card.fact.key) {
                    next.seen.push(card.fact.key.clone());
                }
            }
            if next.seen.len() > MAX_SCOUT_SEEN {
                let start = next.seen.len() - MAX_SCOUT_SEEN;
                next.seen.drain(..start);
            }
            if let Some(prs) = &read_prs {
                next.prs = prs.clone();
            }
            if let Some(day) = &brief_day
                && next.last_brief_day.as_deref().is_none_or(|d| day.as_str() > d)
            {
                next.last_brief_day = Some(day.clone());
                // The next brief counts from this one, not from the last one written here.
                if let Some(look) = looks.iter().rev().find(|l| l.brief_day.as_ref() == Some(day)) {
                    next.last_brief_at = Some(look.at.clone());
                }
            }
            next
        })?;
        self.let_go_of(&pushed_out, PUSHED_OUT);
        for letter in &looks {
            let at = chrono::DateTime::parse_from_rfc3339(&letter.at)
                .unwrap_or_else(|_| self.deps.now());
            let raised: Vec<ScoutLogItem> = letter
                .found
                .iter()
                .map(|f| ScoutLogItem {
                    key: f.key.clone(),
                    said: f.said.clone(),
                })
                .collect();
            self.log_look(look_entry(&LookEntryInput {
                at,
                raised: &raised,
                aside: &[],
                off: &[],
                github_unread: !letter.read,
                github: None,
                skipped_quiet_hours: false,
                away: true,
            }));
        }
        Ok(state)
    }

    fn mutate_away_saved(&self, change: impl FnOnce(&Kept) -> Kept) -> Result<ScoutState, String> {
        self.try_mutate(|latest| Ok(change(latest)), true)
            .map_err(|_| "Scout's away results could not be kept.".into())
    }

    pub fn log_checked(&self)->Result<ScoutLogSnapshot,String>{
        self.state_checked()?;
        let entries={
            let _local=self.log_write_lock.lock().unwrap_or_else(|e|e.into_inner());
            let entries=self.checked_log()?;
            self.state.lock().unwrap_or_else(|e|e.into_inner()).look_log=Some(entries.clone());
            entries
        };
        let since_ms=self.deps.now().timestamp_millis()-SCOUT_LOG_DAYS*86_400_000;
        Ok(ScoutLogSnapshot{entries,held:self.deps.held_alerts_checked(since_ms)?})
    }

    pub fn log(&self) -> ScoutLogSnapshot {
        ScoutLogSnapshot {
            entries: self.load_log(),
            held: self.held_in_log(),
        }
    }

    pub fn why_brief(&self) -> String {
        let log = self.load_log();
        let held = self.held_in_log();
        scout_log_brief_in(&log, &held, self.deps.now(), &|at| self.deps.log_time(at))
    }

    pub fn teammate_id(&self) -> Option<String> {
        self.load().settings.teammate_id
    }

    pub fn start(self: &Arc<Self>, first_look_ms: u64) {
        self.reconcile_pending();
        let mut from = self.load();
        if from.settings.on && from.settings.watches.comments && from.comments.is_none() {
            let at = iso_string(self.deps.now());
            self.mutate(|latest| {
                let mut next = latest.clone();
                if next.settings.watches.comments && next.comments.is_none() {
                    next.comments = Some(CommentWatch::at(&at));
                }
                next
            });
            from = self.load();
        }
        if from.cards.iter().any(|c| c.reading) {
            self.mutate(|latest| {
                let mut next = latest.clone();
                for card in &mut next.cards {
                    if !next.pending_looks.values().any(|look| look.card_ids.contains(&card.card_id)) {
                        card.reading = false;
                    }
                }
                next
            });
        }
        // A fix that was being prepared when Locust closed (0.828): its copy goes, and the card says so.
        let cut: Vec<ScoutCard> = from
            .cards
            .iter()
            .filter(|c| matches!(c.fix, Some(ScoutFix::Preparing { .. })))
            .cloned()
            .collect();
        if !cut.is_empty()
            && let Ok(_prepare)=self.deps.files().gate(self::store::PREPARE_GATE,true)
            && let Ok(_action)=self.checked_fix_action()
            && let Some(current)=self.current_for_work()
        {
            let observed:Vec<_>=current.cards.into_iter().filter(|c|matches!(c.fix,Some(ScoutFix::Preparing{..}))).collect();
            let mut stopped=Vec::new();
            if self.try_mutate(|latest| {
                let mut next = latest.clone();
                for card in &mut next.cards {
                    if let Some(ScoutFix::Preparing { name, .. }) = &card.fix
                        && observed.iter().any(|was|was.card_id==card.card_id&&was.fix==card.fix)
                    {
                        stopped.push(card.clone());
                        card.fix = Some(ScoutFix::Unfixed {
                            name: name.clone(),
                            why: "Locust closed while it was being prepared.".into(),
                            mission_id: None,
                        });
                    }
                }
                Ok(next)
            },false).is_ok(){self.let_go_of(&stopped,"Locust closed while the fix was being prepared.");}
        }
        let pending_comment_turns: Vec<String> = from.comment_turns.keys().cloned().collect();
        for mission_id in pending_comment_turns {
            self.answer_comment(&mission_id);
        }
        self.restart(&from.settings);
        if from.settings.on && !self.disposed.load(Ordering::SeqCst) {
            let weak: Weak<Self> = Arc::downgrade(self);
            let h = self.scheduler.later(
                first_look_ms,
                Box::new(move || {
                    if let Some(me) = weak.upgrade() {
                        me.state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .first_look_handle = None;
                        me.due(None);
                    }
                }),
            );
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.first_look_handle = Some(h);
        }
    }

    pub fn turn_on(self: &Arc<Self>, route: Option<&ScoutRoute>) -> TurnOnOutcome {
        let from = self.load();
        let mut teammate_id = from.settings.teammate_id.clone();
        let exists = teammate_id
            .as_deref()
            .is_some_and(|id| self.deps.teammate_exists(id).unwrap_or(false));
        if !exists {
            let Some(route) = route else {
                return TurnOnOutcome::Refused(
                    "Scout needs a model to read with: install OpenCode for a free one, then turn it on."
                        .to_owned(),
                );
            };
            match self.deps.make_teammate(route) {
                Ok(id) => teammate_id = Some(id),
                Err(err) => return TurnOnOutcome::Refused(err),
            }
        }
        let at = iso_string(self.deps.now());
        let state = self.mutate(|latest| {
            let mut next = latest.clone();
            next.settings.on = true;
            next.settings.teammate_id = teammate_id.clone();
            if next.settings.watches.comments && next.comments.is_none() {
                next.comments = Some(CommentWatch::at(&at));
            }
            next
        });
        self.restart(&state.settings);
        TurnOnOutcome::Ok(self.look())
    }

    pub fn set(self: &Arc<Self>, change: &ScoutChange) -> ScoutState {
        self.set_settings(change, false).unwrap_or_else(|_| self.state())
    }

    /// The Settings switch must not appear to save a change the profile refused.
    pub fn set_from_settings(self: &Arc<Self>, change: &ScoutChange) -> Result<ScoutState, String> {
        self.state_checked()?;
        self.set_settings(change, true)
    }

    fn change_kept(latest:&Kept,change:&ScoutChange,at:&str)->Kept{
        let mut next=latest.clone();
        let preserved_id=latest.settings.teammate_id.clone();
        next.settings=apply_settings_change(&latest.settings,change);
        next.settings.teammate_id=preserved_id;
        if next.settings.on && next.settings.watches.comments
            && (!latest.settings.watches.comments||next.comments.is_none()){
            next.comments=Some(CommentWatch::at(at));
        }
        next
    }

    fn set_settings(self: &Arc<Self>, change: &ScoutChange, must_write: bool) -> Result<ScoutState, String> {
        let at=iso_string(self.deps.now());
        let mut before=None;
        let state=self.try_mutate(|latest| {
            before=Some(latest.settings.clone());
            Ok(Self::change_kept(latest,change,&at))
        },must_write)?;
        self.settings_effects(before.expect("saved Scout change has a previous setting"),state)
    }

    fn settings_effects(self:&Arc<Self>,before:ScoutSettings,state:ScoutState)->Result<ScoutState,String>{
        if before.watches.comments && !state.settings.watches.comments {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.held_comments.clear();
            st.held_comment_watch = None;
        }
        if state.settings.every_minutes != before.every_minutes
            || state.settings.on != before.on
            || state.settings.watches.comments != before.watches.comments
        {
            self.restart(&state.settings);
        }
        if (before.quiet,before.brief_at)!=(state.settings.quiet,state.settings.brief_at){
            let away=self.away.lock().unwrap_or_else(|e|e.into_inner()).as_ref().and_then(std::sync::Weak::upgrade);
            if let Some(away)=away{away.hours_changed(state.settings.quiet,state.settings.brief_at);}
        }
        if before.on && !state.settings.on {
            self.stop_looks(OFF_SAYS);
            return Ok(self.state());
        }
        let before_fixes_on = before.fixes.as_ref().is_some_and(|f| f.on);
        let after_fixes_on = state.settings.fixes.as_ref().is_some_and(|f| f.on);
        if before_fixes_on
            && !after_fixes_on
            && self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .fixing_fix_id
                .is_some()
        {
            self.deps
                .fix_stop("Scout was turned off, so the fix stopped.");
        }
        Ok(state)
    }

    fn fix_of(
        &self,
        card_id: &str,
        fix: Option<ScoutFix>,
        count_fix_at: Option<DateTime<FixedOffset>>,
    ) -> ScoutState {
        self.mutate(|latest| {
            let mut next = latest.clone();
            if let Some(at) = count_fix_at {
                next.today = Some(counted(latest.today.as_ref(), at, TodayCount::Fixes));
            }
            for card in &mut next.cards {
                if card.card_id == card_id {
                    card.fix = fix.clone();
                }
            }
            next
        })
    }

    /// Older cards a save pushed past the most that are kept. One whose Apply is not confirmed keeps its copy.
    fn pushed_out(latest: &Kept, before: &[ScoutCard], after: &[ScoutCard]) -> Vec<ScoutCard> {
        before
            .iter()
            .filter(|c| !after.iter().any(|kept| kept.card_id == c.card_id))
            .filter(|c| !c.fix.as_ref().and_then(ScoutFix::fix_id).is_some_and(|id| latest.apply_attempts.contains(id)))
            .cloned()
            .collect()
    }

    fn let_go_of(&self, cards: &[ScoutCard], why: &str) {
        for card in cards {
            let Some(fix_id) = card.fix.as_ref().and_then(ScoutFix::fix_id) else {
                continue;
            };
            let active = self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .fixing_fix_id
                .as_deref()
                == Some(fix_id);
            if active {
                self.deps.fix_stop(why);
            } else {
                self.deps.fix_discard(fix_id);
            }
        }
    }

    pub fn prepare_fix(self: &Arc<Self>, card_id: &str) {
        let Some(from)=self.current_for_work() else{return;};
        let preparing=from.cards.iter().any(|c|matches!(c.fix,Some(ScoutFix::Preparing{..})));
        let prepare=match self.deps.files().gate(self::store::PREPARE_GATE,preparing){
            Ok(gate)=>gate,
            Err(_)=>{
                // Do not replace a live receipt with Held just because a
                // second window tried the same card.
                self.mutate(|latest|{
                    let mut next=latest.clone();
                    if let Some(card)=next.cards.iter_mut().find(|c|c.card_id==card_id&&c.fix.is_none()){
                        card.fix=Some(ScoutFix::Held{why:"Scout is preparing another fix. Press Prepare again when that one is done.".into()});
                    }
                    next
                });
                return;
            }
        };
        let Some(from)=self.current_for_work() else{return;};
        let Some(settings) = from.settings.fixes.as_ref() else {
            return;
        };
        let card = from.cards.iter().find(|one| one.card_id == card_id);
        let failing_re = crate::invariants::regex(r"^check:.*:fails$");
        if !self.deps.has_fixes()
            || !settings.on
            || !from.settings.on
            || !card.is_some_and(|c| failing_re.is_match(&c.fact.key))
        {
            return;
        }
        let Some(card) = card else {
            return;
        };
        let Some(kept_check) = from.last_check.as_ref() else {
            return;
        };
        // The fix is made from the project that is open now, with its check's command: the card has to be its own.
        let project = self.deps.workspace_id();
        if !kept_check.made(project.as_deref(), &card.fact.key) {
            self.fix_of(
                card_id,
                Some(ScoutFix::Held {
                    why: "This check failed in another project. Open that project, then press Prepare again.".into(),
                }),
                None,
            );
            return;
        }
        let Some(last_check) = kept_check.of(project.as_deref()).filter(|c| !c.passed) else {
            return;
        };
        let Some(command) = last_check.command.clone() else {
            return;
        };
        let mate = self
            .deps
            .team()
            .unwrap_or_default()
            .into_iter()
            .find(|one| {
                Some(&one.teammate_id) == settings.teammate_id.as_ref()
                    && Some(&one.teammate_id) != from.settings.teammate_id.as_ref()
            });
        let Some(mate) = mate else {
            self.fix_of(
                card_id,
                Some(ScoutFix::Held {
                    why: "No teammate is picked to prepare fixes, so Scout did not prepare one. Pick one in Settings > General, under Scout.".into(),
                }),
                None,
            );
            return;
        };
        let now = self.deps.now();
        let used = if from.today.as_ref().is_some_and(|t| t.day == scout_day(now)) {
            from.today.as_ref().and_then(|t| t.fixes).unwrap_or(0)
        } else {
            0
        };
        if used >= settings.per_day {
            let word = if settings.per_day == 1 {
                "fix is".to_owned()
            } else {
                format!("{} fixes are", settings.per_day)
            };
            self.fix_of(
                card_id,
                Some(ScoutFix::Held {
                    why: format!(
                        "Today’s {word} used, so Scout did not prepare one. It can again tomorrow, or raise the limit in Settings > General, under Scout."
                    ),
                }),
                None,
            );
            return;
        }
        let fix_id = new_fix_id();
        struct ClearFixing {
            weak: std::sync::Weak<Scout>,
            fix_id: String,
        }
        impl Drop for ClearFixing {
            fn drop(&mut self) {
                if let Some(me) = self.weak.upgrade() {
                    let mut st = me.state.lock().unwrap_or_else(|e| e.into_inner());
                    if st.fixing_fix_id.as_deref() == Some(self.fix_id.as_str()) {
                        st.fixing_fix_id = None;
                    }
                }
            }
        }
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.fixing_fix_id.is_some() {
                drop(st);
                self.fix_of(
                    card_id,
                    Some(ScoutFix::Held {
                        why: "Scout is preparing another fix. Press Prepare again when that one is done.".into(),
                    }),
                    None,
                );
                return;
            }
            st.fixing_fix_id = Some(fix_id.clone());
        }
        let guard = ClearFixing {
            weak: Arc::downgrade(self),
            fix_id: fix_id.clone(),
        };
        if self.try_mutate(|latest|{
            let mut next=latest.clone();
            if !latest.settings.on||!latest.settings.fixes.as_ref().is_some_and(|f|f.on&&f.teammate_id.as_deref()==Some(mate.teammate_id.as_str())){
                return Err("Scout's fix settings changed.".into());
            }
            let Some(card)=next.cards.iter_mut().find(|c|c.card_id==card_id&&c.fix.is_none()) else{
                return Err("That Scout card changed.".into());
            };
            card.fix=Some(ScoutFix::Preparing{fix_id:fix_id.clone(),name:mate.name.clone(),since:iso_string(now)});
            next.today=Some(counted(latest.today.as_ref(),now,TodayCount::Fixes));
            Ok(next)
        },true).is_err(){return;}

        let weak = Arc::downgrade(self);
        let card_id_owned = card_id.to_owned();
        let deps = self.deps.clone();
        let req = FixPrepareReq {
            fix_id: fix_id.clone(),
            teammate_id: mate.teammate_id,
            name: mate.name.clone(),
            command,
        };
        std::thread::spawn(move || {
            let _prepare=prepare;
            let _guard = guard;
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                deps.fix_prepare(&req)
            }))
            .unwrap_or_else(|_| ScoutFixOutcome::Unfixed {
                why: "Preparing the fix stopped unexpectedly.".into(),
                mission_id: None,
            });
            let Some(me) = weak.upgrade() else {
                if matches!(outcome, ScoutFixOutcome::Unfixed { .. }) {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        deps.fix_discard(&fix_id);
                    }));
                }
                return;
            };
            drop(_guard);
            let Some(known)=me.current_for_work() else{return;};
            let still = known.cards.into_iter().find(|one|one.card_id==card_id_owned);
            let still_preparing = still.and_then(|c| c.fix).is_some_and(|f| {
                matches!(f, ScoutFix::Preparing { fix_id: ref id, .. } if id == &fix_id)
            });
            if !still_preparing {
                deps.fix_discard(&fix_id);
                return;
            }
            // Special case (`scout.ts:940-941`): discard the copy when unfixed, map ready/unfixed onto the card.
            let prepared_id=fix_id.clone();
            let next_fix = match outcome {
                ScoutFixOutcome::Ready {
                    files,
                    added,
                    removed,
                    mission_id,
                } => ScoutFix::Ready {
                    fix_id,
                    name: mate.name,
                    files,
                    added,
                    removed,
                    mission_id,
                },
                ScoutFixOutcome::Unfixed { why, mission_id } => {
                    deps.fix_discard(&fix_id);
                    ScoutFix::Unfixed {
                        name: mate.name,
                        why,
                        mission_id,
                    }
                }
            };
            // Do not erase a copy merely because the shared store cannot
            // be read. A known displaced card is handled above.
            let _=me.try_mutate(|latest|{
                let mut next=latest.clone();
                let Some(card)=next.cards.iter_mut().find(|c|c.card_id==card_id_owned&&matches!(c.fix.as_ref(),Some(ScoutFix::Preparing{fix_id,..}) if fix_id==&prepared_id))else{
                    return Err("That Scout card changed.".into());
                };
                card.fix=Some(next_fix);
                Ok(next)
            },true);

        });
    }

    /// A ready fix into the folder (0.828, scout-fix.ts), beside the person's own edits; refused
    /// where they changed the same files.
    pub fn apply_fix(&self, card_id: &str) -> ScoutState {
        let Ok(_action)=self.checked_fix_action() else{return self.state();};
        self.apply_fix_with(card_id, |_| Ok(()), |id|Ok(self.deps.fix_apply(id))).unwrap_or_else(|_|self.state())
    }

    // One short profile action lease covers the exact card/copy's admitted
    // operation and its receipt. Other desktop owners fail promptly rather
    // than racing Skip/Discard or applying the same ready card again.
    fn checked_fix_action(&self)->Result<(std::sync::MutexGuard<'_,()>,crate::shared_write::Locked),String>{
        let local=match self.fix_actions.try_lock() {
            Ok(guard)=>guard,
            // The worker is gone, not busy. The shared durable reservation
            // (if one was admitted) still protects that particular copy.
            Err(std::sync::TryLockError::Poisoned(error))=>{
                let guard=error.into_inner();self.fix_actions.clear_poison();guard
            }
            Err(std::sync::TryLockError::WouldBlock)=>return Err("Scout is already working on a card. Try again.".into()),
        };
        let shared=self.deps.files().gate(self::store::ACTION_GATE,true)
            .map_err(|_|"Scout is already working on a card. Try again.")?;
        Ok((local,shared))
    }

    pub fn apply_fix_checked(&self,card_id:&str,folder:&std::path::Path)->Result<ScoutState,String>{
        self.state_checked()?;
        let _action=self.checked_fix_action()?;
        // A refusal that comes before any writing must not leave a reservation: the next press would then
        // say the fix may already have been applied.
        if let Some(kept)=self.current_for_work()
            && let Some(ScoutFix::Ready{fix_id,..})=kept.cards.iter().find(|c|c.card_id==card_id).and_then(|c|c.fix.as_ref())
            && !kept.apply_attempts.contains(fix_id)
        {
            self.deps.fix_ready_to_apply(fix_id,folder)?;
        }
        self.apply_fix_with(card_id,|id|self.deps.fix_check_folder(id,folder),|id|self.deps.fix_apply_in(id,folder))
    }

    fn apply_fix_with(&self,card_id:&str,check:impl FnOnce(&str)->Result<(),String>,bring:impl FnOnce(&str)->Result<FixApplyResult,String>)->Result<ScoutState,String>{
        if !self.deps.has_fixes() {return Ok(self.state());}
        let mut target=None;
        let state=self.try_mutate(|latest|{
            let mut next=latest.clone();
            let Some(ScoutFix::Ready{fix_id,name,mission_id,..})=latest.cards.iter().find(|c|c.card_id==card_id).and_then(|c|c.fix.as_ref()) else {
                return Ok(next);
            };
            if latest.apply_attempts.contains(fix_id) {
                return Err("Applying this fix has not been confirmed. Check the folder before trying again.".into());
            }
            check(fix_id)?;
            target=Some((fix_id.clone(),name.clone(),mission_id.clone()));
            // Write the exact copy's admitted reservation BEFORE touching
            // files. A worker/desktop dying during the copy operation cannot
            // turn that unknown outcome into permission to apply it again.
            next.apply_attempts.insert(fix_id.clone());
            Ok(next)
        },true)?;
        let Some((fix_id,name,mission_id))=target else{return Ok(state);};
        let brought = match bring(&fix_id) {
            Ok(brought) => brought,
            Err(why) => {
                // Refused before the copy was opened: nothing was written, so this press was no attempt.
                if why == self::fix::COPIES_BUSY {
                    self.try_mutate(|latest| {
                        let mut next = latest.clone();
                        next.apply_attempts.remove(&fix_id);
                        Ok(next)
                    }, true)?;
                }
                return Err(why);
            }
        };
        let applied_id = fix_id.clone();
        // Special cases (`scout.ts:1102, 1104, 1106`): map BringIn variants onto applied/stale/unfixed.
        let next_fix = match brought {
            FixApplyResult::Brought(files) => ScoutFix::Applied { files },
            FixApplyResult::YourChanges(files) => ScoutFix::Stale {
                fix_id,
                name,
                files,
                mission_id,
            },
            FixApplyResult::Nothing => ScoutFix::Unfixed {
                name,
                why: "Its copy holds no change to apply.".into(),
                mission_id: Some(mission_id),
            },
            FixApplyResult::Gone => ScoutFix::Unfixed {
                name,
                why: "Its copy is gone, so there is nothing to apply. Prepare it again.".into(),
                mission_id: Some(mission_id),
            },
        };
        let applied = matches!(next_fix, ScoutFix::Applied { .. });
        self.try_mutate(|latest| {
            let mut next = latest.clone();
            let Some(one)=next.cards.iter_mut().find(|one| one.card_id == card_id &&
                one.fix.as_ref().and_then(ScoutFix::fix_id)==Some(applied_id.as_str())) else {
                // The exact card no longer exists. Keep its protective
                // reservation (never attach an effect to a different card).
                return Err("Scout could not record this fix's answer. Check the folder.".into());
            };
            one.fix = Some(next_fix.clone());
            if applied {one.fact.urgency = ScoutUrgency::Later;}
            next.apply_attempts.remove(&applied_id);
            Ok(next)
        },true)
    }

    /// The fix set aside: its copy goes, and the card stays as Locust wrote it.
    pub fn skip_fix(&self, card_id: &str) -> ScoutState {
        self.skip_fix_saved(card_id,false).unwrap_or_else(|_|self.state())
    }

    fn skip_fix_saved(&self,card_id:&str,must_write:bool)->Result<ScoutState,String>{
        let mut discarded=None;
        let state=self.try_mutate(|latest|{
            let mut next=latest.clone();
            if let Some(card)=next.cards.iter_mut().find(|c| c.card_id==card_id)
                && !matches!(card.fix,None|Some(ScoutFix::Preparing{..})){
                discarded=Some(card.clone());
                card.fix=None;
            }
            Ok(next)
        },must_write)?;
        if let Some(card)=discarded{self.let_go_of(&[card],"Skipped.");}
        Ok(state)
    }

    /// Prepared again from the folder as it is now: after it could not be
    /// applied, could not be made, or was held.
    pub fn fix_again(self: &Arc<Self>, card_id: &str) -> ScoutState {
        self.fix_again_saved(card_id,false).unwrap_or_else(|_|self.state())
    }

    fn fix_again_saved(self:&Arc<Self>,card_id:&str,must_write:bool)->Result<ScoutState,String>{
        let mut discarded=None;
        self.try_mutate(|latest|{
            let mut next=latest.clone();
            if let Some(card)=next.cards.iter_mut().find(|c|c.card_id==card_id)
                && matches!(card.fix,Some(ScoutFix::Stale{..}|ScoutFix::Unfixed{..}|ScoutFix::Held{..})){
                discarded=Some(card.clone());
                card.fix=None;
            }
            Ok(next)
        },must_write)?;
        if let Some(card)=discarded{
            self.let_go_of(&[card],"Prepared again.");
            self.prepare_fix(card_id);
        }
        Ok(self.state())
    }

    pub fn dismiss(&self,card_id:&str,how:Option<ScoutOutcome>)->ScoutState{
        self.dismiss_saved(card_id,how,false).unwrap_or_else(|_|self.state())
    }

    fn dismiss_saved(&self,card_id:&str,how:Option<ScoutOutcome>,must_write:bool)->Result<ScoutState,String>{
        let mut removed=None;
        let state=self.try_mutate(|latest| {
            let mut next=latest.clone();
            let Some(card)=latest.cards.iter().find(|c|c.card_id==card_id)else{return Ok(next);};
            removed=Some(card.clone());
            next.cards.retain(|one|one.card_id!=card_id);
            let Some(watch)=watch_of_key(&card.fact.key) else{return Ok(next);};
            let Some(week)=next.week.as_mut()else{return Ok(next);};
            let tz=*self.deps.now().offset();
            let card_day=DateTime::parse_from_rfc3339(&card.at)
                .map(|d|scout_day(d.with_timezone(&tz))).unwrap_or_default();
            if card_day<week.from{return Ok(next);}
            match how.unwrap_or(ScoutOutcome::Dismissed){
                ScoutOutcome::Dismissed=>{week.watch_mut(watch).dismissed+=1;week.dismissed+=1;}
                ScoutOutcome::Sent=>{week.watch_mut(watch).used+=1;week.sent+=1;}
                ScoutOutcome::Changed=>{week.watch_mut(watch).used+=1;week.changed+=1;}
            }
            Ok(next)
        },must_write)?;
        if let Some(card)=removed{self.let_go_of(&[card],"The card was dismissed, so the fix stopped.");}
        Ok(state)
    }

    pub fn tune(self:&Arc<Self>,card_id:&str)->ScoutState{
        self.tune_saved(card_id,false).unwrap_or_else(|_|self.state())
    }

    fn tune_saved(self:&Arc<Self>,card_id:&str,must_write:bool)->Result<ScoutState,String>{
        let at=iso_string(self.deps.now());
        let mut before=None;
        let state=self.try_mutate(|latest|{
            let mut next=latest.clone();
            if let Some(tune)=latest.cards.iter().find(|c|c.card_id==card_id).and_then(|c|c.fact.tune.as_ref()){
                let change=if let Some(watch_off)=tune.watch_off{
                    let mut watches=types::ScoutWatchesPatch::default();
                    match watch_off{
                        ScoutWatchKey::Github=>watches.github=Some(false),
                        ScoutWatchKey::Teammates=>watches.teammates=Some(false),
                        ScoutWatchKey::Check=>watches.check=Some(false),
                    }
                    Some(ScoutChange{watches:Some(watches),..Default::default()})
                }else{tune.every_minutes.map(|every|ScoutChange{every_minutes:Some(every),..Default::default()})};
                if let Some(change)=change{
                    before=Some(latest.settings.clone());
                    next=Self::change_kept(latest,&change,&at);
                }
            }
            next.cards.retain(|c|c.card_id!=card_id);
            Ok(next)
        },must_write)?;
        if let Some(before)=before{self.settings_effects(before,state)}else{Ok(state)}
    }

    /// `opened` is what the editor showed when the person began. A note Scout added since was never in front of
    /// them, so saving does not take it away.
    fn notes_kept(latest:&Kept, text:&str, opened:Option<&str>)->Kept {
        let mut next=latest.clone();
        next.notes=notes_from(text);
        if let Some(opened)=opened {
            let shown=notes_from(opened);
            for note in &latest.notes {
                if !notes_from(note).iter().all(|line|shown.contains(line)||next.notes.contains(line)) {
                    next.notes.push(note.clone());
                }
            }
            if next.notes.len()>MAX_SCOUT_NOTES {
                let start=next.notes.len()-MAX_SCOUT_NOTES;
                next.notes.drain(..start);
            }
        }
        next
    }
    pub fn save_notes(&self, text: &str) -> ScoutState {
        self.mutate(|latest| Self::notes_kept(latest,text,None))
    }

    /// Browser and Settings writes share the existing kept state and file
    /// owner, but cannot turn a damaged saved record into an empty one.
    /// Check before load(): its legacy recovery renames damaged files.
    fn checked_kept(&self)->Result<Kept,String> {
        const REFUSED:&str="Scout’s record could not be read. Nothing was changed.";
        let files=self.deps.files();
        let native=match &files{
            ScoutFiles::Store(store)=>store.root().join(SCOUT_FILE),
            ScoutFiles::Paths{file,..}=>file.clone(),
        };
        let mut paths=vec![native];if let Some(electron)=files.electron_scout_path(){paths.push(electron);}
        for path in paths{
            let Some(record)=self::store::checked_receipt(&path,8*1024*1024).map_err(|_|REFUSED)?else{continue;};
            if !record.is_object()
                || record.get("settings").is_some_and(|v|!v.is_object())
                || ["cards","notes","prs","applyAttempts"].iter().any(|key|record.get(*key).is_some_and(|v|!v.is_array()))
                || ["pendingLooks","commentTurns"].iter().any(|key|record.get(*key).is_some_and(|v|!v.is_object())){
                return Err(REFUSED.into());
            }
            let mut parsed=Kept::from_json(&record);
            parsed.model_said=record.get("modelSaid").and_then(Value::as_str).map(str::to_owned);
            if record["cards"].as_array().is_some_and(|rows|rows.len()!=parsed.cards.len())
                || record["prs"].as_array().is_some_and(|rows|rows.len()!=parsed.prs.len())
                || record["notes"].as_array().is_some_and(|rows|rows.iter().any(|row|!row.is_string()))
                || record["applyAttempts"].as_array().is_some_and(|rows|rows.iter().any(|row|!row.as_str().is_some_and(self::fix::is_fix_id)))
                || record["pendingLooks"].as_object().is_some_and(|rows|rows.len()!=parsed.pending_looks.len()
                    || rows.values().any(|row|row.get("retrying").is_some_and(|v|!v.is_boolean())))
                || record["commentTurns"].as_object().is_some_and(|rows|rows.len()!=parsed.comment_turns.len()){
                return Err(REFUSED.into());
            }
            return Ok(parsed);
        }
        Ok(Kept::default())
    }

    pub fn save_notes_checked(&self,text:&str)->Result<ScoutState,String>{
        self.save_edited_notes(text,None)
    }

    pub fn save_edited_notes(&self,text:&str,opened:Option<&str>)->Result<ScoutState,String>{
        self.state_checked()?;
        self.try_mutate(|latest|Ok(Self::notes_kept(latest,text,opened)),true)
    }

    fn pending_event(&self,mission_id:&str,kept:&Kept)->bool{
        let mut st=self.state.lock().unwrap_or_else(|e|e.into_inner());
        let Some(receipt)=kept.pending_looks.get(mission_id).filter(|r|!r.retrying)else{
            st.owned_looks.remove(mission_id);
            if let Some(old)=st.pending.remove(mission_id)&&let Some(h)=old.expires_handle{
                drop(st);self.scheduler.cancel(h);
            }
            return false;
        };
        st.pending.entry(mission_id.to_owned()).or_insert_with(||receipt.clone());
        true
    }

    pub fn provider_refused(self:&Arc<Self>,mission_id:&str,why:&str){
        let Some(kept)=self.current_for_work() else{return;};
        if self.pending_event(mission_id,&kept){self.gave_up(mission_id,why);}
    }

    /// The ask on this card was sent as `mission_id`, whose answer comes back as a card. An error means that could
    /// not be saved, so it will not.
    pub fn sent_comment(
        &self,
        card_id: &str,
        mission_id: &str,
        teammate_id: &str,
    ) -> Result<ScoutState, String> {
        let team = self.deps.team().unwrap_or_default();
        let name = team
            .into_iter()
            .find(|m| m.teammate_id == teammate_id)
            .map(|m| m.name)
            .unwrap_or_else(|| "Your teammate".to_owned());
        let state = self.try_mutate(|latest| {
            let Some(card) = latest.cards.iter().find(|c| c.card_id == card_id) else {
                return Ok(latest.clone());
            };
            let Some(ask) = card.fact.comment_ask.clone() else {
                return Ok(latest.clone());
            };
            let mut next = latest.clone();
            next.cards.retain(|c| c.card_id != card_id);
            next.comment_turns.insert(
                mission_id.to_owned(),
                CommentTurn {
                    ask,
                    name: name.clone(),
                },
            );
            if let Some(week) = next.week.as_mut() {
                let tz = *self.deps.now().offset();
                let card_day = DateTime::parse_from_rfc3339(&card.at)
                    .map(|d| scout_day(d.with_timezone(&tz)))
                    .unwrap_or_default();
                if card_day >= week.from {
                    // A comment's ask is not counted among the week's raised cards, so it is not among the sent ones.
                    if let Some(watch) = watch_of_key(&card.fact.key) {
                        week.watch_mut(watch).used += 1;
                        week.sent += 1;
                    }
                }
            }
            Ok(next)
        }, true)?;
        Ok(self.answer_comment(mission_id).unwrap_or(state))
    }

    pub fn answer_comment(&self, mission_id: &str) -> Option<ScoutState> {
        let turn=self.current_for_work()?.comment_turns.get(mission_id)?.clone();
        let answer = self.deps.comment_answer(mission_id)?;
        let fact = match &answer {
            CommentAnswer::Text(text) => {
                comment_answer_fact(&turn.ask, mission_id, &turn.name, Ok(text))
            }
            CommentAnswer::Failed(why) => {
                comment_answer_fact(&turn.ask, mission_id, &turn.name, Err(why))
            }
        };
        let at = self.deps.now();
        let card = card_of(fact.clone(), new_card_id(), at, false);
        let mut pushed_out=Vec::new();
        let state=self.try_mutate(|latest|{
            let mut next=latest.clone();
            if latest.comment_turns.get(mission_id)!=Some(&turn){return Ok(next);}
            next.comment_turns.remove(mission_id);
            if !next.seen.contains(&fact.key) {
                next.cards = with_new_cards(&next.cards, std::slice::from_ref(&card));
                pushed_out = Self::pushed_out(latest, &latest.cards, &next.cards);
                next.seen.push(fact.key.clone());
                if next.seen.len() > MAX_SCOUT_SEEN {
                    let start = next.seen.len() - MAX_SCOUT_SEEN;
                    next.seen.drain(..start);
                }
            }
            Ok(next)
        },false).ok()?;
        self.let_go_of(&pushed_out,PUSHED_OUT);
        let was_raised=state.cards.iter().any(|c|c.card_id==card.card_id);
        if was_raised {
            if state.settings.notify
                && state.settings.on
                && !in_quiet_hours(state.settings.quiet, at)
            {
                self.deps.notify(&card);
            }
            if state.settings.on {
                self.deps.raised(std::slice::from_ref(&card));
            }
        }
        Some(state)
    }

    pub fn edit_post(&self, card_id: &str, message: &str) -> Result<ScoutState, String> {
        self.edit_post_with(card_id,message,false)
    }

    pub fn edit_post_checked(&self,card_id:&str,message:&str)->Result<ScoutState,String>{
        self.state_checked()?;
        self.edit_post_with(card_id,message,true)
    }

    fn edit_post_with(&self,card_id:&str,message:&str,must_write:bool)->Result<ScoutState,String>{
        if message.trim().is_empty() {
            return Err("Write a reply before keeping it.".to_owned());
        }
        let body = message.to_owned();
        self.try_mutate(
            |latest| {
                let mut next = latest.clone();
                let Some(card) = next.cards.iter_mut().find(|c| c.card_id == card_id) else {
                    return Err("That card is gone.".to_owned());
                };
                let Some(post) = card.fact.post.as_mut() else {
                    return Err("That card has nothing to post.".to_owned());
                };
                if post.attempted == Some(true) || post.posted_url.is_some() {
                    return Err(
                        "A comment was already posted or tried for this card, so its text cannot be changed."
                            .to_owned(),
                    );
                }
                post.message = body.clone();
                Ok(next)
            },
            must_write,
        )
    }

    pub fn post(&self, card_id: &str) -> Result<ScoutState, String> {
        let mut target: Option<(String, u64, String)> = None;
        self.try_mutate(
            |latest| {
                let mut next = latest.clone();
                let Some(card) = next.cards.iter_mut().find(|c| c.card_id == card_id) else {
                    return Err("That card is gone.".to_owned());
                };
                let Some(post) = card.fact.post.as_mut() else {
                    return Err("That card has nothing to post.".to_owned());
                };
                if post.attempted == Some(true) || post.posted_url.is_some() {
                    return Err("A comment was already posted or tried for this card.".to_owned());
                }
                if post.message.trim().is_empty() {
                    return Err("The comment is empty. Nothing was posted.".to_owned());
                }
                target = Some((post.repository.clone(), post.number, post.message.clone()));
                post.attempted = Some(true);
                post.failed = Some(POST_UNCONFIRMED.into());
                Ok(next)
            },
            true,
        )?;
        let (repository, number, message) = target.ok_or_else(|| {
            "That card has nothing to post.".to_owned()
        })?;
        let posted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(||
            self.deps.post_comment(&repository,number,&message)))
            .unwrap_or_else(|_|Err(POST_UNCONFIRMED.into()));
        let state = self.try_mutate(|latest| {
            let mut next = latest.clone();
            if let Some(card) = next.cards.iter_mut().find(|c| c.card_id == card_id)
                && let Some(post) = card.fact.post.as_mut()
                && post.attempted==Some(true) && post.repository==repository && post.number==number && post.message==message
            {
                match &posted {
                    Ok(url) => {
                        post.posted_url = Some(url.clone());
                        post.failed = None;
                    }
                    Err(why) => {
                        post.failed = Some(why.clone());
                    }
                }
                card.fact.urgency = ScoutUrgency::Later;
                Ok(next)
            }else{
                Err(POST_UNCONFIRMED.into())
            }
        },true).map_err(|_|POST_UNCONFIRMED)?;
        posted.map(|_| state)
    }

    pub fn on_run_ended(self: &Arc<Self>, mission_id: &str) {
        self.deps.on_fix_run_ended(mission_id);
        let Some(from)=self.current_for_work() else{return;};
        if self.pending_event(mission_id,&from){
            self.ended(mission_id);
            return;
        }
        if from.comment_turns.contains_key(mission_id) {
            self.answer_comment(mission_id);
            return;
        }
        if from.cards.iter().any(|c| {
            c.fact.key.starts_with("comment-answer:")
                && matches!(
                    &c.fact.open,
                    Some(ScoutOpen::Conversation { mission_id: m, .. }) if m == mission_id
                )
        }) {
            return;
        }
        if from.look_ids.iter().any(|id| id == mission_id) {
            return;
        }
        if let Ok(Some(earlier)) = self.deps.continues_from(mission_id) {
            {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                st.failed_since.retain(|f| f.mission_id != earlier);
            }
            let key = format!("failed:{earlier}");
            if from.cards.iter().any(|c| c.fact.key == key) {
                self.mutate(|latest| {
                    let mut next = latest.clone();
                    next.cards.retain(|c| c.fact.key != key);
                    next
                });
            }
        }
        if !from.settings.on || !from.settings.watches.teammates {
            return;
        }
        if let Ok(Some(failed)) = self.deps.failed_turn(mission_id)
            && failed.teammate_id.as_deref() != from.settings.teammate_id.as_deref()
        {
            self.state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .failed_since
                .push(failed);
        }
    }

    pub fn dispose(&self) {
        self.disposed.store(true, Ordering::SeqCst);
        let (timer, comment_timer, first, deferred, pending_items, has_fixing) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let owned=std::mem::take(&mut st.owned_looks);
            let pending_items=st.pending.drain().map(|(id,look)|(owned.contains(&id),id,look)).collect::<Vec<_>>();
            (
                st.timer_handle.take(),
                st.comment_timer_handle.take(),
                st.first_look_handle.take(),
                st.deferred_handle.take(),
                pending_items,
                st.fixing_fix_id.is_some(),
            )
        };
        // This owner is closing, not every owner of the shared profile.
        // Never mark a look added by the other window as being stopped.
        if pending_items.iter().any(|(owned,_,_)|*owned) {
            self.mutate(|latest|{
                let mut next=latest.clone();
                for (owned,id,_) in &pending_items {
                    if *owned&&let Some(receipt)=next.pending_looks.get_mut(id){receipt.stop_requested=true;}
                }
                next
            });
        }
        if let Some(h) = timer {
            self.scheduler.clear(h);
        }
        if let Some(h) = comment_timer {
            self.scheduler.clear(h);
        }
        if let Some(h) = first {
            self.scheduler.cancel(h);
        }
        if let Some(h) = deferred {
            self.scheduler.cancel(h);
        }
        for (owned,_,look) in pending_items {
            if let Some(h)=look.expires_handle{self.scheduler.cancel(h);}
            if owned{self.deps.stop(&look.run_id);}
        }
        if has_fixing {
            self.deps
                .fix_stop("Locust closed while the fix was being prepared.");
        }
    }
}

trait FactExt {
    fn take_set(&self, take: String, target: &mut Option<String>);
}

impl FactExt for ScoutFact {
    fn take_set(&self, take: String, target: &mut Option<String>) {
        *target = Some(take);
    }
}
