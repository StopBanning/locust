//! COMPARE & BLIND, AND THE JUDGES (Electron `CompareView.tsx` + `main/index.ts` compare handlers).

#[path = "compare_benchmark.rs"]
mod compare_benchmark;
#[path = "compare_scorecard.rs"]
mod compare_scorecard;

use super::*;
use locust_core::benchmark::{
    BenchmarkAnswer, BenchmarkCheck, BenchmarkEntry, BenchmarkRow, BenchmarkRunInput,
    RunCost, benchmark_rows, cost_line,
};
use locust_core::compare::{
    ChangesIn, Compare, CompareRoute, CompareSlotId, CreateCompareInput, JudgePanelMember,
    MAX_COMPARE_SLOTS, MIN_COMPARE_SLOTS, RerunProgress, blind_name, changes_line,
    compare_refusal_of, compare_route_name, compare_slot_key, has_column_instructions, judge_pick_of,
    newest_judge_mission_ids, shuffled_columns,
};
use locust_core::compare_copies::{
    bring_in_compare_worktree, bring_in_copy, compare_root, compare_worktree_changes, copy_diff, copy_line_changes,
    copy_refusal, discard_compare_worktrees, ensure_compare_worktree, git_head, is_git_repo,
    make_compare_copy, remove_compare_copies, resolve_compare_page_path,
};
use locust_core::compare_judge::{
    CHECK_FAILED_EVERYWHERE, JudgeChangesKind, JudgedAnswer, JudgedCheck, JudgedCheckOutcome, build_judge_brief,
    check_failed_everywhere, check_note, check_word,
};
use locust_core::compare_reruns::{CompareReruns, CompareRerunsHost};
use locust_core::compare_score::{
    Scorecard, criteria_lines, criteria_weights, drafted_points, panel_pick, panel_vote,
    parse_scorecard, points_draft_request, score_of, weighted, without_scorecard,
};
use locust_core::ledger;
use locust_core::native::{self, Origin, SlotOrigin};
use locust_core::compare_copies::NotBrought;
use locust_core::routine_copy::BringIn;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum CompareComposerMode {
    #[default]
    Direct,
    Compare,
    Blind,
}

impl CompareComposerMode {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Direct => "Direct",
            Self::Compare => "Compare",
            Self::Blind => "Blind",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ComparePick {
    pub(super) runtime: String,
    pub(super) model: String,
    pub(super) account: Option<String>,
    pub(super) effort: Option<String>,
    pub(super) label: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) struct ModelChoice {
    pub(super) key: String,
    pub(super) runtime: String,
    pub(super) model: String,
    pub(super) account: Option<String>,
    pub(super) label: String,
    pub(super) is_free: bool,
}

const COLUMN_PADDING: f32 = 12.0;
// shell.css:14451–14457, 14882–14892 and 14918–14941.
const COLUMN_MIN: f32 = 300.0;
// shell.css:15105–15110 and 18082–18085 reserve a 10px scrollbar gutter.
const COMPARE_GUTTER: f32 = 10.0;
const COLUMN_RAIL: f32 = 168.0;
const COLUMN_HEAD_HEIGHT: f32 = 12.0 + 24.0 + 10.0 + 1.0;
const COLUMN_GAP: f32 = 8.0;

pub(super) fn column_stick_at(head: f32, port: f32, body: f32) -> f32 {
    (head + 8.0).min(port - body - 8.0).round()
}

struct ColumnLayout {
    cell_y: f32,
    body: [f32; 4],
    foot_y: f32,
    // The unshifted laid-out x/width of the actual footer button. The
    // footer is a clipped sibling, not a child of the horizontal port.
    foot_action: [f32; 2],
    head_shift: rune::Live<[f32; 2]>,
    body_shift: rune::Live<[f32; 2]>,
}

impl Default for ColumnLayout {
    fn default() -> Self {
        Self {
            cell_y: 0.0,
            body: [0.0; 4],
            foot_y: 0.0,
            foot_action: [0.0; 2],
            head_shift: rune::Live::new([0.0; 2]),
            body_shift: rune::Live::new([0.0; 2]),
        }
    }
}

impl ColumnLayout {
    /// How far the head and the body slide down to stay in view, never past the gap above the column's foot.
    fn offsets(&self, port: [f32; 4]) -> (f32, f32) {
        let head_y = self.cell_y + COLUMN_PADDING;
        let boundary = self.foot_y - COLUMN_GAP;
        let offset = |natural: f32, sticky: f32, height: f32| {
            (sticky.min(boundary - height) - natural).max(0.0)
        };
        (
            offset(head_y, port[1], COLUMN_HEAD_HEIGHT),
            if head_y <= port[1] {
                offset(self.body[1], port[1] + column_stick_at(COLUMN_HEAD_HEIGHT, port[3], self.body[3]), self.body[3])
            } else { 0.0 },
        )
    }

    fn place(&self, port: [f32; 4]) {
        let (head, body) = self.offsets(port);
        self.head_shift.set([0.0, head]);
        self.body_shift.set([0.0, body]);
    }
}

struct CompareScroll {
    port: [f32; 4],
    columns: [ColumnLayout; MAX_COMPARE_SLOTS],
    feet_shift: rune::Live<[f32; 2]>,
}

impl Default for CompareScroll {
    fn default() -> Self {
        Self { port: [0.0; 4], columns: Default::default(), feet_shift: rune::Live::new([0.0; 2]) }
    }
}

/// CompareView.tsx:577–625, shell.css:15106–15125: the real footer
/// buttons sit below their answer columns. Our footer follows the scroll
/// port's live x offset but is not its descendant. When an actual button
/// takes focus, reveal just its measured span in that sibling port.
fn footer_focus_action(button: El, compare_id: &str, idx: usize) -> El {
    let id = compare_id.to_owned();
    button.on_layout_tx(move |s: &mut State, [x, _, width, _], tx| {
        s.compare.scroll.columns[idx].foot_action = [x, width];
        tx.live_only();
    }).on_focus_change(move |s: &mut State, focused, tx| {
        if !focused || s.compare.active_id.as_deref() != Some(id.as_str()) { return; }
        let scroll = &s.compare.scroll;
        let [x, width] = scroll.columns[idx].foot_action;
        let port_width = scroll.port[2];
        if width <= 0.0 || port_width <= 0.0 { return; }
        let left = x - scroll.port[0];
        let right = left + width;
        let offset = -scroll.feet_shift.get()[0];
        let next = offset.max(right - port_width).min(left).max(0.0);
        if next == offset { return; }
        tx.scroll_to_x("compare-scroll", next);
        tx.live_only();
    })
}

/// A panel owns one serial ledger reader for the missions it actually watches.
/// No file stamp, folder enumeration or Session poll runs on the window. An
/// unchanged/unknown read has nothing to wake for; the next existing data
/// wake can ask again, so two panel readers cannot wake one another forever.
#[derive(Default)]
pub(super) struct PanelLedgerReader {
    job: Latest<(PanelLedgerScope, Arc<HashMap<String, ledger::Snapshot>>)>,
    scope: Option<PanelLedgerScope>,
    raw: Arc<HashMap<String, ledger::Snapshot>>,
    sessions: Arc<Mutex<(Option<(PathBuf, PathBuf)>, HashMap<String, ledger::Session>)>>,
    #[cfg(test)]
    pub(super) gate: Option<Box<dyn FnOnce() + Send>>,
    #[cfg(test)]
    pub(super) requested: usize,
}

#[derive(Clone, PartialEq, Eq)]
struct PanelLedgerScope {
    profile: (PathBuf, PathBuf),
    ids: Vec<String>,
}

impl PanelLedgerReader {
    pub(super) fn set_waker(&self, waker: Waker) { self.job.set_waker(waker); }

    pub(super) fn get(&self, id: &str) -> Option<&ledger::Snapshot> { self.raw.get(id) }

    pub(super) fn belongs_to_profile(&self, store: Option<&crate::store::Store>) -> bool {
        self.scope.as_ref().is_none_or(|scope| store.is_some_and(|store|
            scope.profile.0 == store.root() && scope.profile.1 == store.electron()))
    }

    pub(super) fn poll(&mut self, store: Option<&crate::store::Store>, mut ids: Vec<String>) -> bool {
        ids.sort_unstable(); ids.dedup();
        let Some(store) = store.filter(|_| !ids.is_empty()) else {
            if self.scope.take().is_some() {
                self.job.cancel();
                self.raw = Default::default();
                // The old worker may still finish. It owns the only remaining
                // reference to its sessions and cannot publish in this slot.
                self.sessions = Default::default();
            }
            return false;
        };
        let scope = PanelLedgerScope { profile: (store.root().to_owned(), store.electron().to_owned()), ids };
        let new_scope = self.scope.as_ref() != Some(&scope);
        if new_scope {
            let changed_profile = self.scope.as_ref().is_some_and(|old| old.profile != scope.profile);
            self.scope = Some(scope.clone());
            if changed_profile { self.raw = Default::default(); }
            // Do not draw any previous mount's answer. The worker retains
            // overlapping sessions only when the profile is the same.
        }
        if let Some((landed, raw)) = self.job.take()
            && landed == scope
        {
            let changed = self.raw != raw;
            self.raw = raw;
            return changed;
        }
        if !new_scope && self.job.is_pending() { return false; }
        let store = store.clone();
        let sessions = self.sessions.clone();
        let known = self.raw.clone();
        #[cfg(test)]
        let gate = self.gate.take();
        #[cfg(test)] { self.requested += 1; }
        self.job.request_opt(scope.clone(), move |scope| {
            #[cfg(test)]
            if let Some(gate) = gate { gate(); }
            let mut kept = sessions.lock().unwrap_or_else(|err| err.into_inner());
            if kept.0.as_ref() != Some(&scope.profile) {
                kept.0 = Some(scope.profile.clone());
                kept.1.clear();
            }
            kept.1.retain(|id, _| scope.ids.contains(id));
            let mut next = (*known).clone();
            next.retain(|id, _| scope.ids.contains(id));
            if let Ok(dir) = store.ledger_dir() {
                let electron = store.electron().join("mission-ledger");
                for id in &scope.ids {
                    let session = kept.1.entry(id.clone()).or_insert_with(||
                        ledger::Session::new(dir.clone(), id.clone()).also_read(electron.clone()));
                    // Failure is not an empty conversation or an ended run.
                    if let Ok(snapshot) = session.poll() { next.insert(id.clone(), snapshot); }
                }
            }
            (new_scope || *known != next).then(|| (scope, Arc::new(next)))
        });
        false
    }

    #[cfg(test)]
    pub(super) fn beside_for_test(&self) -> Latest<()> { self.job.sibling() }

    #[cfg(test)]
    pub(super) fn wait_for_answer(&self) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while self.job.is_pending() {
            assert!(std::time::Instant::now() < until, "panel ledger worker did not answer");
            std::thread::yield_now();
        }
    }
}

#[derive(Default)]
pub(super) struct CompareState {
    #[cfg(test)]
    pub(super) file_work_test_gate: Option<Box<dyn FnOnce() + Send>>,
    file_work: rune::Latest<Result<Option<FileReceipt>, String>>,
    file_request: Option<FileRequest>,
    // A missing launch receipt may never have made a comparison. Keep the
    // original words in the box that asked, not in an editable draft.
    held_launches: Vec<HeldLaunch>,
    pub(super) composer_mode: CompareComposerMode,
    pub(super) mode_menu: bool,
    pub(super) picks: Vec<ComparePick>,
    pub(super) changes: bool,
    /// What App.tsx:2877-2895 asks main about the open folder while Compare is on: whether a comparison that edits
    /// would work in the folder itself. The answer is kept with the folder it is about.
    in_place_job: rune::Latest<(PathBuf, bool)>,
    in_place_asked: Option<PathBuf>,
    pub(super) in_place: Option<(PathBuf, bool)>,
    /// A test's smaller copy limits, so a folder is too big to copy without 20,000 files in it.
    #[cfg(test)]
    pub(super) copy_limits: Option<locust_core::routine_copy::Limits>,
    pub(super) effort_menu: Option<usize>,
    pub(super) model_menu: Option<usize>,
    /// The picker was opened from a model's own chip, not as the list of models to tick (Composer.tsx `slotPicker`
    /// against `pickerOpen`).
    pub(super) slot_picker: bool,
    /// The key of the control in the slots row the pointer is on: its words take the hover ink.
    hovered_slot: Option<String>,
    pub(super) compares: Vec<Compare>,
    pub(super) loaded: bool,
    /// App.tsx:2070–2072: one optional list receipt, never a file read
    /// while building or polling the window. A change during a read asks again.
    list_job: Latest<Result<Vec<Compare>, String>>,
    list_asked: Option<(PathBuf, PathBuf)>,
    list_reading: Option<(PathBuf, PathBuf)>,
    list_again: bool,
    startup_recovery: bool,
    /// Startup asked for the clean-up; it waits until the team's worker has joined the shared engine.
    recover_when_joined: bool,
    #[cfg(test)]
    list_test_gate: Option<Box<dyn FnOnce() + Send>>,
    pub(super) active_id: Option<String>,
    /// The conversation a Keep became, and the page it was pressed on: opened as soon as it is listed.
    kept_opening: Option<(String, u64)>,
    pub(super) file_column: Option<ColumnFiles>,
    scroll: CompareScroll,
    focused: Option<(String, CompareSlotId)>,
    pub(super) problem: Option<String>,
    pub(super) snapshots: HashMap<String, ledger::Snapshot>,
    snapshot_profile: Option<(PathBuf, PathBuf)>,
    /// One ledger reader per mission the poll watches, kept between polls: a kept reader reads only what was appended
    /// and lists the ledger folders only when they change. A fresh one each poll listed and stat'd every ledger, for
    /// every column and judge, on every window poll while a comparison was open (review 13 Dec, W2).
    ledger_reader: PanelLedgerReader,
    criteria: HashMap<String, TextEdit>,
    pub(super) three_judges: bool,
    pub(super) judge_picks: [Option<String>; 3],
    judge_picks_for: Option<String>,
    judge_menu: Option<JudgeMenu>,
    judge_admission: Option<Admission<Compare>>,
    draft_admission: Option<Admission<DraftReceipt>>,
    retry_admission: Option<(CompareSlotId, Admission<ColumnReceipt>)>,
    add_admission: Option<Admission<ColumnReceipt>>,
    tune_admission: Option<(bool, Admission<String>)>,
    tune_note_save: Option<Admission<locust_core::tune::PublicTuneLesson>>,
    pub(super) drafting: bool,
    pub(super) draft_mission_id: Option<String>,
    draft_compare_id: Option<String>,
    // Keep the same shared operation through the answer to the point draft.
    draft_operation: Option<locust_core::compare::CompareOperation>,
    draft_wait: Option<DraftWait>,
    draft_resolution: Option<Admission<DraftResolution>>,
    // CompareView.tsx:721–733,797: a refused draft belongs to its own judge box.
    draft_problem: Option<(String, String)>,
    pub(super) reruns: Option<Arc<CompareReruns>>,
    rerun_scope: Option<(PathBuf,PathBuf)>,
    rerun_owner: Option<RerunOwner>,
    rerun_start: Latest<((PathBuf,PathBuf),String,Result<(),String>)>,
    rerun_waker: Arc<Mutex<Option<Waker>>>,
    #[cfg(test)]
    startup_live_read: Option<Box<dyn FnMut() -> Result<Vec<String>, String> + Send>>,
    pub(super) rerun_progress: Arc<Mutex<Vec<RerunProgress>>>,
    pub(super) rerun_dirty: Arc<AtomicBool>,
    rerun_receipt_problems: Arc<Mutex<Vec<String>>>,
    benchmark_problem: Option<(String, String)>,
    benchmark_using: Option<compare_benchmark::SettingModel>,
    add_model_pick: Option<(String, String)>,
    /// Each column's "+12 -3 in 2 files", counted when the comparison loads and when a column's turn ends, never
    /// while drawing (it asks git).
    pub(super) changes_lines: HashMap<(String, CompareSlotId), String>,
    count_job: rune::Latest<Vec<(CompareSlotId, Option<String>)>>,
    count_key: Option<CountKey>,
    #[cfg(test)]
    count_test_gate: Option<Box<dyn FnOnce() + Send>>,
    pub(super) tune_note_mission_id: Option<String>,
    pub(super) tune_note_compare_id: Option<String>,
    pub(super) tune_note_edits: Vec<locust_core::tune::TuneEditOutcome>,
    pub(super) tune_note_saved: Option<locust_core::tune::PublicTuneLesson>,
    pub(super) tune_note_status: Option<String>,
    pub(super) tune_note_error: Option<String>,
    pub(super) tune_combine_mission_id: Option<String>,
    pub(super) tune_combine_compare_id: Option<String>,
    pub(super) tune_combine_instructions: Option<String>,
    pub(super) tune_combine_note: Option<String>,
    pub(super) tune_combine_error: Option<String>,
    /// KeptInstructions.tsx's own state for the kept tune on screen.
    pub(super) kept_offer: KeptOfferState,
    thread_kept_offer: Option<(String, KeptOfferState)>,
    kept_sources: Option<KeptSources>,
    kept_read_job: Latest<KeptSourceReceipt>,
    kept_read_worker: Arc<Mutex<Option<KeptSourceWorker>>>,
    kept_read_asked: Option<KeptSourceKey>,
    #[cfg(test)]
    kept_read_gate: Option<Box<dyn FnOnce() + Send>>,
    #[cfg(test)]
    kept_read_requested: usize,
    kept_writes: Vec<KeptWrite>,
    #[cfg(test)]
    kept_write_gate: Option<Box<dyn FnOnce() + Send>>,
    /// A judge asked while a copy's check still ran (0.811): this comparison's, asked again once every check has said.
    pub(super) judge_waiting: Option<String>,
    /// The comparison and column whose answer was just copied, and when: its tool shows the check for 1.6s
    /// (CompareView.tsx:284-288).
    pub(super) copied: Option<(String, CompareSlotId, std::time::Instant)>,
}

pub(super) fn runtime_display_name(runtime: &str) -> &'static str {
    match runtime {
        "claude" => "Claude Code",
        "codex" => "Codex CLI",
        "opencode" => "OpenCode",
        "cursor" => "Cursor",
        "copilot" => "Copilot CLI",
        "antigravity" => "Antigravity",
        "muse" => "Muse Code",
        "apple" => "Apple Intelligence",
        "kilo" => "Kilo",
        "acp" => "ACP",
        _ => "Agent",
    }
}

pub(super) fn joined_names(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        _ => format!(
            "{} and {}",
            names[..names.len() - 1].join(", "),
            names[names.len() - 1]
        ),
    }
}

/// Port of `threeJudges` in `CompareView.tsx`.
pub(super) fn three_judges(
    choices: &[ModelChoice],
    picked: &[Option<String>; 3],
    count: usize,
) -> Vec<String> {
    let mut chosen: Vec<String> = Vec::new();
    for index in 0..count {
        let want = picked.get(index).and_then(|o| o.as_ref());
        let free = |one: &ModelChoice| -> bool {
            !chosen.contains(&one.key)
                && !picked[index + 1..]
                    .iter()
                    .flatten()
                    .any(|p| p == &one.key)
        };
        let offered = (index > 0)
            .then(|| choices.iter().find(|one| free(one) && one.is_free))
            .flatten()
            .or_else(|| choices.iter().find(|one| free(one)))
            .or_else(|| choices.iter().find(|one| !chosen.contains(&one.key)));
        let held = if let Some(w) = want
            && choices.iter().any(|one| &one.key == w)
            && !chosen.contains(w)
        {
            Some(w.clone())
        } else {
            offered.map(|o| o.key.clone())
        };
        if let Some(h) = held {
            chosen.push(h);
        }
    }
    chosen
}

fn catalog_model<'a>(agent: &'a engine::Models, id: &str) -> Option<&'a engine::Model> {
    agent.models.iter().find(|model| model.id == id).or_else(|| {
        if agent.runtime != "cursor" {
            return None;
        }
        let (family, level) = locust_core::models::split_cursor_model_id(id);
        agent.models.iter().find(|model| {
            let (listed, _) = locust_core::models::split_cursor_model_id(&model.id);
            listed == family && level.as_ref().is_none_or(|effort| model.efforts.contains(effort))
        })
    })
}

/// Cursor routes can carry an effort's id while the catalog names the family once.
fn cursor_family_label(s: &State, runtime: &str, model: &str) -> Option<String> {
    if runtime != "cursor" {
        return None;
    }
    // Electron's routeFamilyName names the family alone; Cursor routes carry no account (only Claude and Codex have
    // accounts), so nothing is added after the name.
    let family = s.models.values().flatten().filter(|agent| agent.runtime == runtime)
        .find_map(|agent| catalog_model(agent, model).filter(|entry| !entry.efforts.is_empty() && !entry.name.is_empty()))?;
    Some(locust_core::teammate_tooltip::route_model_name(runtime, &family.name))
}

/// App.tsx:4850 `compareRouteName`: the person's own name for it, else what a finished run on it reported, else the
/// picker's spelling. A column started with its level in its name keeps it (App.tsx:5170-5171).
fn column_route_name(s: &State, route: &CompareRoute) -> String {
    cursor_family_label(s, &route.runtime, &route.model)
        .filter(|family| !route.label.as_ref().is_some_and(|label| label.starts_with(&format!("{family} · "))))
        .or_else(|| locust_core::compare::shown_route_label(&route.model, route.label.as_deref()))
        .unwrap_or_else(|| {
            let earned = s.resolved_model_names.get(&format!("{}:{}", route.runtime, route.model));
            locust_core::teammate_tooltip::route_model_name_earned(&route.runtime, &route.model, earned.map(String::as_str))
        })
}

fn picker_name(s: &State, pick: &ComparePick) -> String {
    cursor_family_label(s, &pick.runtime, &pick.model)
        .or_else(|| pick.label.clone())
        .unwrap_or_else(|| pick.model.clone())
}

/// A compared model's levels and the one it is on (Composer.tsx:2840-2856).
struct SlotEffort {
    levels: Vec<String>,
    level: String,
}

/// The level chosen for it, else the one its id already names, else its default; `None` where the model lists no
/// levels (`each-compared-model-has-its-own-effort`). What the chip shows is what is sent (App.tsx:5160-5166).
fn slot_effort(pick: &ComparePick, models: &[engine::Models]) -> Option<SlotEffort> {
    let (agent, entry) = models.iter().filter(|agent| agent.runtime == pick.runtime)
        .find_map(|agent| catalog_model(agent, &pick.model).map(|entry| (agent, entry)))?;
    let named = level_in_id(pick).filter(|level| entry.efforts.contains(level));
    let level = pick.effort.clone().or(named)
        .or_else(|| locust_core::effort_levels::default_effort(&entry.efforts, agent.effort.as_deref()))?;
    (!entry.efforts.is_empty()).then(|| SlotEffort { levels: entry.efforts.clone(), level })
}

/// The level a Cursor id names: `cursor-grok-4.7-low`.
fn level_in_id(pick: &ComparePick) -> Option<String> {
    (pick.runtime == "cursor").then(|| locust_core::models::split_cursor_model_id(&pick.model).1).flatten()
}

/// App.tsx `samePick`: the same agent, model and account, whatever its effort.
fn same_pick(left: &ComparePick, right: &ComparePick) -> bool {
    left.runtime == right.runtime && left.model == right.model && left.account == right.account
}

pub(super) fn effort_aria_label(
    slot_index: usize,
    pick: &ComparePick,
    models: &[locust_core::engine::Models],
) -> Option<String> {
    let effort = slot_effort(pick, models)?;
    Some(format!("Effort for model {}: {}", slot_letter(slot_index), effort_words(&effort.level)))
}

/// A level as the person reads it: "Extra high, fast" for `xhigh-fast`.
fn effort_words(level: &str) -> String {
    let (base, fast) = locust_core::effort_levels::split_effort(level);
    format!("{}{}", locust_core::effort_levels::effort_name(base), if fast { ", fast" } else { "" })
}

fn available_choices(s: &State) -> Vec<ModelChoice> {
    let mut base = Vec::new();
    let mut seen = HashSet::new();
    for agent in s.models.values().flatten() {
        for m in &agent.models {
            let key = format!("{}:{}", agent.runtime, m.id);
            if seen.insert(key.clone()) {
                let label = if m.name.is_empty() {
                    m.id.clone()
                } else {
                    m.name.clone()
                };
                let is_free = m.id.ends_with("-free") || label.to_lowercase().contains("free");
                base.push(ModelChoice {
                    key,
                    runtime: agent.runtime.clone(),
                    model: m.id.clone(),
                    account: None,
                    label,
                    is_free,
                });
            }
        }
    }
    if base.is_empty() {
        // Fallback to teammates' routes
        for t in &s.teammates {
            let rt = t.runtime.as_deref().unwrap_or("codex");
            let model = t.model.as_deref().unwrap_or("account-default");
            let key = format!("{rt}:{model}");
            if seen.insert(key.clone()) {
                base.push(ModelChoice {
                    key,
                    runtime: rt.to_owned(),
                    model: model.to_owned(),
                    account: None,
                    label: format!("{} ({})", runtime_display_name(rt), model),
                    is_free: false,
                });
            }
        }
    }
    let mut out = base.clone();
    let policy = locust_core::org_policy::current();
    if locust_core::org_policy::feature_refusal(Some(&policy), "accounts").is_none() {
        for acc in &s.agent_accounts.accounts {
            for c in base.iter().filter(|c| c.runtime == acc.agent.as_str()) {
                out.push(ModelChoice {
                    key: format!("{}:{}:{}", acc.agent.as_str(), c.model, acc.id),
                    runtime: c.runtime.clone(),
                    model: c.model.clone(),
                    account: Some(acc.id.clone()),
                    label: format!("{} · {}", c.label, acc.name),
                    is_free: c.is_free,
                });
            }
        }
    }
    out
}

/// The models a judge can be (Electron `judgeChoicesFor`, 0.810), out of the comparison's own choices: free ones first,
/// then the catalogue, and the person's own models last, by the names they gave them. One of their own that only chats
/// is left out: its runs get no tools, and a long brief reaches a judge as files to read.
pub(super) fn judge_choices(s: &State) -> Vec<ModelChoice> {
    use locust_core::judge_choices::{JudgeModel, judge_choices_for};
    use locust_core::own_models::{NoBox, OwnModels, is_own_route_model, own_route_model};
    // Read for Chat only alone: a list asks the keychain for nothing.
    let kept = s.data.as_ref().and_then(|data| OwnModels::new(data.root(), std::sync::Arc::new(NoBox)).list().ok()).unwrap_or_default();
    let chat_only: Vec<String> = kept.iter().filter(|one| one.chat_only).map(|one| own_route_model(&one.own_id, &one.model)).collect();
    let listed = available_choices(s);
    let models: Vec<JudgeModel> = listed
        .iter()
        .map(|c| JudgeModel {
            runtime: c.runtime.clone(),
            id: c.model.clone(),
            display_name: c.label.clone(),
            own: is_own_route_model(&c.model),
            chat_only: chat_only.contains(&c.model),
            older: false,
            account: c.account.clone(),
        })
        .collect();
    judge_choices_for(&[], None, &models, |_| true, |runtime| runtime_display_name(runtime).to_owned())
        .into_iter()
        .map(|one| ModelChoice {
            is_free: listed.iter().any(|c| c.key == one.key && c.is_free),
            key: one.key,
            runtime: one.runtime,
            model: one.model,
            account: one.account,
            label: one.short,
        })
        .collect()
}

fn default_compare_picks(s: &State, changes: bool) -> Vec<ComparePick> {
    let composer = crate::group_settings_dialog::current_composer_route(s);
    let target = selected_conversation(s).map(|(teammate, _)| teammate.id.as_str());
    let mut catalogs: Vec<_> = s.models.iter().collect();
    catalogs.sort_by(|(left, _), (right, _)| {
        (Some(left.as_str()) != target, left.as_str()).cmp(&(Some(right.as_str()) != target, right.as_str()))
    });
    let catalogs: Vec<_> = catalogs.into_iter().flat_map(|(_, models)| models).collect();
    let policy = locust_core::org_policy::current();
    let mut options = Vec::<ComparePick>::new();
    let mut add = |runtime: &str, model: &str, account: Option<String>, effort: Option<String>| {
        if model.is_empty() || model == locust_core::models::ACCOUNT_DEFAULT
            || options.iter().any(|one| one.runtime == runtime && one.model == model)
            || !locust_core::org_policy::model_allowed(Some(&policy), runtime, Some(model))
        {
            return;
        }
        let discovered = s.settings_panel.agents.as_ref()
            .and_then(|agents| agents.iter().find(|agent| agent.id == runtime));
        let known = catalogs.iter().any(|agent| agent.runtime == runtime && !agent.models.is_empty());
        let ready = match &s.settings_panel.agents {
            Some(_) => discovered.is_some_and(|agent| agent.ready),
            None => known || (s.selected_ready && composer.as_ref().is_some_and(|route| route.runtime == runtime)),
        };
        if !ready || choice_refusal(s, runtime, changes).is_some() {
            return;
        }
        let key = format!("{runtime}:{model}");
        let name = s.resolved_model_names.get(&key)
            .or_else(|| catalogs.iter().filter(|agent| agent.runtime == runtime)
                .find_map(|agent| agent.models.iter().find(|row| row.id == model).map(|row| &row.name)))
            .filter(|name| !name.is_empty()).cloned()
            .unwrap_or_else(|| locust_core::teammate_tooltip::route_model_name(runtime, model));
        options.push(ComparePick { runtime: runtime.into(), model: model.into(), account, effort, label: Some(name) });
    };
    if let Some(route) = &composer {
        let pick = target.and_then(|id| s.picks.get(id));
        let catalog = target.and_then(|id| s.models.get(id))
            .and_then(|agents| agents.iter().find(|agent| agent.runtime == route.runtime));
        let model = if pick.is_none() && target != Some(LEDGER_TARGET) {
            catalog.and_then(|agent| agent.model.as_deref()).unwrap_or(&route.model)
        } else {
            &route.model
        };
        let account = pick.and_then(|pick| pick.account.clone()).unwrap_or_else(|| route.account.clone());
        let effort = route.effort.as_ref()
            .or_else(|| catalog.filter(|_| pick.is_none()).and_then(|agent| agent.effort.as_ref()))
            .filter(|effort| catalogs.iter().filter(|agent| agent.runtime == route.runtime)
                .any(|agent| catalog_model(agent, model).is_some_and(|entry| entry.efforts.contains(effort))))
            .cloned();
        add(&route.runtime, model, account, effort);
    }
    for key in &s.recent_route_keys {
        if let Some((runtime, model)) = key.split_once(':') {
            add(runtime, model, None, None);
        }
    }
    let older_claude = locust_core::models::claude_older_models();
    for agent in &catalogs {
        for model in &agent.models {
            if !locust_core::own_models::is_own_route_model(&model.id)
                && !(agent.runtime == "claude" && older_claude.iter().any(|(id, _)| *id == model.id))
            {
                add(&agent.runtime, &model.id, None, None);
            }
        }
    }
    let Some((first, others)) = options.split_first() else { return Vec::new() };
    let free = |pick: &ComparePick| pick.runtime == "opencode" && pick.model.ends_with("-free");
    let other_free = if free(first) {
        let answered = crate::thread_view::free_models_answered_here(s);
        let best = locust_core::connectors_off::FREE_MODELS_BEST_FIRST;
        // Never one that is down right now while another is up (compareDefaults' `down`, missionView.downFreeModels).
        let history: Vec<_> = s.ledger_summaries.values().filter_map(locust_core::connectors_off::RetiredMission::from_summary).collect();
        let down = locust_core::connectors_off::down_free_models(&history, chrono::Utc::now().timestamp_millis());
        let order = |pick: &&ComparePick| {
            let was_recent = s.recent_route_keys.iter().any(|key| key.strip_prefix("opencode:") == Some(pick.model.as_str()));
            let rank = best.iter().position(|id| *id == pick.model).unwrap_or(best.len());
            (!was_recent, if was_recent { 0 } else { rank })
        };
        others.iter().filter(|pick| free(pick) && !down.contains(&pick.model))
            .min_by_key(|pick| (!answered.contains(&pick.model), order(pick)))
            .or_else(|| others.iter().filter(|pick| free(pick)).min_by_key(order))
    } else {
        None
    };
    other_free.or_else(|| others.iter().find(|pick| pick.runtime != first.runtime))
        .or_else(|| others.first())
        .map_or_else(Vec::new, |second| vec![first.clone(), second.clone()])
}

pub(super) fn ensure_default_picks(s: &mut State) {
    if s.compare.picks.is_empty() {
        s.compare.picks = default_compare_picks(s, s.compare.changes);
    }
}

/// Home's starter asks for an edit-capable initial pair even when this row will compare answers.
/// App.tsx:10135–10146 keeps a complete pair, and only opens the picker if the pair is still short.
pub(super) fn prepare_starter_picks(s: &mut State) {
    if s.compare.picks.len() < MIN_COMPARE_SLOTS {
        let starting = default_compare_picks(s, true);
        if starting.len() >= MIN_COMPARE_SLOTS {
            s.compare.picks = starting;
        }
    }
    if s.compare.picks.len() < MIN_COMPARE_SLOTS {
        open_checklist(s);
    } else {
        s.compare.model_menu = None;
    }
}

fn active_folder(s: &State) -> Option<std::path::PathBuf> {
    selected_conversation(s)
        .and_then(|(t, _)| t.folder.as_deref())
        .or(s.home.folder_path.as_deref())
        .filter(|f| !f.is_empty())
        .map(std::path::PathBuf::from)
}

/// The project a comparison asked here works in: a teammate's own folder comes before Home's.
fn active_project(s: &State) -> Option<String> {
    active_folder(s).map(|folder| folder.to_string_lossy().into_owned())
}

fn synthetic_teammate(s: &State, teammate_id: Option<&str>, route: &CompareRoute) -> locust_core::engine::Teammate {
    if let Some(tid) = teammate_id
        && let Some(t) = s.teammates.iter().find(|t| t.id == tid)
    {
        return locust_core::engine::Teammate {
            id: t.id.clone(),
            name: t.name.clone(),
            role: t.role.clone(),
            runtime: Some(route.runtime.clone()),
            model: Some(route.model.clone()),
            account: route.account.clone(),
            busy: false,
            runs_in: t.runs_in.clone(),
            folder: t.folder.clone(),
        };
    }
    locust_core::engine::Teammate {
        id: "nobody".into(),
        name: route.label.clone().unwrap_or_else(|| route.model.clone()),
        role: String::new(),
        runtime: Some(route.runtime.clone()),
        model: Some(route.model.clone()),
        account: route.account.clone(),
        busy: false,
        runs_in: "ask".into(),
        folder: active_folder(s).map(|p| p.to_string_lossy().into_owned()),
    }
}

/// App.tsx:5172: a comparison that edits runs each column in Auto where its agent can, whatever mode the message box is
/// in. Settings' Auto still has the last word, at each start (`auto_is_on`).
fn column_mode(changes: bool, runtime: &str) -> Option<String> {
    (changes && locust_core::mode_facts::runs_on("auto", runtime)).then(|| "auto".into())
}

/// main/index.ts:8009 reads the setting at every start of a column, a follow-up and a retry among them.
fn auto_is_on(store: &locust_core::store::Store) -> bool {
    locust_core::workspace_settings::load(store).is_ok_and(|w| w.auto_mode)
}

pub(super) fn start_comparison(s: &mut State, typed_draft: Option<composer::BoxDraft>) {
    if file_work_busy(s) { return }
    let draft = typed_draft.unwrap_or_else(|| composer::BoxDraft { words: s.draft.text.clone(), files: s.attached.clone(), why: None });
    let (words, files) = crate::page_points_ui::with_points(s, draft.words.trim(), &draft.files);
    let prompt = composer::with_attachments(&words, &files);
    if prompt.trim().is_empty() {
        s.compare.problem = Some("There is nothing to compare yet. Write the ask first.".into());
        return;
    }
    if s.data.is_none() {
        s.compare.problem = Some("Native data folder is not ready.".into());
        return;
    }
    ensure_default_picks(s);
    if !(MIN_COMPARE_SLOTS..=MAX_COMPARE_SLOTS).contains(&s.compare.picks.len()) {
        s.compare.problem = Some(format!(
            "Pick {MIN_COMPARE_SLOTS} or {MAX_COMPARE_SLOTS} different models to compare."
        ));
        return;
    }
    let blind = s.compare.composer_mode == CompareComposerMode::Blind;
    let changes = s.compare.changes;

    let models = catalogue(s);
    let mut routes: Vec<CompareRoute> = s
        .compare
        .picks
        .iter()
        .map(|p| {
            // The level its chip showed, chosen or not, and the column is named with it, so two levels of one model
            // read apart (App.tsx:5160-5171). A Cursor id that names its level already says it.
            let level = slot_effort(p, &models).map(|effort| effort.level);
            let label = cursor_family_label(s, &p.runtime, &p.model).or_else(|| p.label.clone());
            CompareRoute {
                runtime: p.runtime.clone(),
                model: p.model.clone(),
                account: p.account.clone(),
                effort: level.clone().filter(|level| p.effort.is_some() || level_in_id(p).as_ref() != Some(level)),
                label: match level {
                    Some(level) => Some(format!("{} · {}", label.unwrap_or_else(|| p.model.clone()), effort_words(&level))),
                    None => label,
                },
                mode: column_mode(changes, &p.runtime),
                instructions: None,
                why: None,
                skill: None,
            }
        })
        .collect();

    if blind {
        let mut seed = locust_core::invariants::unique_nanos() as usize;
        routes = shuffled_columns(&routes, |upper| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 16) % upper
        });
    }

    let teammate_id = selected_conversation(s).map(|(t, _)| t.id.clone());
    // App.tsx send: a comparison that could not start returns its reason and the words stay in the box.
    // Only the box's own Send prepared a prompt with the files beside it.
    match launch_compare(s, teammate_id, prompt, routes, changes, blind, Some(&draft)) {
        Ok(()) => {
            if let Some(key) = crate::composer_wiring::conversation_draft_key(s) {
                s.send_refusals.remove(&key);
            }
            s.composer_note = None;
            s.draft.clear();
            s.attached.clear();
            s.tagged.clear();
            crate::page_points_ui::sent(s);
        }
        Err(why) => {
            s.draft.replace_text(draft.words);
            s.attached = draft.files;
            if let Some(key) = crate::composer_wiring::conversation_draft_key(s) {
                s.send_refusals.insert(key, why.clone());
            } else {
                s.composer_note = Some(why.clone());
            }
            s.compare.problem = Some(why);
        }
    }
}

pub(super) fn start_tune_comparison(
    s: &mut State,
    teammate_id: &str,
    ask: &str,
    routes: Vec<CompareRoute>,
) -> Result<(), String> {
    launch_compare(
        s,
        Some(teammate_id.to_owned()),
        ask.to_owned(),
        routes,
        true,
        true,
        None,
    )
}

/// Where an editing comparison runs: worktrees in a git repo, plain copies when the folder fits,
/// or the folder itself when it is too big to copy (never refused for size).
fn resolve_changes_in(
    folder: Option<&std::path::Path>,
    changes: bool,
    limits: Option<locust_core::routine_copy::Limits>,
) -> (Option<ChangesIn>, Option<String>) {
    if !changes {
        return (None, None);
    }
    if works_in_place(folder, limits) {
        return (Some(ChangesIn::Folder), None);
    }
    match folder {
        Some(f) if is_git_repo(f) => (None, git_head(f)),
        _ => (Some(ChangesIn::Copy), None),
    }
}

/// main/index.ts:8488-8490 (COMPARE_IN_PLACE_CHANNEL): no git project, and too big to copy. The start and the line
/// that warns of it before the start both ask here, so they cannot disagree.
fn works_in_place(folder: Option<&Path>, limits: Option<locust_core::routine_copy::Limits>) -> bool {
    folder.is_none_or(|f| !is_git_repo(f) && copy_refusal(f, limits).is_some())
}

/// Ask whether a comparison that edits would work in the open folder itself, off the window's thread: it counts the
/// folder's files. Asked as Compare is switched on and again for another folder (App.tsx:2877-2895).
pub(super) fn ask_in_place(s: &mut State) {
    if s.compare.composer_mode == CompareComposerMode::Direct {
        // Switched on again, it is asked again: the folder may have grown.
        s.compare.in_place_asked = None;
        return;
    }
    let Some(folder) = active_folder(s) else { return };
    if s.compare.in_place_asked.as_ref() == Some(&folder) {
        return;
    }
    s.compare.in_place_asked = Some(folder.clone());
    #[cfg(test)]
    let limits = s.compare.copy_limits;
    #[cfg(not(test))]
    let limits = None;
    s.compare.in_place_job.request((folder, limits), |(folder, limits)| {
        let in_place = works_in_place(Some(&folder), limits);
        (folder, in_place)
    });
}

pub(super) fn poll_in_place(s: &mut State) -> bool {
    ask_in_place(s);
    let Some(answer) = s.compare.in_place_job.take() else { return false };
    let changed = s.compare.in_place.as_ref() != Some(&answer);
    s.compare.in_place = Some(answer);
    changed
}

/// The answer for the folder open now, never the last folder's; until it lands, Electron's own starting value (App.tsx
/// `compareInPlace`, false). With no folder at all nothing is copied (`works_in_place`), so that is what is said.
fn in_place_here(s: &State) -> bool {
    match (active_folder(s), &s.compare.in_place) {
        (Some(folder), Some((asked, in_place))) => *asked == folder && *in_place,
        (Some(_), None) => false,
        (None, _) => works_in_place(None, None),
    }
}

/// Whether keeping a column needs to bring changes in from a copy or worktree.
/// In-place (`ChangesIn::Folder`) changes are already in the folder itself.
fn keep_needs_bring_in(cmp: &Compare) -> bool {
    cmp.changes && cmp.kept.is_none() && cmp.changes_in != Some(ChangesIn::Folder)
}

/// The press owns its operation until the reply has been taken, not just until the worker stops.
/// Otherwise a fast second press can overwrite a completed but not-yet-landed reply.
struct FileRequest {
    store: crate::store::Store,
    page_visit: u64,
    draft_key: Option<String>,
    draft_words: Option<String>,
    project: Option<String>,
    compare: Option<String>,
    action: FileAction,
}

/// An unconfirmed launch has no usable comparison id. Window-local like
/// the ordinary unanswered-send card, with the exact originating profile
/// and composer seat. A later deliberate send cannot erase these words.
/// A new conversation's box is the same one in every project, so its words also name the project they were asked in.
struct HeldLaunch {
    id: u128,
    profile: (PathBuf, PathBuf),
    draft_key: Option<String>,
    project: Option<String>,
    visit: u64,
    words: String,
    files: usize,
}

impl HeldLaunch {
    fn here(&self,s:&State,key:Option<&str>)->bool {
        s.data.as_ref().is_some_and(|store| store.root()==self.profile.0.as_path() && store.electron()==self.profile.1.as_path())
            && self.draft_key.as_deref()==key
            && (self.draft_key.is_some() || self.visit==s.page_visit)
            && (!self.draft_key.as_deref().is_some_and(|key|key.starts_with("pending:")) || self.project==active_project(s))
    }
}

fn hold_launch_words(s:&mut State,request:&FileRequest){
    let files=match &request.action {
        FileAction::Launch{packet:Some(draft),..}|FileAction::Ask(draft) => draft.files.len(),
        _ => return,
    };
    let Some(words)=request.draft_words.as_ref().filter(|w|!w.is_empty()||files>0) else{return};
    s.compare.held_launches.push(HeldLaunch{
        id:locust_core::invariants::unique_nanos(),
        profile:(request.store.root().to_owned(),request.store.electron().to_owned()),
        draft_key:request.draft_key.clone(),project:request.project.clone(),visit:request.page_visit,words:words.clone(),files,
    });
}

#[cfg(test)]
pub(super) fn held_launch_count(s: &State) -> usize {
    s.compare.held_launches.len()
}

/// Deliberately not a draft, a retry button or a comparison result. Like the
/// unanswered-send card's text, these are the person's words, not an agent's.
/// Use the composer's own height limit and a scroll lane rather than clip them.
pub(super) fn held_launch_panel(s:&State,p:&Palette)->Option<El>{
    if s.compare.held_launches.is_empty(){return None}
    let key=crate::composer_wiring::conversation_draft_key(s);
    let mut held=s.compare.held_launches.iter().filter(|one|one.here(s,key.as_deref())).peekable();
    held.peek()?;
    let l=crate::look::controls::Look::of(p);
    let mut list=col().key("compare-held-launches").w_full().min_w(0.0).min_h(0.0).shrink()
        .max_h(composer::COMPOSER_MAX_HEIGHT_PX).gap(l.t.px("space-3"))
        .scroll(ScrollSpec{stick_bottom:false}).auto_scrollbar_lane(crate::look::content_scrollbar(l.dark).strip());
    for one in held {
        let id=one.id;
        list=list.child(col().key(format!("compare-held-launch-{id}")).w_full().min_w(0.0)
            .role("group").label("Unconfirmed comparison message")
            .gap(l.t.px("space-2"))
            .child(text("Original message (send not confirmed)").font(type_::LABEL).color(p.amber).wrap())
            .child(text(one.words.clone()).key(format!("compare-held-words-{id}"))
                .font(type_::BODY).color(p.text).min_w(0.0).wrap_anywhere().selectable(true))
            .children((one.files>0).then(|| text(composer::attachment_label(one.files)).font(type_::LABEL).color(p.muted)))
            .child(row().justify_end().child(crate::look::controls::ghost_button(&l,"Put back in the box")
                .key(format!("compare-held-restore-{id}"))
                .on_press(move |s:&mut State| {
                    let key=crate::composer_wiring::conversation_draft_key(s);
                    if let Some(at)=s.compare.held_launches.iter().position(|one|one.id==id&&one.here(s,key.as_deref())){
                        let held=s.compare.held_launches.remove(at);
                        crate::free_offer::hand_back_words(s,&held.words);
                        if held.files>0 {
                            s.composer_note=Some(if held.files==1 {"Its file is not in the box. Add it again before you send."} else {"Its files are not in the box. Add them again before you send."}.into());
                        }
                    }
                })).child(crate::look::controls::ghost_button(&l,"Discard")
                .key(format!("compare-held-discard-{id}")).label("Discard this unconfirmed comparison message")
                .on_press(move |s:&mut State| {
                    let key=crate::composer_wiring::conversation_draft_key(s);
                    if let Some(at)=s.compare.held_launches.iter().position(|one|one.id==id&&one.here(s,key.as_deref())){
                        s.compare.held_launches.remove(at);
                    }
                }))));
    }
    Some(list)
}

struct FileReceipt {
    compare: Compare,
    initial_list: Option<Vec<Compare>>,
    receipt_problems: Vec<String>,
    admission: DraftAdmission,
    refused_now:Vec<(CompareSlotId,String)>,
    uncertain_columns:Vec<CompareSlotId>,
    /// Some column may have the message, and none is known to: no record can be counted on to show its words.
    known_nowhere: bool,
}

// Neither a missing mission id nor a missing worker reply is a refusal.
#[derive(Debug, PartialEq, Eq)]
enum DraftAdmission {
    Refused(String),
    Unknown,
    Accepted,
}

fn draft_admission(admitted: bool, uncertain: bool, refusal: Option<String>) -> DraftAdmission {
    if uncertain { DraftAdmission::Unknown }
    else if admitted { DraftAdmission::Accepted }
    else if let Some(reason) = refusal { DraftAdmission::Refused(reason) }
    else { DraftAdmission::Unknown }
}

struct AskDraft {
    files: Vec<String>,
    tags: Vec<String>,
    tagged_send: Option<crate::tag_send::CapturedTags>,
    points: Vec<crate::page_points_ui::Part>,
}

enum FileAction {
    Launch { tune: Option<crate::tune_teammate::TuneCardState>, packet: Option<AskDraft> },
    Keep(CompareSlotId),
    Ask(AskDraft),
    AcknowledgeUnknown,
}

pub(super) fn file_work_busy(s: &State) -> bool {
    s.compare.file_request.is_some()
}

/// A direct send from the same pending box cannot promote its key while a
/// comparison owns that box's packet. A different draft is not blocked.
pub(super) fn packet_busy_here(s: &State) -> bool {
    s.compare.file_request.as_ref().is_some_and(|request| {
        request.draft_words.is_some()
            && s.data.as_ref().is_some_and(|store| store.root()==request.store.root() && store.electron()==request.store.electron())
            && request.draft_key == crate::composer_wiring::conversation_draft_key(s)
    })
}

pub(super) fn set_file_work_waker(s: &State, waker: Waker) {
    *s.compare.rerun_waker.lock().unwrap_or_else(|e|e.into_inner())=Some(waker.clone());
    s.compare.rerun_start.set_waker(waker.clone());
    s.compare.in_place_job.set_waker(waker.clone());
    s.compare.count_job.set_waker(waker.clone());
    s.compare.list_job.set_waker(waker.clone());
    s.compare.ledger_reader.set_waker(waker.clone());
    s.compare.kept_read_job.set_waker(waker.clone());
    if let Some(admission) = &s.compare.judge_admission { admission.job.set_waker(waker.clone()); }
    if let Some(admission) = &s.compare.draft_admission { admission.job.set_waker(waker.clone()); }
    if let Some(admission) = &s.compare.draft_resolution { admission.job.set_waker(waker.clone()); }
    if let Some((_, admission)) = &s.compare.retry_admission { admission.job.set_waker(waker.clone()); }
    if let Some(admission) = &s.compare.add_admission { admission.job.set_waker(waker.clone()); }
    if let Some((_, admission)) = &s.compare.tune_admission { admission.job.set_waker(waker.clone()); }
    if let Some(admission) = &s.compare.tune_note_save { admission.job.set_waker(waker.clone()); }
    for write in &s.compare.kept_writes { write.job.set_waker(waker.clone()); }
    s.compare.file_work.set_waker(waker);
}

/// A comparison the message box started leaves the box on one model again (App.tsx:5185-5188), so the next Send does not
/// start another, nor let several models edit. One that could not start keeps its models and what it may do (:5180-5181).
fn back_to_one_model(s: &mut State) {
    s.compare.composer_mode = CompareComposerMode::Direct;
    s.compare.picks.clear();
    s.compare.changes = false;
    // The menus over its chips go with them.
    s.compare.mode_menu = false;
    s.compare.model_menu = None;
    s.compare.effort_menu = None;
}

/// The app's existing Compare poll owns conversation updates and ledger reads. Only the new
/// file-operation receipt lands here. The file work already has its exact store and folder.
pub(super) fn poll_file_work(s: &mut State) -> bool {
    if s.compare.file_work.is_pending() { return false }
    let Some(mut request) = s.compare.file_request.take() else { return false };
    let answer = s.compare.file_work.take();
    // A late unknown belongs to the profile and box that made the press,
    // even if the person has since gone elsewhere. A started comparison's
    // own record already carries the words, and so does a column that took a
    // follow-up; one that none is known to have taken is written nowhere.
    // A certain refusal has its own draft-return road. Never create an
    // editable draft here.
    let no_receipt = match &answer {
        Some(Ok(Some(receipt))) => matches!(request.action, FileAction::Ask(_)) && receipt.known_nowhere,
        Some(Err(why)) => unknown_comparison(why) || crate::send_away::unconfirmed(why),
        _ => true,
    };
    if no_receipt { hold_launch_words(s,&request); }
    let same_store = s.data.as_ref().is_some_and(|store| {
        store.root() == request.store.root() && store.electron() == request.store.electron()
    });
    if !same_store { return true }
    let still_here = request.page_visit == s.page_visit
        && request.draft_key == crate::composer_wiring::conversation_draft_key(s)
        && request.compare == s.compare.active_id;
    match answer {
        Some(Ok(Some(FileReceipt { compare, initial_list, receipt_problems, admission,.. }))) => {
            // The original poll does its initial file read only when the list is absent. Carry
            // that first list with the worker receipt so landing cannot fall into its git scan.
            if !s.compare.loaded && let Some(list) = initial_list {
                s.compare.compares = list;
                s.compare.loaded = true;
            }
            merge_admission(s, compare.clone());
            // A kept answer no longer has a per-column copy to count.
            if matches!(request.action, FileAction::Keep(_)) {
                s.compare.changes_lines.retain(|(id, _), _| id != &compare.compare_id);
            }
            let packet = match &mut request.action {
                FileAction::Launch { packet, .. } => packet.take(),
                FileAction::Ask(draft) => Some(std::mem::replace(draft, empty_packet())),
                _ => None,
            };
            if let Some(mut draft) = packet {
                match admission {
                    DraftAdmission::Refused(why) => {
                        return_comparison_packet(s, &request.draft_key, request.draft_words.as_deref().unwrap_or_default(), draft, &why, still_here);
                        if still_here { s.compare.problem = Some(why); }
                        return true;
                    }
                    DraftAdmission::Unknown => {
                        let why = locust_core::compare::UNKNOWN_COMPARISON;
                        if let Some(key) = &request.draft_key { s.send_refusals.insert(key.clone(), why.into()); }
                        if still_here { s.compare.problem = Some(why.into()); }
                        // The original packet is not retryable. Show the durable comparison,
                        // including its unknown columns, if the person is still here.
                    }
                    DraftAdmission::Accepted => {
                        if let Some(tags) = draft.tagged_send.take() { crate::tag_send::dispatch(s, tags); }
                    }
                }
            }
            if still_here && matches!(request.action, FileAction::Launch { .. }) && request.draft_words.is_some() {
                back_to_one_model(s);
            }
            if still_here {
                match request.action {
                    FileAction::Launch { .. } => {
                        crate::pages::show(s, crate::pages::Page::Compare);
                        s.compare.active_id = Some(compare.compare_id);
                        crate::composer_wiring::sync_draft_key(s);
                    }
                    FileAction::Ask(_) | FileAction::AcknowledgeUnknown => {}
                    FileAction::Keep(slot) => {
                        s.compare.kept_opening = kept_conversation(&compare).map(|id| (id.to_owned(), s.page_visit));
                        carry_kept_route(s, &compare, slot);
                    }
                }
                s.compare.problem = (!receipt_problems.is_empty()).then(|| receipt_problems.join("\n"));
            }
        }
        answer if request.draft_words.is_some() => {
            let packet = match request.action {
                FileAction::Launch { packet, .. } => packet,
                FileAction::Ask(draft) => Some(draft),
                _ => None,
            };
            if let Some(draft) = packet {
                // A panic or missing receipt could have happened after dispatch.
                let disposition = match answer {
                    Some(Err(why)) if !unknown_comparison(&why) && !crate::send_away::unconfirmed(&why) => DraftAdmission::Refused(why),
                    _ => DraftAdmission::Unknown,
                };
                match disposition {
                    DraftAdmission::Refused(why) => {
                        return_comparison_packet(s, &request.draft_key, request.draft_words.as_deref().unwrap_or_default(), draft, &why, still_here);
                        if still_here { s.compare.problem = Some(why); }
                    }
                    _ => {
                        let why = locust_core::compare::UNKNOWN_COMPARISON;
                        if let Some(key) = &request.draft_key { s.send_refusals.insert(key.clone(), why.into()); }
                        if still_here { s.compare.problem = Some(why.into()); s.composer_note = Some(why.into()); }
                    }
                }
            }
        }
        Some(Err(why)) if still_here => {
            if let FileAction::Launch { tune: Some(mut card), .. } = request.action
                && s.tune_card.is_none()
            {
                card.problem = Some(why);
                s.tune_card = Some(card);
            } else {
                s.compare.problem = Some(why);
            }
        }
        _ => {}
    }
    true
}

fn launch_compare(
    s: &mut State,
    teammate_id: Option<String>,
    prompt: String,
    routes: Vec<CompareRoute>,
    changes: bool,
    blind: bool,
    composer: Option<&composer::BoxDraft>,
) -> Result<(), String> {
    if file_work_busy(s) { return Ok(()) }
    // main/index.ts:8019-8020 (`noWorkspaceRefusal`, :2045-2049): with no folder chosen nothing starts, and that is the
    // reason given, before any other.
    if active_folder(s).is_none() {
        return Err(locust_core::scout::host::NO_WORKSPACE_MESSAGE.to_owned());
    }
    let Some(store) = s.data.clone() else {
        return Err("Could not open comparisons store.".into());
    };
    if let Some(reason) = locust_core::compare::compare_launch_refusal(teammate_id.as_deref(), &routes) {
        return Err(reason);
    }
    let folder = active_folder(s);
    let teammates = routes.iter().map(|route| synthetic_teammate(s, teammate_id.as_deref(), route)).collect();
    let tune = if composer.is_none() { s.tune_card.clone() } else { None };
    s.compare.file_request = Some(FileRequest {
        store: store.clone(), page_visit: s.page_visit,
        draft_key: crate::composer_wiring::conversation_draft_key(s), project: active_project(s),
        draft_words: composer.map(|draft| draft.words.clone()),
        compare: s.compare.active_id.clone(),
        action: FileAction::Launch { tune, packet: composer.map(|draft| capture_packet(s, draft.files.clone(), &prompt)) },
    });
    s.compare.problem = None;
    // Electron main/index.ts:7973–7991,8051–8105: the copy/worktree and engine admission
    // happen in the main-process request, not on the rendering thread.
    #[cfg(test)]
    let gate = s.compare.file_work_test_gate.take();
    let initial = !s.compare.loaded;
    s.compare.file_work.request((store, folder, CreateCompareInput {
        teammate_id, prompt, routes, changes, changes_in: None, blind, base: None, rerun_of: None,
    }, teammates), move |(store, folder, input, teammates)| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            if let Some(gate) = gate { gate(); }
            create_and_start_columns(store, folder, input, teammates, initial).map(Some)
        })).unwrap_or_else(|_| Err(locust_core::compare::UNKNOWN_COMPARISON.into()))
    });
    Ok(())
}

// An engine reply lost after admission is never a refused start. The
// comparison's operation inode keeps the marker across a panic or restart.
fn marked_send(
    operation:&mut locust_core::compare::CompareOperation,key:&str,
    send:impl FnOnce(String)->Result<locust_core::engine::Started,String>,
)->Result<locust_core::engine::Started,String>{
    let marker=operation.begin_send(key)?;
    let answer=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||send(marker)));
    let Ok(answer)=answer else{return Err(locust_core::compare::UNKNOWN_COMPARISON.into())};
    match answer{
        Err(error) if unknown_comparison(&error)||crate::send_away::unconfirmed(&error)=>Err(locust_core::compare::UNKNOWN_COMPARISON.into()),
        Err(error)=>{operation.finish_send(key)?;Err(error)},
        Ok(started)=>Ok(started),
    }
}
fn unknown_comparison(error:&str)->bool{error==locust_core::compare::UNKNOWN_COMPARISON}

fn create_and_start_columns(
    store: crate::store::Store,
    folder: Option<std::path::PathBuf>,
    input: CreateCompareInput,
    teammates: Vec<locust_core::engine::Teammate>,
    initial: bool,
) -> Result<FileReceipt, String> {
    create_and_start_columns_with_engine(store,folder,input,teammates,initial,locust_core::engine_api::api())
}
fn create_and_start_columns_with_engine(
    store:crate::store::Store,folder:Option<PathBuf>,mut input:CreateCompareInput,
    teammates:Vec<locust_core::engine::Teammate>,initial:bool,engine:&dyn locust_core::engine_api::EngineApi,
)->Result<FileReceipt,String>{
    let auto_on = auto_is_on(&store);
    (input.changes_in, input.base) = resolve_changes_in(folder.as_deref(), input.changes, None);
    let prompt = input.prompt.clone();
    let cmp_store = locust_core::compare::CompareStore::from_store(&store)
        .map_err(|_| "Could not open comparisons store.".to_owned())?;
    let (created,mut operation)=cmp_store.create_guarded(input)?;
    let copy_root = compare_root(&store);
    let mut receipt_problems = Vec::new();
    let mut refused_now=Vec::new();
    let mut uncertain_columns=Vec::new();
    let mut current = created;
    let mut admitted = false;

    for (col, tm) in current.slots.clone().into_iter().zip(teammates) {
        if let Some(reason) = compare_refusal_of(&col.route.runtime, true) {
            refused_now.push((col.slot,reason.to_owned()));
            if let Ok(updated) = cmp_store.refuse(&current.compare_id, col.slot, reason) {
                current = updated;
            }
            continue;
        }
        let cwd: Option<std::path::PathBuf> = if current.changes {
            if current.changes_in == Some(ChangesIn::Folder) {
                folder.clone()
            } else if current.changes_in == Some(ChangesIn::Copy) {
                match folder.as_deref() {
                    Some(f) => match make_compare_copy(f, &current.compare_id, col.slot, &copy_root, None) {
                        Ok(p) => Some(p),
                        Err(e) => {
                            refused_now.push((col.slot,e.clone()));
                            if let Ok(updated) = cmp_store.refuse(&current.compare_id, col.slot, &e) {
                                current = updated;
                            }
                            continue;
                        }
                    },
                    None => None,
                }
            } else {
                match folder.as_deref() {
                    Some(f) => match ensure_compare_worktree(
                        f,
                        &current.compare_id,
                        col.slot,
                        &copy_root,
                        current.base.as_deref(),
                    ) {
                        Ok(p) => Some(p),
                        Err(e) => {
                            refused_now.push((col.slot,e.clone()));
                            if let Ok(updated) = cmp_store.refuse(&current.compare_id, col.slot, &e) {
                                current = updated;
                            }
                            continue;
                        }
                    },
                    None => None,
                }
            }
        } else {
            folder.clone()
        };

        let mode = if !current.changes {
            locust_core::approval::Mode::Ask
        } else if col.route.mode.as_deref() == Some("auto") && auto_on {
            locust_core::approval::Mode::Auto
        } else {
            locust_core::approval::Mode::AcceptEdits
        };

        let slot_key = compare_slot_key(current.teammate_id.as_deref(), &current.compare_id, col.slot);
        let model_opt = if col.route.model == "account-default" {
            None
        } else {
            Some(col.route.model.clone())
        };
        let key=format!("start-{}",col.slot.as_str());
        let res = marked_send(&mut operation,&key,|marker|engine.send(
            native::Send {
                teammate: tm,
                conversation: None,
                prompt: prompt.clone(),
                model: model_opt,
                effort: col.route.effort.clone(),
            },
            Origin {
                window_send_id:Some(marker),
                mode: Some(mode),
                // The person's folder, not the column's copy: what the run is filed under, and what its attachments
                // are read from (native.rs slot_project_folder, project_folder).
                folder: folder.clone(),
                runtime: Some(col.route.runtime.clone()),
                account: Some(col.route.account.clone()),
                slot: Some(SlotOrigin {
                    key: slot_key,
                    cwd,
                    instructions: col.route.instructions.clone(),
                    skill: col.route.skill.clone(),
                    // Electron gives a column a slot of its own and never seals it (index.ts 7974): a blind column still works.
                    sealed: false,
                }),
                ..Default::default()
            },
        ));
        match res {
            Ok(started) => {
                admitted = true;
                match cmp_store.add_turn(&current.compare_id, col.slot, &started.conversation_id) {
                    Ok(updated) => {current=updated;if let Err(e)=operation.finish_send(&key){receipt_problems.push(e);}},
                    Err(_) => receipt_problems.push(locust_core::compare::admitted_receipt_problem(&started.conversation_id)),
                }
            }
            Err(why) if unknown_comparison(&why)=>{uncertain_columns.push(col.slot);receipt_problems.push(why)},
            Err(why) => {
                refused_now.push((col.slot,why.clone()));
                if let Ok(updated) = cmp_store.refuse(&current.compare_id, col.slot, &why) {
                    current = updated;
                }
            }
        }
    }

    let admission = draft_admission(admitted, !uncertain_columns.is_empty(), refused_now.first().map(|(_, why)| why.clone()));
    Ok(FileReceipt { admission, compare: current, initial_list: initial.then(|| cmp_store.list().ok()).flatten(), receipt_problems, refused_now, known_nowhere: !admitted && !uncertain_columns.is_empty(), uncertain_columns })
}

fn acknowledge_unknown_compare(s:&mut State,cmp_id:&str){
    if s.compare.active_id.as_deref()!=Some(cmp_id)||file_work_busy(s){return;}
    if !s.compare.problem.as_deref().is_some_and(|why|why.lines().any(unknown_comparison)){return;}
    let Some(store)=s.data.clone() else{return;};
    s.compare.file_request=Some(FileRequest{
        store:store.clone(),page_visit:s.page_visit,draft_key:crate::composer_wiring::conversation_draft_key(s),project:active_project(s),
        draft_words:None,compare:Some(cmp_id.to_owned()),action:FileAction::AcknowledgeUnknown,
    });
    s.compare.file_work.request((store,cmp_id.to_owned()),|(store,id)|{
        let compare=locust_core::compare::acknowledge_unknown(&store,&id)?;
        Ok(Some(FileReceipt{admission:DraftAdmission::Accepted,compare,initial_list:None,receipt_problems:vec![locust_core::compare::ACKNOWLEDGED_UNKNOWN.into()],
            refused_now:vec![],uncertain_columns:vec![],known_nowhere:false}))
    });
}

fn keep_pending_for(s: &State, profile: &Path, cmp_id: &str) -> bool {
    s.compare.file_request.as_ref().is_some_and(|request|
        request.store.root() == profile && request.compare.as_deref() == Some(cmp_id)
        && matches!(request.action, FileAction::Keep(_)))
}

/// Electron keeps the answer first, then discards its temporary copies
/// (main/index.ts:8104–8109, pinned 3f8b2e0b2). Close this window's mounted
/// copy pages before the worker runs: Windows' checked page directory
/// handles prevent deletion. No new authority and no change to the Keep
/// receipt if another process still holds a copy.
fn close_keep_copy_pages(s: &mut State, store: &crate::store::Store, cmp_id: &str) {
    if !cmp_id.strip_prefix("cmp_").is_some_and(|id|
        (1..=40).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric())) { return; }
    if !s.compare.compares.iter().any(|cmp| cmp.compare_id == cmp_id && cmp.kept.is_none() && copies(cmp)) { return; }
    let root = compare_root(store);
    let roots = [CompareSlotId::A, CompareSlotId::B, CompareSlotId::C].map(|slot|
        root.join(locust_core::compare::compare_tree_id(cmp_id, slot)));
    crate::browser_panel::close_copy_pages(s, &roots);
    crate::file_view_page::close_copy_pages(s, &roots);
    crate::page_card_ui::close_copy_pages(s, &roots);
}

fn keep_column(s: &mut State, cmp_id: &str, slot: CompareSlotId) {
    if s.compare.active_id.as_deref() != Some(cmp_id) || file_work_busy(s) { return }
    let Some(store) = s.data.clone() else { return };
    let folder = active_folder(s);
    let project = s.home.folder_path.as_deref().filter(|path| !path.is_empty()).map(PathBuf::from);
    s.compare.file_request = Some(FileRequest {
        store: store.clone(), page_visit: s.page_visit,
        draft_key: crate::composer_wiring::conversation_draft_key(s), project: active_project(s),
        draft_words: None,
        compare: Some(cmp_id.to_owned()),
        action: FileAction::Keep(slot),
    });
    close_keep_copy_pages(s, &store, cmp_id);
    // Electron App.tsx:5183–5202 awaits the other columns' Stop answers before
    // main/index.ts:8117–8145 brings in, keeps and discards. Neither the press nor
    // the result poll runs that work.
    #[cfg(test)]
    let gate = s.compare.file_work_test_gate.take();
    let initial = !s.compare.loaded;
    s.compare.file_work.request((store, folder, cmp_id.to_owned(), slot), move |(store, folder, cmp_id, slot)| {
        #[cfg(test)]
        if let Some(gate) = gate { gate(); }
        let folder = folder_asked_in(&store, &cmp_id, folder, project);
        keep_files(store, folder, &cmp_id, slot, initial)
    });
}

/// The folder a Keep writes into: the selected teammate's own, unless the comparison was asked in the project that is
/// open. Without this, "Open that folder, then keep it" could never be followed beside a teammate with its own folder.
fn folder_asked_in(
    store: &crate::store::Store, cmp_id: &str, folder: Option<PathBuf>, project: Option<PathBuf>,
) -> Option<PathBuf> {
    use locust_core::desk_compare::not_another_project;
    let cmp = locust_core::compare::CompareStore::from_store(store).and_then(|kept| kept.get(cmp_id));
    let Ok(Some(cmp)) = cmp else { return folder };
    let asked_in = |place: &Option<PathBuf>| place.is_some() && not_another_project(store, place.as_deref(), &cmp).is_ok();
    if !asked_in(&folder) && asked_in(&project) { project } else { folder }
}

fn keep_files(
    store: crate::store::Store,
    folder: Option<std::path::PathBuf>,
    cmp_id: &str,
    slot: CompareSlotId,
    initial: bool,
) -> Result<Option<FileReceipt>, String> {
    keep_files_with_engine(store,folder,cmp_id,slot,initial,locust_core::engine_api::api(),false)
}
fn keep_files_with_engine(
    store:crate::store::Store,mut folder:Option<PathBuf>,cmp_id:&str,slot:CompareSlotId,initial:bool,
    engine:&dyn locust_core::engine_api::EngineApi,from_desk:bool,
)->Result<Option<FileReceipt>,String>{
    let _operation=locust_core::compare::begin_operation(&store,cmp_id)?;
    let cmp_store=locust_core::compare::CompareStore::from_store(&store)?;
    let Some(cmp)=cmp_store.get(cmp_id)? else{return Ok(None)};
    if cmp.rerun_of.is_some(){return Err("A run of your benchmark is a measurement: nothing in it is asked again, kept or added to. Use the comparison it runs again.".into());}
    if cmp.kept.is_some() {
        return Ok(None);
    }
    if !cmp.slots.iter().any(|col|col.slot==slot&&!col.mission_ids.is_empty()){
        return Err("That column has nothing to keep yet.".into());
    }
    if from_desk {
        folder=Some(locust_core::desk_compare::checked_project(&store,folder.as_deref(),&cmp)?);
        for col in &cmp.slots{locust_core::desk_compare::checked_copy(&store,&cmp,col)?;}
    } else if keep_needs_bring_in(&cmp) {
        // The folder on screen is not the comparison's when it was opened from the history: its files belong where they
        // were asked for.
        locust_core::desk_compare::not_another_project(&store,folder.as_deref(),&cmp)?;
    }
    // App.tsx:5190–5196, at 3f8b2e0b2: only the other columns' named,
    // active runs. Await each request, even a refusal, before touching the
    // folder or writing Keep. In Native the engine's running IDs include
    // the actual mission ID as well as aliases: match only the recorded IDs.

    // An unanswered ownership read is not evidence that there is nobody
    // writing in these copies. A definite Stop refusal below still does not
    // block Keep, as Electron does.
    let active = engine.running_missions_now()?;
    for column in cmp.slots.iter().filter(|column| column.slot != slot) {
        for id in active.iter().filter(|id| !id.starts_with("pending:") && column.mission_ids.contains(id)) {
            // Exact stop, not a conversation anchor which a newer run
            // may share. A definite refusal still does not block Keep.
            if let Err(why)=engine.stop_mission(id) && crate::send_away::unconfirmed(&why) {
                return Err("Stop could not be confirmed. Nothing was kept.".into());
            }
        }
    }
    let copy_root = compare_root(&store);
    let mut brought: Option<Vec<String>> = None;

    if keep_needs_bring_in(&cmp)
        && let Some(ref f) = folder
    {
        let _turn = store.hold_folders()?;
        let res = if cmp.changes_in == Some(ChangesIn::Copy) {
            bring_in_copy(f, &cmp.compare_id, slot, &copy_root).map_err(|why| {
                // Its changes go in all or none, unless what they had replaced could not be put back.
                if why.contains("could not be put back") { NotBrought::PartlyIn(why) } else { NotBrought::Failed(why) }
            })
        } else {
            bring_in_compare_worktree(f, &cmp.compare_id, slot, &copy_root, cmp.base.as_deref())
        };
        match res {
            Ok(BringIn::YourChanges(files)) => {
                let list = files.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                return Err(format!(
                    "You have changed {list} yourself, and this answer changes them too, so nothing was put into your folder. Save or undo your change first, then keep it again."
                ));
            }
            Ok(BringIn::Brought(files)) => brought = Some(files),
            Ok(BringIn::Nothing) => brought = Some(Vec::new()),
            Err(why) => return Err(not_brought(&why)),
        }
    }

    let kept = cmp_store.keep(&cmp.compare_id, slot, brought)?;
    if cmp.changes && cmp.changes_in.is_none()
        && let Some(ref f) = folder
    {
        let slots: Vec<CompareSlotId> = cmp.slots.iter().map(|c| c.slot).collect();
        discard_compare_worktrees(f, &cmp.compare_id, &slots, &copy_root);
    }
    let _ = remove_compare_copies(&cmp.compare_id, &copy_root);
    Ok(Some(FileReceipt { admission:DraftAdmission::Accepted, compare: kept, initial_list: initial.then(|| cmp_store.list().ok()).flatten(), receipt_problems: Vec::new(), refused_now:vec![],uncertain_columns:vec![],known_nowhere:false }))
}

/// Why Keep put nothing in, or not all of it. Only git saying that the change does not apply is about a folder that has
/// moved on (main/index.ts:8134); Electron says that of every failure.
fn not_brought(why: &NotBrought) -> String {
    // Where the person's own files are is said whole.
    let most = if matches!(why, NotBrought::PartlyIn(_)) { 1_000 } else { 200 };
    let said: String = why.to_string().chars().take(most).collect();
    match why {
        NotBrought::NoLongerFits(_) => format!(
            "Its changes no longer fit your folder, which has changed since the comparison began, so nothing was put in. ({said})"
        ),
        NotBrought::Failed(_) => format!("Its changes could not be put into your folder, so nothing was put in. ({said})"),
        NotBrought::PartlyIn(_) => format!(
            "Putting its changes into your folder was cut short, so some of them may be there. Its own copy still has all of them: look at your folder, then keep it again. ({said})"
        ),
    }
}

/// What the chat box carries on with once a column is kept (status.ts `routeAfterKeep`, KEEP CARRIES THE WHOLE CHOICE,
/// 0.622): the column's runtime and model, and the effort it ran at by the rule a model change follows -- the model's
/// own default where it does not offer that level, none where it offers no levels. The mode is not in it: that stays
/// the chat box's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct KeptRoute {
    pub(super) runtime: String,
    pub(super) model: String,
    pub(super) effort: Option<String>,
}

pub(super) fn route_after_keep(runtime: &str, model: &str, effort: Option<&str>, agents: &[&engine::Models]) -> KeptRoute {
    let agent = agents.iter().find(|a| a.runtime == runtime && a.models.iter().any(|m| m.id == model));
    let supported = agent.and_then(|a| a.models.iter().find(|m| m.id == model)).map(|m| m.efforts.clone()).unwrap_or_default();
    let effort = match effort {
        Some(e) if supported.iter().any(|s| s == e) => Some(e.to_owned()),
        _ => locust_core::effort_levels::default_effort(&supported, agent.and_then(|a| a.effort.as_deref())),
    };
    KeptRoute { runtime: runtime.to_owned(), model: model.to_owned(), effort }
}

/// The bar's sentence once a column is kept (status.ts `keptSentence`): which model the conversation carries on with,
/// and the mode it carries on in -- the chat box's own, not the comparison's, saying so where the comparison ran in
/// another (Auto, in copies of the folder).
pub(super) fn kept_sentence(kept_name: Option<&str>, conversation_mode: Option<&str>, comparison_mode: Option<&str>) -> String {
    let head = format!("You kept {}; the conversation carries on with it", kept_name.unwrap_or("one"));
    let Some(mode) = conversation_mode else { return format!("{head}.") };
    let name = locust_core::mode_facts::fact(mode).name;
    let elsewhere = match comparison_mode {
        Some(ran) if ran != mode => {
            format!(", not in {} as the comparison did, in copies of your folder", locust_core::mode_facts::fact(ran).name)
        }
        _ => String::new(),
    };
    format!("{head} in {name}{elsewhere}.")
}

/// The mode the chat box is in for this comparison's conversation: the one picked, else its teammate's own.
fn conversation_mode(s: &State, cmp: &Compare) -> Option<String> {
    s.composer_mode.clone().or_else(|| {
        let id = cmp.teammate_id.as_deref()?;
        s.teammates.iter().find(|t| t.id == id).map(|t| t.runs_in.clone())
    })
}

/// The conversation a kept comparison became: the kept column's newest (App.tsx:5206-5207).
fn kept_conversation(cmp: &Compare) -> Option<&str> {
    let kept = cmp.kept.as_ref()?.slot;
    cmp.slots.iter().find(|slot| slot.slot == kept)?.mission_ids.last().map(String::as_str)
}

/// App.tsx:5205-5239: keeping an answer opens its conversation in the comparison's place, on the kept column's model and
/// effort and in the mode the person had, never the Auto a column may have run in. It waits for the conversation to be
/// listed, and gives up once the person has gone elsewhere.
pub(super) fn poll_kept_opening(s: &mut State, tx: &mut Tx) -> bool {
    let Some((id, visit)) = s.compare.kept_opening.clone() else { return false };
    if visit != s.page_visit || on_screen(s).and_then(kept_conversation) != Some(id.as_str()) {
        s.compare.kept_opening = None;
        return false;
    }
    let Some(row) = s.recent.iter().find(|row| row.id == id).cloned() else { return false };
    s.compare.kept_opening = None;
    let mode = s.composer_mode.clone().or_else(|| {
        composer_target(s).map(|target| {
            let runtime = target.teammate.runtime.clone().unwrap_or_else(|| default_composer_runtime(s).to_owned());
            target.mode(s, &runtime)
        })
    });
    let owner = on_screen(s).and_then(|cmp| cmp.teammate_id.clone());
    let pick = owner.as_ref().and_then(|id| s.picks.get(id).cloned());
    open_recent(s, row, tx);
    if let Some((owner, pick)) = owner.zip(pick) {
        s.picks.insert(owner, pick);
    }
    s.composer_mode = mode;
    true
}

/// App.tsx:5138: a message under a kept comparison goes to the conversation it became, which is the one behind it.
pub(super) fn leave_kept(s: &mut State) {
    let behind = selected_conversation(s).and_then(|(_, conversation)| conversation.conversation_id.clone());
    let kept = on_screen(s).filter(|cmp| {
        cmp.kept.as_ref().is_some_and(|kept| cmp.slots.iter().any(|slot| {
            slot.slot == kept.slot && behind.as_ref().is_some_and(|id| slot.mission_ids.contains(id))
        }))
    });
    if kept.is_some() {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
}

/// Keep carries the column's model and the effort it ran at into the teammate's chat box (App.tsx `keepCompareColumn`:
/// `changeRoute` then `setEffort`). The mode is left as the person had it (`setMode(modeBeforeKeep)`).
fn carry_kept_route(s: &mut State, cmp: &Compare, slot: CompareSlotId) {
    let Some(column) = cmp.slots.iter().find(|c| c.slot == slot) else { return };
    let Some(teammate_id) = cmp.teammate_id.clone() else { return };
    let agents: Vec<&engine::Models> = s.models.values().flatten().collect();
    let carried = route_after_keep(&column.route.runtime, &column.route.model, column.route.effort.as_deref(), &agents);
    let own = s.teammates.iter().find(|t| t.id == teammate_id).and_then(|t| t.runtime.clone());
    let runtime = (own.as_deref() != Some(carried.runtime.as_str())).then_some(carried.runtime);
    // The account it ran on as well, or another plan would pay for the next message. None on the column is this
    // computer's own sign-in, which a pick says as `Some(None)`; a plain None would be the teammate's.
    let account = Some(column.route.account.clone());
    s.picks.insert(teammate_id, TurnPick { model: carried.model, effort: carried.effort, runtime, account });
}

fn snapshot_final_text(snap: &ledger::Snapshot) -> String {
    final_text(&snap.items)
}

fn final_text(items: &[ledger::Item]) -> String {
    for item in items.iter().rev() {
        if let ledger::Item::Assistant { text, .. } = item {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    String::new()
}

/// What the person's check said in a column's copy after its newest turn (A3.3, 0.810), or that it still runs there
/// (0.811): the column shows it as the conversation's card does, without Send, and its judges read the same.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ColumnCheck {
    pub(super) command: String,
    pub(super) outcome: JudgedCheckOutcome,
    pub(super) new_lines: Vec<String>,
    pub(super) unchanged: bool,
    pub(super) first: bool,
}

impl ColumnCheck {
    pub(super) fn judged(&self) -> JudgedCheck {
        JudgedCheck { outcome: self.outcome, lines: self.new_lines.clone(), unchanged: self.unchanged }
    }
}

pub(super) fn snapshot_check(snap: &ledger::Snapshot, running_checks: &HashMap<String, String>) -> Option<ColumnCheck> {
    if let Some(command) = running_checks.get(&snap.tip) {
        return Some(ColumnCheck {
            command: command.clone(),
            outcome: JudgedCheckOutcome::Running,
            new_lines: Vec::new(),
            unchanged: false,
            first: false,
        });
    }
    // The check after the newest turn only: a turn that was not checked says nothing of an older one's.
    snap.items.iter().rev().find_map(|item| match item {
        ledger::Item::EditCheck { mission_id, command, outcome, new_lines, unchanged, first, .. } if *mission_id == snap.tip => {
            use locust_core::edit_check::EditCheckOutcome as E;
            Some(ColumnCheck {
                command: command.clone(),
                outcome: match outcome {
                    E::Passed => JudgedCheckOutcome::Passed,
                    E::Failed => JudgedCheckOutcome::Failed,
                    E::TimedOut => JudgedCheckOutcome::TimedOut,
                    E::CouldNotRun => JudgedCheckOutcome::CouldNotRun,
                },
                new_lines: new_lines.clone(),
                unchanged: *unchanged,
                first: *first,
            })
        }
        _ => None,
    })
}

/// The folder's check command (Settings > Project folder), as the settings were last read: never read from disk while
/// drawing.
fn folder_check_command(s: &State) -> Option<String> {
    let folder = active_folder(s)?;
    let ws = locust_core::workspace_settings::workspace_id_for(&folder);
    s.settings_panel.settings.check_commands.get(&ws).cloned()
}

/// A column's check under its answer, as the conversation's card says it, with nothing to send from here (0.810).
fn column_check_card(slot: CompareSlotId, chk: &ColumnCheck, p: &Palette, s: &State) -> El {
    use locust_core::edit_check::EditCheckOutcome as E;
    let outcome = match chk.outcome {
        JudgedCheckOutcome::Running | JudgedCheckOutcome::NotRun => {
            return edit_check_card::running_card(&chk.command, p).key(format!("compare-check-{}", slot.as_str()));
        }
        JudgedCheckOutcome::Passed => E::Passed,
        JudgedCheckOutcome::Failed => E::Failed,
        JudgedCheckOutcome::TimedOut => E::TimedOut,
        JudgedCheckOutcome::CouldNotRun => E::CouldNotRun,
    };
    edit_check_card::card(
        &format!("compare-{}", slot.as_str()),
        &chk.command,
        outcome,
        &chk.new_lines,
        chk.unchanged,
        chk.first,
        None,
        false,
        None,
        p,
        s,
    )
    .key(format!("compare-check-{}", slot.as_str()))
}

/// A copy's check still runs for this comparison's newest turns: a judge asked now waits for it (0.811).
fn checks_running(s: &State, cmp: &Compare) -> bool {
    cmp.changes
        && cmp.changes_in != Some(ChangesIn::Folder)
        && cmp.slots.iter().any(|col| {
            col.mission_ids
                .last()
                .and_then(|id| s.compare.snapshots.get(id))
                .is_some_and(|snap| s.running_checks.contains_key(&snap.tip))
        })
}

/// An admission belongs to the press until its answer is taken, not just
/// until the host returns. Never supersede a request that may already have
/// started a judge (App.tsx:5245–5265,9924–9929).
struct Admission<T: Send + 'static> {
    store: crate::store::Store,
    compare_id: String,
    job: rune::Latest<Result<T, String>>,
}

impl<T: Send + 'static> Admission<T> {
    fn same_store(&self, s: &State) -> bool {
        s.data.as_ref().is_some_and(|store| store.root() == self.store.root()
            && store.electron() == self.store.electron())
    }
}

fn merge_admission(s: &mut State, compare: Compare) {
    if s.compare.list_reading.is_some() { s.compare.list_again = true; }
    if let Some(shown) = s.compare.compares.iter_mut().find(|old| old.compare_id == compare.compare_id) {
        *shown = compare;
    } else {
        s.compare.compares.push(compare);
        let excess = s.compare.compares.len().saturating_sub(locust_core::compare::MAX_COMPARES);
        s.compare.compares.drain(..excess);
    }
}

pub(super) fn ask_judge(s: &mut State) {
    if s.compare.judge_admission.is_some() { return }
    let Some(store) = s.data.clone() else { return };
    let Some(cmp_id) = s.compare.active_id.clone() else { return };
    if s.compare.drafting && s.compare.draft_compare_id.as_ref() == Some(&cmp_id) { return }
    let Some(cmp) = s.compare.compares.iter().find(|c| c.compare_id == cmp_id) else { return };
    let choices: Vec<ModelChoice> = judge_choices(s);
    if choices.is_empty() {
        s.compare.problem = Some("Pick a model to judge.".into());
        return;
    }

    let wanted_count = if s.compare.three_judges { 3 } else { 1 };
    let picked_keys = three_judges(&choices, judge_picks_for(s), wanted_count);
    let judge_routes: Vec<CompareRoute> = picked_keys
        .iter()
        .filter_map(|k| choices.iter().find(|c| &c.key == k))
        .map(|c| CompareRoute {
            runtime: c.runtime.clone(),
            model: c.model.clone(),
            account: c.account.clone(),
            effort: None,
            label: Some(c.label.clone()),
            mode: None,
            instructions: None,
            why: None,
            skill: None,
        })
        .collect();
    if judge_routes.len() != wanted_count {
        s.compare.problem = Some("Pick three different models to judge.".into());
        return;
    }
    let criteria: String = s.compare.criteria.get(&cmp_id)
        .map_or("", |edit| edit.text.trim()).chars().take(1000).collect();
    let criteria_opt = (!criteria.is_empty()).then_some(criteria.as_str());
    if judge_routes.len() > 1 && criteria_lines(criteria_opt).is_empty() {
        s.compare.problem = Some(
            "Three judges vote on the points you write: say what a good answer does, one point a line.".into(),
        );
        return;
    }

    if checks_running(s, cmp) {
        s.compare.judge_waiting = Some(cmp.compare_id.clone());
        s.compare.problem = None;
        return;
    }
    s.compare.judge_waiting = None;
    // Capture only the finished words/check the judge can read; cloning a
    // full ledger snapshot would copy the whole history on the press.
    let spoken: HashMap<_, _> = cmp.slots.iter().filter_map(|col| {
        let id = col.mission_ids.last()?;
        let snap = s.compare.snapshots.get(id)?;
        if snap.running { return None }
        let words = snapshot_final_text(snap);
        if words.is_empty() { return None }
        Some((id.clone(), (words, snapshot_check(snap, &s.running_checks))))
    }).collect();
    let folder = active_folder(s);
    let teammates: Vec<_> = judge_routes.iter().map(|route| synthetic_teammate(s, None, route)).collect();
    let job = s.compare.file_work.sibling().own_workers();
    let here = store.clone();
    let id = cmp_id.clone();
    s.compare.problem = None;
    job.request((store, cmp_id, folder, judge_routes, teammates, criteria, spoken),
        |(store, id, folder, routes, teammates, criteria, spoken)| {
            // A panic is a receipt too: otherwise an idle window would never
            // hear the worker has stopped and the control remains held.
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                admit_judge(&store, &id, folder, routes, teammates, &criteria, spoken)
            })).unwrap_or_else(|_| Err("The judge could not be asked. Nothing was started.".into()))
        });
    s.compare.judge_admission = Some(Admission { store: here, compare_id: id, job });
}

/// Disk validation, diffs, brief preparation, admission and comparison
/// receipt all run off the rendering thread, like Electron's main-process
/// request (App.tsx:5251; main/index.ts:8274).
fn admit_judge(
    store: &crate::store::Store, id: &str, folder: Option<PathBuf>,
    judge_routes: Vec<CompareRoute>, teammates: Vec<locust_core::engine::Teammate>,
    criteria: &str, spoken: HashMap<String, (String, Option<ColumnCheck>)>,
) -> Result<Compare, String> {
    admit_judge_with_engine(store,id,folder,judge_routes,teammates,criteria,spoken,locust_core::engine_api::api())
}
fn admit_judge_with_engine(
    store:&crate::store::Store,id:&str,folder:Option<PathBuf>,judge_routes:Vec<CompareRoute>,
    teammates:Vec<locust_core::engine::Teammate>,criteria:&str,spoken:HashMap<String,(String,Option<ColumnCheck>)>,
    engine:&dyn locust_core::engine_api::EngineApi,
)->Result<Compare,String>{
    let operation=locust_core::compare::begin_operation(store,id)?;
    admit_judge_guarded(store,id,folder,judge_routes,teammates,criteria,spoken,engine,operation)
}
fn admit_judge_guarded(store:&crate::store::Store,id:&str,folder:Option<PathBuf>,judge_routes:Vec<CompareRoute>,
    teammates:Vec<locust_core::engine::Teammate>,criteria:&str,spoken:HashMap<String,(String,Option<ColumnCheck>)>,
    engine:&dyn locust_core::engine_api::EngineApi,mut operation:locust_core::compare::CompareOperation,
)->Result<Compare,String>{
    admit_judge_held(store,id,folder,judge_routes,teammates,criteria,spoken,engine,&mut operation,&||false)
}
fn admit_judge_held(store:&crate::store::Store,id:&str,folder:Option<PathBuf>,judge_routes:Vec<CompareRoute>,
    teammates:Vec<locust_core::engine::Teammate>,criteria:&str,spoken:HashMap<String,(String,Option<ColumnCheck>)>,
    engine:&dyn locust_core::engine_api::EngineApi,operation:&mut locust_core::compare::CompareOperation,
    stopped:&dyn Fn()->bool,
)->Result<Compare,String>{
    const FAIL: &str = "The judge could not be asked. Nothing was started.";
    let cmp_store = locust_core::compare::CompareStore::from_store(store).map_err(|_| FAIL)?;
    let cmp = cmp_store.get(id).map_err(|_| FAIL)?.ok_or(FAIL)?;
    let criteria_opt = (!criteria.is_empty()).then_some(criteria);
    let copy_root = compare_root(store);
    let mut answers: Vec<JudgedAnswer> = Vec::new();
    // The brief names the check by the command a copy ran, else the folder's, and only beside answers that were
    // checked (Electron index.ts `checkCommand ??=`).
    let mut check_command: Option<String> = None;

    for col in &cmp.slots {
        let Some(newest) = col.mission_ids.last() else { continue };
        let Some((text, ran)) = spoken.get(newest).cloned() else { continue };
        let mut diff = None;
        let mut check = None;
        if cmp.changes && cmp.changes_in != Some(ChangesIn::Folder)
            && let Some(ref f) = folder
        {
            match copy_diff(f, &cmp.compare_id, col.slot, &copy_root, cmp.base.as_deref()) {
                Ok(d) => diff = Some(d),
                Err(_) => {
                    return Err(format!(
                        "Answer {}'s original changes could not be read. Its copy or starting files may no longer be here. Nothing was sent to a judge.",
                        col.slot.upper()
                    ));
                }
            }
            if let Some(c) = ran.as_ref().filter(|c| c.outcome != JudgedCheckOutcome::Running) {
                check_command.get_or_insert_with(|| c.command.clone());
            }
            check = ran.map(|c| c.judged());
        }
        answers.push(JudgedAnswer {
            letter: col.slot.upper().to_owned(),
            text,
            diff,
            file: None,
            check,
        });
    }

    if answers.len() < 2 {
        return Err("A judge needs at least two finished answers to read.".into());
    }
    if answers.iter().any(|a| a.check.is_some()) {
        for a in &mut answers {
            if a.check.is_none() {
                a.check = Some(JudgedCheck {
                    outcome: JudgedCheckOutcome::NotRun,
                    lines: Vec::new(),
                    unchanged: false,
                });
            }
        }
        if check_command.is_none() {
            check_command = folder.as_ref().and_then(|f| {
                locust_core::edit_check::check_command_for(
                    store,
                    Some(&locust_core::workspace_settings::workspace_id_for(f)),
                )
            });
        }
    }

    let changes_kind = if cmp.changes {
        Some(if cmp.changes_in == Some(ChangesIn::Folder) {
            JudgeChangesKind::Folder
        } else {
            JudgeChangesKind::Copies
        })
    } else {
        None
    };

    let brief = build_judge_brief(
        folder.as_deref(),
        &cmp.prompt,
        &answers,
        criteria_opt,
        changes_kind,
        check_command.as_deref(),
        has_column_instructions(&cmp),
    )?;

    let mut start_one = |route: &CompareRoute, tm: locust_core::engine::Teammate, key: String,marker:&str| {
        let model_opt = if route.model == "account-default" {
            None
        } else {
            Some(route.model.clone())
        };
        marked_send(operation,marker,|send_marker|engine.send(
            native::Send {
                teammate: tm,
                conversation: None,
                prompt: brief.clone(),
                model: model_opt,
                effort: route.effort.clone(),
            },
            Origin {
                window_send_id:Some(send_marker),
                mode: Some(locust_core::approval::Mode::Ask),
                folder: folder.clone(),
                runtime: Some(route.runtime.clone()),
                account: Some(route.account.clone()),
                slot: Some(SlotOrigin {
                    key,
                    cwd: folder.clone(),
                    instructions: None,
                    // Electron runs a judge and the rubric draft in Ask with a slot of their own, unsealed (index.ts 8274, 8420).
                    sealed: false,
                    skill: None,
                }),
                ..Default::default()
            },
        ))
    };

    let mut teammates = teammates.into_iter();
    let first_route = &judge_routes[0];
    if stopped(){return Err("The run again was stopped.".into());}
    let first_started = start_one(first_route, teammates.next().ok_or(FAIL)?, format!("judge:{}", cmp.compare_id),"judge-1")?;

    let mut panel_members = Vec::new();
    let mut sent=vec!["judge-1".to_owned()];
    let mut unknown=false;
    for (idx, (r, tm)) in judge_routes.iter().skip(1).zip(teammates).enumerate() {
        if stopped() || unknown {break;}
        let marker=format!("judge-{}",idx+2);
        match start_one(r,tm,format!("judge:{}:{}",cmp.compare_id,idx+2),&marker){
            Ok(started)=>{sent.push(marker);panel_members.push(JudgePanelMember{route:r.clone(),mission_id:started.conversation_id});},
            Err(why) if unknown_comparison(&why)=>unknown=true,
            Err(_)=>{}
        }
    }

    let judged=cmp_store.judge(
        &cmp.compare_id,
        first_route.clone(),
        &first_started.conversation_id,
        criteria_opt,
        panel_members,
    ).map_err(|_|locust_core::compare::admitted_receipt_problem(&first_started.conversation_id))?;
    for marker in sent{operation.finish_send(&marker)?;}
    if unknown{return Err(locust_core::compare::UNKNOWN_COMPARISON.into())}
    Ok(judged)
}

struct DraftReceipt {
    mission_id: String,
    compare: Option<Compare>,
    operation:locust_core::compare::CompareOperation,
}

/// Electron main/index.ts:8440–8444 permits four minutes from the
/// admitted draft, then stops that exact run.
const DRAFT_WAIT:std::time::Duration=std::time::Duration::from_secs(240);
const DRAFT_TOO_LONG:&str="It took too long to draft them. Write the points yourself, or pick another model.";
const DRAFT_UNREADABLE:&str="The recorded points could not be read. Write them yourself, or pick another model.";
const DRAFT_STOP_UNKNOWN:&str="Locust could not confirm whether the draft stopped. It will not start another one while this is unknown.";
struct DraftWait{
    scope:(PathBuf,PathBuf),
    deadline:Instant,
    wake_asked:bool,
    seen_live:bool,
    checked_absence:bool,
    stop_sent:bool,
}
struct DraftResolution{
    operation:Option<locust_core::compare::CompareOperation>,
    answer:Option<Result<Vec<String>,String>>,
    uncertain:bool,
}


pub(super) fn draft_points(s: &mut State) {
    if s.compare.drafting || s.compare.draft_admission.is_some() { return }
    let Some(store) = s.data.clone() else { return };
    let Some(cmp_id) = s.compare.active_id.clone() else { return };
    s.compare.draft_problem = None;
    let choices = judge_choices(s);
    let key = three_judges(&choices, judge_picks_for(s), 1).into_iter().next();
    let Some(choice) = key.and_then(|k| choices.into_iter().find(|c| c.key == k)) else {
        return;
    };
    let mut route = CompareRoute::new(choice.runtime, choice.model);
    route.account = choice.account;
    let tm = synthetic_teammate(s, None, &route);
    let folder = active_folder(s);
    let job = s.compare.file_work.sibling().own_workers();
    let here = store.clone();
    let id = cmp_id.clone();
    s.compare.drafting = true;
    s.compare.draft_compare_id = Some(cmp_id.clone());
    job.request((store, cmp_id, tm, route, folder), |(store, id, tm, route, folder)| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            admit_draft(&store, &id, tm, route, folder)
        })).unwrap_or_else(|_| Err("The points could not be drafted. Write them yourself.".into()))
    });
    s.compare.draft_admission = Some(Admission { store: here, compare_id: id, job });
}

fn admit_draft(
    store: &crate::store::Store, id: &str, tm: locust_core::engine::Teammate,
    route: CompareRoute, folder: Option<PathBuf>,
) -> Result<DraftReceipt, String> {
    admit_draft_with_engine(store,id,tm,route,folder,locust_core::engine_api::api())
}
fn admit_draft_with_engine(store:&crate::store::Store,id:&str,tm:locust_core::engine::Teammate,
    route:CompareRoute,folder:Option<PathBuf>,engine:&dyn locust_core::engine_api::EngineApi,
)->Result<DraftReceipt,String>{
    let operation=locust_core::compare::begin_operation(store,id)?;
    admit_draft_guarded(store,id,tm,route,folder,engine,operation)
}
fn admit_draft_guarded(store:&crate::store::Store,id:&str,tm:locust_core::engine::Teammate,
    route:CompareRoute,folder:Option<PathBuf>,engine:&dyn locust_core::engine_api::EngineApi,
    mut operation:locust_core::compare::CompareOperation,
)->Result<DraftReceipt,String>{
    const FAIL: &str = "The points could not be drafted. Write them yourself.";
    let cmp_store = locust_core::compare::CompareStore::from_store(store).map_err(|_| FAIL)?;
    let cmp = cmp_store.get(id).map_err(|_| FAIL)?.ok_or(FAIL)?;
    let prompt = points_draft_request(&cmp.prompt);
    let started = marked_send(&mut operation,"draft",|marker|engine.send(
        native::Send {
            teammate: tm,
            conversation: None,
            prompt,
            model: Some(route.model.clone()),
            effort: None,
        },
        Origin {
            window_send_id:Some(marker),
            mode: Some(locust_core::approval::Mode::Ask),
            folder: folder.clone(),
            runtime: Some(route.runtime.clone()),
            account: Some(route.account.clone()),
            slot: Some(SlotOrigin {
                key: format!("draft:{}", cmp.compare_id),
                cwd: folder,
                instructions: None,
                skill: None,
                // Electron runs a judge and the rubric draft in Ask with a slot of their own, unsealed (index.ts 8274, 8420).
                sealed: false,
            }),
            ..Default::default()
        },
    ))?;
    let compare = cmp_store.add_point_draft(&cmp.compare_id, &started.conversation_id).ok();
    // The marker belongs to the whole rubric wait, not only its initial
    // Started receipt. Closing this window must leave another owner a
    // durable way to refuse a Keep or another ask while it is running.
    Ok(DraftReceipt { compare, mission_id: started.conversation_id, operation })
}

/// The worker wakes the window once with its answer; nothing polls an
/// unfinished admission. A launched turn keeps its own receipt if the
/// reader has switched comparisons. Electron also retains the global judge
/// refusal; a draft's notes belong to its own comparison.
struct ColumnReceipt {
    compare: Option<Compare>,
    problem: Option<String>,
}

fn land_column_admission(s: &mut State, held: Admission<ColumnReceipt>, fallback: &str) {
    let answer = held.job.take();
    if !held.same_store(s) { return }
    match answer {
        Some(Ok(receipt)) => {
            if let Some(compare) = receipt.compare { merge_admission(s, compare); }
            s.compare.problem = receipt.problem;
        }
        Some(Err(why)) => s.compare.problem = Some(why),
        None => s.compare.problem = Some(fallback.into()),
    }
}

fn finish_draft_in_window(s:&mut State,answer:Result<Vec<String>,String>){
    if let Some(compare_id)=s.compare.draft_compare_id.take(){
        match answer{
            Ok(points)=>{
                let edit=s.compare.criteria.entry(compare_id).or_default();
                if edit.text.trim().is_empty(){edit.replace_text(points.join("\n"));}
            },
            Err(why)=>s.compare.draft_problem=Some((compare_id,why)),
        }
    }
    if s.compare.problem.as_deref()==Some(DRAFT_STOP_UNKNOWN){s.compare.problem=None;}
    s.compare.drafting=false;s.compare.draft_mission_id=None;s.compare.draft_operation=None;s.compare.draft_wait=None;
}
fn reset_draft_on_profile_change(s:&mut State)->bool{
    let wrong=s.compare.draft_wait.as_ref().is_some_and(|wait|
        s.data.as_ref().is_none_or(|store|wait.scope.0!=store.root()||wait.scope.1!=store.electron()));
    if !wrong{return false;}
    // Dropping the window's lock leaves its durable draft marker. Its
    // old worker, if any, must not deliver words to a new profile.
    s.compare.draft_resolution=None;s.compare.draft_wait=None;s.compare.draft_operation=None;
    s.compare.drafting=false;s.compare.draft_compare_id=None;s.compare.draft_mission_id=None;
    true
}
fn resolve_draft(s:&mut State,terminal:Option<Result<Vec<String>,String>>,timed_out:bool){
    // The running resolution owns the operation, so a second press with
    // no terminal answer cannot take it. The two terminal/absence polls
    // also check draft_resolution before making their request.
    let Some(mut operation)=s.compare.draft_operation.take() else{
        if let Some(answer)=terminal{finish_draft_in_window(s,answer);}
        return;
    };
    let (Some(store),Some(id),Some(mission))=(s.data.clone(),s.compare.draft_compare_id.clone(),s.compare.draft_mission_id.clone())else{
        return;
    };
    let engine=locust_core::engine_api::api();
    let past_deadline=s.compare.draft_wait.as_ref().is_some_and(|wait|wait.stop_sent);
    let job=s.compare.file_work.sibling().own_workers();
    let here=store.clone();
    job.request((),move|()|{
        let mut answer=terminal;
        if answer.is_none(){
            if timed_out{let _=engine.stop_mission(&mission);}
            match engine.running_missions_now(){
                Ok(ids) if !ids.contains(&mission)=>{
                    answer=Some(Err(if past_deadline{DRAFT_TOO_LONG}else{DRAFT_UNREADABLE}.into()));
                },
                Ok(_)=>return Ok(DraftResolution{operation:Some(operation),answer:None,uncertain:false}),
                Err(_)=>return Ok(DraftResolution{operation:Some(operation),answer:None,uncertain:true}),
            }
        }
        // fsync the journal on the worker, not the paint thread. If it
        // refuses, the durable marker still exists for a later recovery.
        if let Err(why)=operation.finish_send("draft"){answer=Some(Err(why));}
        Ok(DraftResolution{operation:None,answer,uncertain:false})
    });
    s.compare.draft_resolution=Some(Admission{store:here,compare_id:id,job});
}

/// A single requested wake for the draft's own deadline. Never a timer
/// while there is no rubric draft, and no repeating wake after it expires.
pub(super) fn wake_draft_deadline(s:&mut State,tx:&mut Tx){
    if let Some(wait)=s.compare.draft_wait.as_mut() && !wait.wake_asked{
        wait.wake_asked=true;
        tx.wake_after(wait.deadline.saturating_duration_since(Instant::now()));
    }
}

fn poll_admissions(s: &mut State) -> bool {
    let mut changed = reset_draft_on_profile_change(s);
    if s.compare.draft_resolution.as_ref().is_some_and(|held|!held.job.is_pending()){
        let held=s.compare.draft_resolution.take().unwrap();
        // A resolution owns the admitted draft's wait scope. The profile
        // reset above drops both the wait and this job before any answer can
        // land in another profile; it cannot leave a mismatched resolution.
        match held.job.take(){
            Some(Ok(receipt))=>{
                s.compare.draft_operation=receipt.operation;
                if let Some(answer)=receipt.answer{finish_draft_in_window(s,answer);}
                else if receipt.uncertain && s.compare.draft_wait.as_ref().is_some_and(|wait|wait.stop_sent){
                    s.compare.problem=Some(DRAFT_STOP_UNKNOWN.into());
                }
            },
            Some(Err(why))=>finish_draft_in_window(s,Err(why)),
            None=>finish_draft_in_window(s,Err(locust_core::compare::UNKNOWN_COMPARISON.into())),
        }
        changed=true;
    }
    if s.compare.tune_note_save.as_ref().is_some_and(|held| !held.job.is_pending()) {
        let held = s.compare.tune_note_save.take().unwrap();
        let answer = held.job.take();
        if held.same_store(s) {
            match answer {
                Some(Ok(saved)) => {
                    s.compare.tune_note_saved = Some(saved);
                    s.compare.tune_note_status = None;
                }
                Some(Err(why)) => s.compare.tune_note_error = Some(why),
                None => s.compare.tune_note_error = Some(locust_core::tune::TUNE_LESSON_FALLBACK.into()),
            }
        }
        changed = true;
    }
    if s.compare.tune_admission.as_ref().is_some_and(|(_, held)| !held.job.is_pending()) {
        let (combine, held) = s.compare.tune_admission.take().unwrap();
        let answer = held.job.take();
        if held.same_store(s) {
            let answer = answer.unwrap_or_else(|| Err(if combine {
                locust_core::tune::TUNE_COMBINE_FALLBACK
            } else { locust_core::tune::TUNE_LESSON_FALLBACK }.into()));
            if combine {
                s.compare.tune_combine_compare_id = Some(held.compare_id);
                match answer {
                    Ok(id) => { s.compare.tune_combine_mission_id = Some(id); s.compare.tune_combine_error = None; }
                    Err(why) => s.compare.tune_combine_error = Some(why),
                }
            } else {
                s.compare.tune_note_compare_id = Some(held.compare_id);
                match answer {
                    Ok(id) => { s.compare.tune_note_mission_id = Some(id); s.compare.tune_note_error = None; }
                    Err(why) => s.compare.tune_note_error = Some(why),
                }
            }
        }
        changed = true;
    }
    if s.compare.retry_admission.as_ref().is_some_and(|(_, held)| !held.job.is_pending()) {
        let (_, held) = s.compare.retry_admission.take().unwrap();
        land_column_admission(s, held, "That column could not be asked again. Nothing was started.");
        changed = true;
    }
    if s.compare.add_admission.as_ref().is_some_and(|held| !held.job.is_pending()) {
        let held = s.compare.add_admission.take().unwrap();
        if held.same_store(s) && s.compare.active_id.as_deref() == Some(&held.compare_id) {
            s.compare.add_model_pick = None;
        }
        land_column_admission(s, held, "That model could not be asked. Nothing was started.");
        changed = true;
    }
    if s.compare.judge_admission.as_ref().is_some_and(|held| !held.job.is_pending()) {
        let held = s.compare.judge_admission.take().unwrap();
        let answer = held.job.take();
        if held.same_store(s) {
            match answer {
                Some(Ok(compare)) => merge_admission(s, compare),
                // App.tsx:5258,9892: the judge's refusal is the window's
                // compareProblem, even if the requester has navigated away.
                Some(Err(why)) => s.compare.problem = Some(why),
                None => s.compare.problem = Some("The judge could not be asked. Nothing was started.".into()),
            }
        }
        changed = true;
    }
    if s.compare.draft_admission.as_ref().is_some_and(|held| !held.job.is_pending()) {
        let held = s.compare.draft_admission.take().unwrap();
        let answer = held.job.take();
        // The existing completion path lends typed points only to the
        // comparison that asked and only while its textarea remains empty.
        match answer {
            Some(Ok(receipt)) if held.same_store(s) => {
                if let Some(compare) = receipt.compare { merge_admission(s, compare); }
                s.compare.draft_mission_id = Some(receipt.mission_id);
                s.compare.draft_operation=Some(receipt.operation);
                s.compare.draft_wait=Some(DraftWait{
                    scope:(held.store.root().to_owned(),held.store.electron().to_owned()),
                    deadline:Instant::now()+DRAFT_WAIT,wake_asked:false,seen_live:false,checked_absence:false,stop_sent:false,
                });
            }
            answer => {
                s.compare.drafting = false;
                s.compare.draft_compare_id = None;
                s.compare.draft_mission_id = None;
                s.compare.draft_operation=None;
                if held.same_store(s) {
                    let why = match answer {
                        Some(Err(why)) => why,
                        _ => "The points could not be drafted. Write them yourself.".into(),
                    };
                    s.compare.draft_problem = Some((held.compare_id, why));
                }
            }
        }
        changed = true;
    }
    changed
}

#[cfg(test)]
fn await_admissions(s: &mut State) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while s.compare.judge_admission.is_some() || s.compare.draft_admission.is_some()
        || s.compare.retry_admission.is_some() || s.compare.add_admission.is_some() || s.compare.tune_admission.is_some() {
        assert!(std::time::Instant::now() < deadline, "the comparison's host receipt never arrived");
        poll_admissions(s);
        std::thread::yield_now();
    }
}

fn compare_list_scope(s: &State) -> Option<(PathBuf, PathBuf)> {
    let store = s.data.as_ref()?;
    Some((store.root().to_owned(), store.electron().to_owned()))
}

/// Electron main/index.ts:8388 settles interrupted benchmark batches once
/// when Locust starts. Do it on the existing comparison-list worker before
/// publishing its first list: no second reader, timer or foreground git.
///
/// It only waits here. Before the window has joined the shared engine, `engine_api::api()` is this process's own empty
/// one: it would say nothing is running, and the copies of a rerun the engine still runs would be deleted.
pub(super) fn recover_once_joined(s: &mut State) {
    s.compare.recover_when_joined = true;
}

/// The native team landed: its worker joined the engine first (`read_team`). Once for each start.
pub(super) fn recover_after_join(s: &mut State) {
    if std::mem::take(&mut s.compare.recover_when_joined) {
        request_compares(s, true);
    }
}

/// Who may say that nothing is running: the shared engine, or this process where there is no separate one. A Mac or
/// Linux window that could not join it does not know what an engine left from before still runs.
fn knows_what_runs(separate_engine: bool, joined: bool) -> bool {
    joined || !separate_engine
}

fn running_at_startup() -> Result<Vec<String>, String> {
    if !knows_what_runs(cfg!(unix), locust_core::engine_api::shared()) {
        return Err("Locust's engine was not joined.".into());
    }
    locust_core::engine_api::api().running_missions_now()
}

pub(super) fn reload_compares(s: &mut State) {
    request_compares(s, false);
}

fn request_compares(s: &mut State, recover: bool) {
    let Some(store) = s.data.clone() else { return };
    let scope = (store.root().to_owned(), store.electron().to_owned());
    // Recovery can tidy files. A normal refresh may follow it, not supersede
    // the mutation while it is still queued on this same worker.
    if s.compare.startup_recovery {
        s.compare.list_again = true;
        return;
    }
    s.compare.startup_recovery = recover;
    // Latest drives this single slot serially; a fresh explicit request
    // supersedes its old generation without starting a second reader.
    s.compare.list_asked = Some(scope.clone());
    s.compare.list_reading = Some(scope);
    s.compare.list_again = false;
    #[cfg(test)]
    let gate = s.compare.list_test_gate.take();
    #[cfg(test)]
    let startup_live_read = if recover { s.compare.startup_live_read.take() } else { None };
    s.compare.list_job.request(store, move |store| {
        let answer = locust_core::compare::CompareStore::from_store(&store).and_then(|cmp_store| {
            if recover {
                // The ledger can still say a killed run is live. The same
                // owner that admits turns decides whether any survived.
                let fresh:Arc<dyn Fn()->Result<Vec<String>,String>+Send+Sync>=Arc::new(running_at_startup);
                #[cfg(test)]
                let fresh=if let Some(read)=startup_live_read {
                    let read=Mutex::new(read);
                    Arc::new(move || read.lock().unwrap_or_else(|e|e.into_inner())()) as Arc<dyn Fn()->Result<Vec<String>,String>+Send+Sync>
                }else{fresh};
                if let Ok(live) = fresh() {
                    let host = Arc::new(NativeRerunsHost {
                        store: store.clone(), cmp_store: cmp_store.clone(),
                        folder: None,
                        progress: Default::default(), dirty: Default::default(),
                        receipt_problems: Default::default(),
                        recovery_live: Some(RecoveryOwner{initial:live.into_iter().collect(),fresh}), engine:None, waker:Default::default(),
                    });
                    host.tidy_kept_at_startup();
                    CompareReruns::new(cmp_store.clone(), host).settle_leftover();
                }
                // Unknown ownership is not permission to remove copies.
            }
            cmp_store.list()
        });
        #[cfg(test)]
        if let Some(gate) = gate { gate(); }
        answer
    });
}

fn poll_compare_list(s: &mut State) -> bool {
    let Some(scope) = s.compare.list_reading.clone() else { return false };
    if s.compare.list_job.is_pending() { return false }
    let answer = s.compare.list_job.take();
    s.compare.list_reading = None;
    s.compare.startup_recovery = false;
    let same = compare_list_scope(s).as_ref() == Some(&scope);
    let again = std::mem::take(&mut s.compare.list_again);
    if same && !again && let Some(Ok(list)) = answer {
        s.compare.compares = list;
        s.compare.loaded = true;
    }
    // An unreadable list is unknown, not a known empty list. Keep the
    // previous rows and do not retry on every idle poll.
    if again || !same { reload_compares(s); }
    true
}

/// Existing fixtures wait for the same worker receipt before exercising
/// the original assertion, instead of assuming a synchronous list read.
#[cfg(test)]
pub(super) fn wait_for_compares(s: &mut State) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while s.compare.list_reading.is_some() {
        assert!(std::time::Instant::now() < deadline, "comparison list did not answer");
        poll_compare_list(s);
        std::thread::yield_now();
    }
}

/// App.tsx:4273–4300 reads the diff counts when the comparison or its
/// settled-column signature changes. A live column has no count yet.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CountKey {
    store: PathBuf,
    electron: PathBuf,
    folder: PathBuf,
    compare: String,
    changes_in: Option<ChangesIn>,
    base: Option<String>,
    columns: Vec<(CompareSlotId, Vec<String>, bool)>,
}

fn count_key(s: &State) -> Option<CountKey> {
    let store = s.data.as_ref()?;
    let cmp = on_screen(s)?;
    if !cmp.changes || cmp.kept.is_some() || cmp.changes_in == Some(ChangesIn::Folder) { return None }
    Some(CountKey {
        store: store.root().to_owned(), electron: store.electron().to_owned(),
        folder: active_folder(s)?, compare: cmp.compare_id.clone(),
        changes_in: cmp.changes_in, base: cmp.base.clone(),
        columns: cmp.slots.iter().map(|col| (
            col.slot, col.mission_ids.clone(),
            col.mission_ids.last().is_none_or(|id| s.compare.snapshots.get(id).is_none_or(|snap| snap.running))
        )).collect(),
    })
}

fn count_changes(s: &mut State) -> bool {
    let key = count_key(s);
    let mut changed = false;
    if key != s.compare.count_key {
        if let Some(old) = s.compare.count_key.take() {
            let count = s.compare.changes_lines.len();
            s.compare.changes_lines.retain(|(id, slot), _| {
                key.as_ref().is_some_and(|new| new.compare == *id && old.compare == *id
                    && new.store == old.store && new.electron == old.electron
                    && new.folder == old.folder && new.base == old.base && new.changes_in == old.changes_in
                    && new.columns.iter().find(|(k, _, _)| k == slot)
                        .is_some_and(|entry| !entry.2 && old.columns.contains(entry)))
            });
            changed |= count != s.compare.changes_lines.len();
        }
        s.compare.count_job.cancel();
        if let Some(key) = &key {
            let copy_root = compare_root(s.data.as_ref().unwrap());
            #[cfg(test)]
            let gate = s.compare.count_test_gate.take();
            s.compare.count_job.request((key.clone(), copy_root), move |(key, copy_root)| {
                #[cfg(test)]
                if let Some(gate) = gate { gate(); }
                key.columns.into_iter().map(|(slot, ids, live)| {
                    let line = if live || ids.is_empty() { None }
                        else if key.changes_in == Some(ChangesIn::Copy) {
                            copy_line_changes(&key.folder, &key.compare, slot, &copy_root).ok()
                                .map(|(f,a,r)| changes_line(f,a,r))
                        } else {
                            compare_worktree_changes(&key.compare, slot, &copy_root, key.base.as_deref()).ok()
                                .map(|(f,a,r)| changes_line(f, Some(a), Some(r)))
                        };
                    (slot,line)
                }).collect()
            });
        }
        s.compare.count_key = key;
    }
    if let Some(lines) = s.compare.count_job.take()
        && let Some(key) = &s.compare.count_key {
        for (slot, line) in lines {
            let at = (key.compare.clone(), slot);
            match line {
                Some(words) => { s.compare.changes_lines.insert(at, words); }
                None => { s.compare.changes_lines.remove(&at); }
            }
        }
        changed = true;
    }
    changed
}

fn slot_origin_for(
    cmp: &Compare,
    col: &locust_core::compare::CompareSlot,
    folder: Option<&std::path::Path>,
    copy_root: &std::path::Path,
    auto_on: bool,
) -> (Option<std::path::PathBuf>, Origin) {
    let slot_key = compare_slot_key(cmp.teammate_id.as_deref(), &cmp.compare_id, col.slot);
    let slot_cwd = if cmp.changes && cmp.changes_in != Some(ChangesIn::Folder) {
        if let Some(f) = folder {
            let name = format!("{}-{}", cmp.compare_id, col.slot.as_str());
            let dir = copy_root.join(name);
            if dir.exists() {
                Some(dir)
            } else if cmp.changes_in == Some(ChangesIn::Copy) {
                make_compare_copy(f, &cmp.compare_id, col.slot, copy_root, None).ok()
            } else {
                ensure_compare_worktree(f, &cmp.compare_id, col.slot, copy_root, cmp.base.as_deref()).ok()
            }
        } else {
            None
        }
    } else {
        folder.map(std::path::Path::to_path_buf)
    };
    let mode = if !cmp.changes {
        locust_core::approval::Mode::Ask
    } else if col.route.mode.as_deref() == Some("auto") && auto_on {
        locust_core::approval::Mode::Auto
    } else {
        locust_core::approval::Mode::AcceptEdits
    };
    let origin = Origin {
        mode: Some(mode),
        folder: folder.map(std::path::Path::to_path_buf),
        runtime: Some(col.route.runtime.clone()),
        account: Some(col.route.account.clone()),
        slot: Some(SlotOrigin {
            key: slot_key,
            cwd: slot_cwd.clone(),
            instructions: col.route.instructions.clone(),
            skill: col.route.skill.clone(),
            sealed: false,
        }),
        ..Default::default()
    };
    (slot_cwd, origin)
}

fn send_column_turn(
    tm: locust_core::engine::Teammate,
    route: &CompareRoute,
    prompt: &str,
    conversation: Option<String>,
    origin: Origin,
) -> Result<locust_core::engine::Started, String> {
    send_column_turn_to(locust_core::engine_api::api(),tm,route,prompt,conversation,origin)
}
fn send_column_turn_to(engine:&dyn locust_core::engine_api::EngineApi,
    tm:locust_core::engine::Teammate,route:&CompareRoute,prompt:&str,conversation:Option<String>,origin:Origin,
)->Result<locust_core::engine::Started,String>{
    let model = (route.model != "account-default").then(|| route.model.clone());
    engine.send(
        native::Send {
            teammate: tm,
            conversation,
            prompt: prompt.to_owned(),
            model,
            effort: route.effort.clone(),
        },
        origin,
    )
}

// App.tsx:1994,9889 passes window-wide keepingCompare to CompareView.tsx:597.
// A pending Keep holds retries even if the person changes comparison while it works.
fn keeping_comparison(s: &State) -> bool {
    s.compare.file_request.as_ref().is_some_and(|request|
        matches!(&request.action, FileAction::Keep(_)))
}

pub(super) fn retry_column(s: &mut State, slot: CompareSlotId) {
    let Some(store) = s.data.clone() else { return };
    let Some(cmp_id) = s.compare.active_id.clone() else { return };
    if keeping_comparison(s) || s.compare.retry_admission.is_some() { return }
    let Some(cmp) = s.compare.compares.iter().find(|c| c.compare_id == cmp_id) else { return };
    let Some(col) = cmp.slots.iter().find(|c| c.slot == slot) else { return };
    let tm = synthetic_teammate(s, cmp.teammate_id.as_deref(), &col.route);
    let folder = active_folder(s);
    let job = s.compare.file_work.sibling().own_workers();
    let here = store.clone();
    let id = cmp_id.clone();
    s.compare.problem = None;
    job.request((store, cmp_id, slot, folder, tm), |(store, id, slot, folder, tm)| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| admit_retry(&store, &id, slot, folder, tm)))
            .unwrap_or_else(|_| Err("That column could not be asked again. Nothing was started.".into()))
    });
    s.compare.retry_admission = Some((slot, Admission { store: here, compare_id: id, job }));
}

fn admit_retry(
    store: &crate::store::Store, id: &str, slot: CompareSlotId, folder: Option<PathBuf>,
    tm: locust_core::engine::Teammate,
) -> Result<ColumnReceipt, String> {
    admit_retry_with_engine(store,id,slot,folder,tm,locust_core::engine_api::api())
}
fn admit_retry_with_engine(
    store:&crate::store::Store,id:&str,slot:CompareSlotId,folder:Option<PathBuf>,
    tm:locust_core::engine::Teammate,engine:&dyn locust_core::engine_api::EngineApi,
)->Result<ColumnReceipt,String>{
    let operation=locust_core::compare::begin_operation(store,id)?;
    admit_retry_guarded(store,id,slot,folder,tm,engine,operation)
}
fn admit_retry_guarded(store:&crate::store::Store,id:&str,slot:CompareSlotId,folder:Option<PathBuf>,
    tm:locust_core::engine::Teammate,engine:&dyn locust_core::engine_api::EngineApi,
    mut operation:locust_core::compare::CompareOperation,
)->Result<ColumnReceipt,String>{

    let cmp_store = locust_core::compare::CompareStore::from_store(store).map_err(|_| "That column could not be asked again. Nothing was started.")?;
    let cmp = cmp_store.get(id).map_err(|_| "That column could not be asked again. Nothing was started.")?.ok_or("That comparison is no longer here.")?;
    if cmp.kept.is_some() { return Err("You kept one already; this conversation carries on with it.".into()) }
    if cmp.rerun_of.is_some() {
        return Err("A run of your benchmark is a measurement: nothing in it is asked again, kept or added to. Use the comparison it runs again.".into());
    }
    let col = cmp.slots.iter().find(|c| c.slot == slot).ok_or("That comparison has no such column.")?;
    let follow_id = if col.mission_ids.len() >= 2 { col.mission_ids.get(col.mission_ids.len()-2).cloned() } else { None };
    let (copy, origin) = slot_origin_for(&cmp, col, folder.as_deref(), &compare_root(store), auto_is_on(store));
    if cmp.changes && cmp.changes_in!=Some(ChangesIn::Folder) && copy.is_none(){return Err("That column's copy could not be read.".into());}
    let key=format!("retry-{}",slot.as_str());
    let prompt=if let Some(last)=col.mission_ids.last(){
        // Electron index.ts:8128–8135: repeat this column's own latest ask.
        locust_core::compare::recorded_question(store,last)?
    }else{cmp.prompt.clone()};
    let problem = match marked_send(&mut operation,&key,|marker|send_column_turn_to(engine,tm,&col.route,&prompt,follow_id,Origin{window_send_id:Some(marker),..origin})) {
        Ok(started) => match cmp_store.retry(id,slot,&started.conversation_id) {
            Ok(_)=>operation.finish_send(&key).err(),
            Err(_)=>Some(locust_core::compare::admitted_receipt_problem(&started.conversation_id)),
        },
        Err(why) if unknown_comparison(&why)=>Some(why),
        Err(why) => { let _ = cmp_store.refuse(id, slot, &why); Some(why) }
    };
    Ok(ColumnReceipt { compare: cmp_store.get(id).ok().flatten(), problem })
}

/// COMPARE_ASK_CHANNEL (main/index.ts:8073-8083, `askEveryColumn`): the message box's words, sent to every column of the
/// comparison on screen. `Err` is what the box says when no column took them.
fn empty_packet() -> AskDraft {
    AskDraft { files: Vec::new(), tags: Vec::new(), tagged_send: None, points: Vec::new() }
}

fn capture_packet(s: &State, files: Vec<String>, prompt: &str) -> AskDraft {
    AskDraft {
        files, tags: s.tagged.clone(),
        tagged_send: crate::tag_send::capture(s, prompt),
        points: crate::page_points_ui::waiting(s),
    }
}

fn return_comparison_packet(s: &mut State, draft_key: &Option<String>, words: &str, draft: AskDraft, why: &str, same_visit: bool) {
    let AskDraft { files, tags, points, .. } = draft;
    let current = crate::composer_wiring::conversation_draft_key(s);
    if let Some(key) = draft_key {
        if current.as_ref() == Some(key) {
            s.draft.replace_text(composer::Drafts::restored_text(words, &s.draft.text));
            let mut original = files;
            composer::drafts::add_unique_files(&mut original, std::mem::take(&mut s.attached));
            s.attached = original;
            composer::drafts::add_unique_files(&mut s.tagged, tags);
            crate::page_points_ui::put_back(s, points);
        } else {
            s.drafts.return_to(key, words, &files, None);
            s.drafts.return_tags(key, tags);
            crate::page_points_ui::give_back(s, key, points);
        }
        s.send_refusals.insert(key.clone(), why.to_owned());
    } else if current.is_none() && same_visit {
        s.draft.replace_text(composer::Drafts::restored_text(words, &s.draft.text));
        let mut original = files;
        composer::drafts::add_unique_files(&mut original, std::mem::take(&mut s.attached));
        s.attached = original;
        composer::drafts::add_unique_files(&mut s.tagged, tags);
        crate::page_points_ui::put_back(s, points);
    }
    if current == *draft_key && (draft_key.is_some() || same_visit) { s.composer_note = Some(why.to_owned()); }
}

pub(super) fn ask_compare(s: &mut State, prompt: &str, typed: &str) -> Result<(), String> {
    if file_work_busy(s) { return Ok(()) }
    const NOT_ASKED: &str = "The comparison could not be asked. Nothing was started.";
    if prompt.trim().is_empty() { return Err("There is nothing to ask.".into()) }
    let store = s.data.clone().ok_or("Locust is not ready yet. Nothing was sent.")?;
    let cmp = asked(s).ok_or(NOT_ASKED)?;
    let id = cmp.compare_id.clone();
    let teammates: Vec<_> = cmp.slots.iter().map(|col| {
        (col.slot, synthetic_teammate(s, cmp.teammate_id.as_deref(), &col.route))
    }).collect();
    let folder = active_folder(s);
    let draft = capture_packet(s, s.attached.clone(), prompt);
    s.compare.file_request = Some(FileRequest {
        store: store.clone(), page_visit: s.page_visit,
        draft_key: crate::composer_wiring::conversation_draft_key(s), project: active_project(s),
        draft_words: Some(typed.to_owned()), compare: Some(id.clone()),
        action: FileAction::Ask(draft),
    });
    s.compare.problem = None;
    s.compare.file_work.request((store, id, prompt.to_owned(), folder, teammates), |(store, id, prompt, folder, teammates)| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            admit_ask(&store, &id, &prompt, folder, teammates, send_column_turn).map(Some)
        })).unwrap_or_else(|_| Err(locust_core::compare::UNKNOWN_COMPARISON.into()))
    });
    Ok(())
}

fn admit_ask(
    store: &crate::store::Store, id: &str, prompt: &str, folder: Option<PathBuf>,
    teammates: Vec<(CompareSlotId, locust_core::engine::Teammate)>,
    send: impl FnMut(locust_core::engine::Teammate, &CompareRoute, &str, Option<String>, Origin) -> Result<locust_core::engine::Started, String>,
) -> Result<FileReceipt, String> {
    let operation=locust_core::compare::begin_operation(store,id)?;
    admit_ask_guarded(store,id,prompt,folder,teammates,send,operation,false)
}
fn admit_ask_guarded(
    store:&crate::store::Store,id:&str,prompt:&str,folder:Option<PathBuf>,
    teammates:Vec<(CompareSlotId,locust_core::engine::Teammate)>,
    mut send:impl FnMut(locust_core::engine::Teammate,&CompareRoute,&str,Option<String>,Origin)->Result<locust_core::engine::Started,String>,
    mut operation:locust_core::compare::CompareOperation,from_desk:bool,
)->Result<FileReceipt,String>{
    const NOT_ASKED: &str = "The comparison could not be asked. Nothing was started.";
    let cmp_store = locust_core::compare::CompareStore::from_store(store).map_err(|_| NOT_ASKED)?;
    let cmp = cmp_store.get(id).map_err(|_| NOT_ASKED)?.ok_or("That comparison is no longer here.")?;
    if cmp.kept.is_some() { return Err("You kept one already; this conversation carries on with it.".into()); }
    if cmp.rerun_of.is_some() {
        return Err("A run of your benchmark is a measurement: nothing in it is asked again, kept or added to. Use the comparison it runs again.".into());
    }
    if cmp.slots.len() != teammates.len() || cmp.slots.iter().any(|col| !teammates.iter().any(|(slot,_)| *slot == col.slot)) {
        return Err(NOT_ASKED.into());
    }
    let copy_root = compare_root(store);
    let mut refused = Vec::new();
    let mut refused_now=Vec::new();
    let mut uncertain_columns=Vec::new();
    let mut receipt_problems = Vec::new();
    let mut current = cmp.clone();
    let mut admitted = false;
    let mut eligible=0;
    for col in &cmp.slots {
        if from_desk && (col.refused.is_some()||col.mission_ids.is_empty()){continue;}
        eligible+=1;
        let tm = teammates.iter().find(|(slot,_)| *slot == col.slot).unwrap().1.clone();
        let follow_id = col.mission_ids.last().cloned();
        let (copy, origin) = slot_origin_for(&cmp, col, folder.as_deref(), &copy_root, auto_is_on(store));
        if cmp.changes&&cmp.changes_in!=Some(ChangesIn::Folder)&&copy.is_none(){
            let why="That column's copy could not be read.".to_owned();
            if let Ok(saved)=cmp_store.refuse(id,col.slot,&why){current=saved;}
            refused_now.push((col.slot,why.clone()));refused.push(why);continue;
        }
        let key=format!("ask-{}",col.slot.as_str());
        match marked_send(&mut operation,&key,|marker|send(tm, &col.route, prompt, follow_id, Origin{window_send_id:Some(marker),..origin})) {
            Ok(started) => { admitted = true; match cmp_store.add_turn(id, col.slot, &started.conversation_id) {
                Ok(saved) => {current=saved;if let Err(e)=operation.finish_send(&key){receipt_problems.push(e);}},
                Err(_) => receipt_problems.push(locust_core::compare::admitted_receipt_problem(&started.conversation_id)),
            }},
            Err(why) if unknown_comparison(&why)=>{uncertain_columns.push(col.slot);receipt_problems.push(why)},
            Err(why) => {
                let why = if why == "A turn is already running in this conversation." {
                    "This column is still answering. Ask again when it has finished.".to_owned()
                } else { why };
                if let Ok(saved) = cmp_store.refuse(id, col.slot, &why) { current = saved; }
                refused_now.push((col.slot,why.clone()));
                refused.push(why);
            }
        }
    }
    let ask_refusal = (eligible>0 && refused.len() >= eligible).then(|| refused.swap_remove(0));
    let admission = draft_admission(admitted, !uncertain_columns.is_empty(), ask_refusal.clone());
    Ok(FileReceipt { admission, compare: current, initial_list: None, receipt_problems, refused_now, known_nowhere: !admitted && !uncertain_columns.is_empty(), uncertain_columns })
}

#[cfg(test)]
fn ask_compare_with(
    s: &mut State, prompt: &str,
    send: impl FnMut(locust_core::engine::Teammate, &CompareRoute, &str, Option<String>, Origin) -> Result<locust_core::engine::Started, String>,
) -> Result<(), String> {
    let store = s.data.clone().unwrap();
    let cmp = s.compare.compares.iter().find(|cmp| Some(&cmp.compare_id) == s.compare.active_id.as_ref()).unwrap();
    let teammates = cmp.slots.iter().map(|col| (col.slot, synthetic_teammate(s, cmp.teammate_id.as_deref(), &col.route))).collect();
    let receipt = admit_ask(&store, &cmp.compare_id, prompt, active_folder(s), teammates, send)?;
    merge_admission(s, receipt.compare);
    s.compare.problem = (!receipt.receipt_problems.is_empty()).then(|| receipt.receipt_problems.join("\n"));
    match receipt.admission { DraftAdmission::Refused(why) => Err(why), _ => Ok(()) }
}

pub(super) fn add_compare_column(s: &mut State, choice: ModelChoice) {
    if s.compare.add_admission.is_some() { return }
    let Some(store) = s.data.clone() else { return };
    let Some(cmp_id) = s.compare.active_id.clone() else { return };
    let Some(cmp) = s.compare.compares.iter().find(|c| c.compare_id == cmp_id) else { return };
    let route = CompareRoute {
        runtime: choice.runtime,
        model: choice.model,
        account: choice.account,
        effort: None,
        label: Some(choice.label),
        mode: None,
        instructions: None,
        why: None,
        skill: None,
    };
    let tm = synthetic_teammate(s, cmp.teammate_id.as_deref(), &route);
    let folder = active_folder(s);
    let job = s.compare.file_work.sibling().own_workers();
    let here = store.clone();
    let id = cmp_id.clone();
    s.compare.problem = None;
    job.request((store, cmp_id, route, folder, tm), |(store, id, route, folder, tm)| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| admit_model(&store, &id, route, folder, tm)))
            .unwrap_or_else(|_| Err("That model could not be asked. Nothing was started.".into()))
    });
    s.compare.add_admission = Some(Admission { store: here, compare_id: id, job });
}

fn admit_model(
    store: &crate::store::Store, id: &str, route: CompareRoute, folder: Option<PathBuf>,
    tm: locust_core::engine::Teammate,
) -> Result<ColumnReceipt, String> {
    admit_model_with_engine(store,id,route,folder,tm,locust_core::engine_api::api())
}
fn admit_model_with_engine(store:&crate::store::Store,id:&str,route:CompareRoute,folder:Option<PathBuf>,
    tm:locust_core::engine::Teammate,engine:&dyn locust_core::engine_api::EngineApi,
)->Result<ColumnReceipt,String>{
    let operation=locust_core::compare::begin_operation(store,id)?;
    admit_model_guarded(store,id,route,folder,tm,engine,operation)
}
fn admit_model_guarded(store:&crate::store::Store,id:&str,route:CompareRoute,folder:Option<PathBuf>,
    tm:locust_core::engine::Teammate,engine:&dyn locust_core::engine_api::EngineApi,
    mut operation:locust_core::compare::CompareOperation,
)->Result<ColumnReceipt,String>{

    let cmp_store = locust_core::compare::CompareStore::from_store(store).map_err(|_| "That model could not be asked. Nothing was started.")?;
    let cmp = cmp_store.get(id).map_err(|_| "That model could not be asked. Nothing was started.")?.ok_or("That comparison is no longer here.")?;
    if cmp.rerun_of.is_some() {
        return Err("A run of your benchmark is a measurement: nothing in it is asked again, kept or added to. Use the comparison it runs again.".into());
    }
    if cmp.changes {
        return Err("A comparison that changes files cannot take another model after it starts. Start a new comparison instead.".into());
    }
    if cmp.slots.iter().any(|c| c.mission_ids.len() > 1) {
        return Err("This comparison went on past its first question, so another model cannot be asked the same thing. Start a new comparison instead.".into());
    }
    let added = cmp_store.add_column(id, route)?;
    let mut problem = None;
    if let Some(col) = added.slots.last() {
        let origin = Origin {
            mode: Some(locust_core::approval::Mode::Ask),
            folder: folder.clone(),
            runtime: Some(col.route.runtime.clone()),
            account: Some(col.route.account.clone()),
            slot: Some(SlotOrigin {
                key: compare_slot_key(added.teammate_id.as_deref(), id, col.slot),
                cwd: folder,
                instructions: col.route.instructions.clone(),
                skill: col.route.skill.clone(),
                sealed: false,
            }),
            ..Default::default()
        };
        let key=format!("add-{}",col.slot.as_str());
        match marked_send(&mut operation,&key,|marker|send_column_turn_to(engine,tm,&col.route,&added.prompt,None,Origin{window_send_id:Some(marker),..origin})) {
            Ok(started)=>problem=match cmp_store.add_turn(id,col.slot,&started.conversation_id){
                Ok(_)=>operation.finish_send(&key).err(),
                Err(_)=>Some(locust_core::compare::admitted_receipt_problem(&started.conversation_id)),
            },
            Err(why) if unknown_comparison(&why)=>problem=Some(why),
            Err(why) => { let _ = cmp_store.refuse(id, col.slot, &why); }
        }
    }
    Ok(ColumnReceipt { compare: cmp_store.get(id).ok().flatten(), problem })
}

/// The web page a column's turn created, if it made one (Electron's `builtPageOf`, 0.450): the first `.html` file a
/// tool wrote or added, never a page the answer only mentions.
pub(super) fn column_html_pages(snap: &ledger::Snapshot) -> Vec<String> {
    let html = |p: &str| {
        let lower = p.to_ascii_lowercase();
        lower.ends_with(".html") || lower.ends_with(".htm")
    };
    let added = locust_core::invariants::regex(r"(?m)^\*\*\* Add File: (.+?)\s*$");
    for item in &snap.items {
        let ledger::Item::Tool { detail, .. } = item else { continue };
        if let Ok(args) = serde_json::from_str::<serde_json::Value>(&detail.arguments) {
            for key in ["file_path", "filePath", "path"] {
                if let Some(p) = args[key].as_str().filter(|p| html(p)) {
                    return vec![p.to_owned()];
                }
            }
        }
        if let Some(p) = added.captures_iter(&detail.arguments).filter_map(|c| c.get(1)).map(|m| m.as_str()).find(|p| html(p)) {
            return vec![p.to_owned()];
        }
    }
    Vec::new()
}

pub(super) fn preview_column_page(s: &mut State, slot: CompareSlotId, requested: &str) {
    let Some(store) = s.data.as_ref() else { return };
    let Some(cmp_id) = s.compare.active_id.as_deref() else { return };
    if keep_pending_for(s, store.root(), cmp_id) { return; }
    let Some(cmp) = s.compare.compares.iter().find(|c| c.compare_id == cmp_id) else {
        return;
    };
    let Some(folder) = active_folder(s) else {
        s.compare.problem = Some("No conversation folder.".into());
        return;
    };
    let copy_root = compare_root(store);
    let resolved = match resolve_compare_page_path(requested, &folder, cmp, slot, &copy_root) {
        Ok(p) => p,
        Err(why) => {
            s.compare.problem = Some(why);
            return;
        }
    };
    let copy_dir = copy_root.join(format!("{}-{}", cmp.compare_id, slot.as_str()));
    let workspace = if resolved.starts_with(&copy_dir) {
        copy_dir
    } else {
        folder
    };
    {
        let mut host = crate::invariants::lock(&s.browser.host);
        let tab_id = if let Some(id) = host.active {
            id
        } else {
            match host.add(crate::browser::Profile(None)) {
                Ok(id) => id,
                Err(why) => {
                    s.compare.problem = Some(why);
                    return;
                }
            }
        };
        // navigate() refuses the locust-page scheme a person never types; open_page serves the column's page.
        if let Err(why) = host.open_page(tab_id, &resolved, &workspace) {
            s.compare.problem = Some(why);
            return;
        }
        host.open = true;
    }
    s.compare.problem = None;
}

struct RecoveryOwner {
    initial:HashSet<String>,
    fresh:Arc<dyn Fn()->Result<Vec<String>,String>+Send+Sync>,
}

struct NativeRerunsHost {
    store: locust_core::store::Store,
    cmp_store: locust_core::compare::CompareStore,
    folder: Option<PathBuf>,
    progress: Arc<Mutex<Vec<RerunProgress>>>,
    dirty: Arc<AtomicBool>,
    receipt_problems: Arc<Mutex<Vec<String>>>,
    recovery_live: Option<RecoveryOwner>,
    engine: Option<Arc<dyn locust_core::engine_api::EngineApi>>,
    waker: Arc<Mutex<Option<Waker>>>,
}
impl NativeRerunsHost {
    fn engine(&self)->&dyn locust_core::engine_api::EngineApi{
        self.engine.as_deref().unwrap_or_else(||locust_core::engine_api::api())
    }
    fn wake(&self){
        self.dirty.store(true,Ordering::Release);
        let waker=self.waker.lock().unwrap_or_else(|e|e.into_inner()).clone();
        if let Some(waker)=waker{waker();}
    }
    fn tidy_copy(&self,compare:&Compare,recovery:bool){
        let copy_root=compare_root(&self.store);
        if compare.changes&&compare.changes_in.is_none(){
            let slots:Vec<_>=compare.slots.iter().map(|c|c.slot).collect();
            // A recovery uses the same saved worktree's repository as
            // startup, not the folder a window happens to show now.
            if recovery{
                locust_core::compare_copies::discard_compare_worktrees_of(&compare.compare_id,&slots,&copy_root);
            }else if let Some(folder)=self.folder.as_deref(){
                discard_compare_worktrees(folder,&compare.compare_id,&slots,&copy_root);
            }
        }
        let _=remove_compare_copies(&compare.compare_id,&copy_root);
    }
    /// A successful Keep remains successful even when a page in a
    /// different process held its old copy through cleanup. Startup is
    /// the next chance to remove those already-retired directories, not
    /// a new Keep or permission to delete by a loose name prefix.
    fn tidy_kept_at_startup(&self){
        use std::io::ErrorKind;
        // Only the app's own managed root is covered by this fallback.
        // A custom root or reparse point is not a new deletion authority.
        let root=compare_root(&self.store);
        if root!=self.store.root().join("compare"){return;}
        let plain=|meta:&std::fs::Metadata|{
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes()&0x400!=0{return false;}
            }
            !meta.file_type().is_symlink()
        };
        let plain_dir=|path:&Path|{
            let Ok(meta)=std::fs::symlink_metadata(path) else{return false;};
            meta.is_dir()&&plain(&meta)&&self.store.check(path).ok().as_deref()==Some(path)
        };
        if !plain_dir(&root){return;}
        let Ok(list)=self.cmp_store.list() else{return;};
        let Some(owner)=&self.recovery_live else{return;};
        for listed in list.into_iter().filter(|cmp|cmp.kept.is_some()&&copies(cmp)&&cmp.rerun_of.is_none()){
            let Ok(_operation)=locust_core::compare::begin_operation(&self.store,&listed.compare_id) else{continue;};
            let Ok(Some(cmp))=self.cmp_store.get(&listed.compare_id) else{continue;};
            if cmp.kept.is_none()||!copies(&cmp)||cmp.rerun_of.is_some(){continue;}
            let ids:Vec<_>=cmp.slots.iter().flat_map(|col|col.mission_ids.iter().chain(&col.retried))
                .chain(cmp.judge.as_ref().into_iter().flat_map(|judge|judge.mission_ids.iter().chain(&judge.panel_mission_ids))).collect();
            // Never use the earlier presentation or initial startup list
            // as new authority to remove a directory.
            let Ok(live)=(owner.fresh)() else{continue;};
            if live.iter().any(|id|ids.iter().any(|recorded|
                recorded.as_str()==id.strip_prefix("pending:").unwrap_or(id))){continue;}
            for col in &cmp.slots{
                if col.mission_ids.is_empty(){continue;}
                let name=locust_core::compare::compare_tree_id(&cmp.compare_id,col.slot);
                let copy=root.join(&name);
                // An already-removed path is not evidence authorizing
                // removal of a different path or a manifest on its own.
                match std::fs::symlink_metadata(&copy){
                    Err(e) if e.kind()==ErrorKind::NotFound=>continue,
                    Ok(_)=>{},
                    Err(_)=>continue,
                }
                if !plain_dir(&copy)||locust_core::desk_compare::checked_copy(&self.store,&cmp,col).is_err(){continue;}
                if cmp.changes_in==Some(ChangesIn::Copy){
                    // The ordinary cleanup accepts a comparison prefix.
                    // Here the existing checked exact slot is the complete
                    // authority. Do not sweep names that merely resemble it.
                    if std::fs::remove_dir_all(&copy).is_ok(){
                        let manifest=root.join(format!("{name}.manifest.json"));
                        if std::fs::symlink_metadata(&manifest).is_ok_and(|m|m.is_file()&&plain(&m))
                            && self.store.check(&manifest).ok().as_deref()==Some(manifest.as_path()){
                            let _=std::fs::remove_file(manifest);
                        }
                    }
                }else{
                    // Worktree cleanup has an additional project and git
                    // ownership proof. Never infer the project from a
                    // leftover directory's .git file.
                    let Some(mission)=col.mission_ids.last() else{continue;};
                    let Ok(snap)=locust_core::desk_compare::snapshot(&self.store,mission) else{continue;};
                    let Some(workspace)=snap.turn_metas.iter().find(|meta|meta.mission_id==*mission).and_then(|meta|meta.workspace_id.as_deref()) else{continue;};
                    let Ok(Some(project))=locust_core::folders::path_of(&self.store,workspace) else{continue;};
                    let Ok(project)=locust_core::desk_compare::checked_project(&self.store,Some(Path::new(&project)),&cmp) else{continue;};
                    let Ok(porcelain)=locust_core::changes::git(&project,&["worktree","list","--porcelain"]) else{continue;};
                    // A missing or unreadable registration must not
                    // authorize pruning any branches or other worktrees.
                    let branch=locust_core::worktrees::recorded_branch_of(&porcelain,&copy);
                    if branch==format!("locust/{name}"){
                        discard_compare_worktrees(&project,&cmp.compare_id,&[col.slot],&root);
                    }
                }
            }
        }
    }
    /// Startup and a deliberate Run again share the same checked child
    /// recovery. Holding the parent's operation for the latter does not
    /// replace the child's own gate or its fresh receipt read.
    fn recover_checked_leftover(&self,store:&locust_core::compare::CompareStore,listed:&Compare,expected_origin:Option<&str>)->Result<Option<Compare>,String>{
        let (_operation,compare,linked)=store.recovery_operation(&listed.compare_id)?;
        if let Some(origin)=expected_origin && (!linked||compare.rerun_of.as_deref()!=Some(origin)){
            return Err(locust_core::compare::UNKNOWN_COMPARISON.into());
        }
        let ids:Vec<_>=compare.slots.iter().flat_map(|c|c.mission_ids.iter().chain(c.retried.iter())).cloned()
            .chain(compare.judge.as_ref().into_iter().flat_map(|j|j.mission_ids.iter().chain(j.panel_mission_ids.iter())).cloned()).collect();
        let checked_cleanup=expected_origin.is_some()&&compare.changes&&compare.changes_in!=Some(ChangesIn::Folder)
            &&compare.slots.iter().any(|c|!c.mission_ids.is_empty());
        if checked_cleanup{
            locust_core::desk_compare::checked_project(&self.store,self.folder.as_deref(),&compare)?;
        }
        // A durable linked child has exact admission/column history.
        // Its earlier snapshot may have omitted a just-repaired run.
        // An old, unlinked interrupted row retains the pre-existing
        // Electron startup cleanup (including a killed ledger without end).
        if linked{
            let live=if let Some(owner)=&self.recovery_live{(owner.fresh)()}else{self.engine().running_missions_now()}
                .map_err(|_|locust_core::compare::UNKNOWN_COMPARISON)?;
            if live.iter().any(|id|ids.contains(id)){return Ok(None);}
            for id in &ids{self.phase_checked(id)?;}
            if locust_core::desk_compare::checked_recovery_copies_absent(&self.store,&compare,self.folder.as_deref())?{
                // Cleanup had already completed. This road does not call
                // tidy or let an absent path authorize a new deletion.
                return store.settle(&compare.compare_id).map(Some);
            }
            for col in &compare.slots{locust_core::desk_compare::checked_copy(&self.store,&compare,col)?;}
        }else if !self.live_checked(&ids)?.is_empty(){return Ok(None);}
        self.tidy_copy(&compare,expected_origin.is_none());
        // The existing tidy helpers may ignore a git or file-removal
        // failure. A deliberate press may not call that a recovered copy.
        if checked_cleanup&&!locust_core::desk_compare::checked_recovery_copies_absent(&self.store,&compare,self.folder.as_deref())?{
            return Err(locust_core::compare::UNKNOWN_COMPARISON.into());
        }
        store.settle(&compare.compare_id).map(Some)
    }
    fn start_column(&self, compare:&Compare, col:&locust_core::compare::CompareSlot,
        retry:bool,operation:&mut locust_core::compare::CompareOperation)->Result<(),String>{
        let tm=locust_core::desk_compare::teammate(&self.store,compare.teammate_id.as_deref(),&col.route)?;
        let root=compare_root(&self.store);
        // A retry uses this exact column's durable receipt, not an
        // existing path of the same name that may have been replaced.
        if retry { locust_core::desk_compare::checked_copy(&self.store,compare,col)?; }
        let (copy,origin)=slot_origin_for(compare,col,self.folder.as_deref(),&root,auto_is_on(&self.store));
        let copy=copy.ok_or("That column's copy could not be read.")?;
        if compare.changes && compare.changes_in!=Some(ChangesIn::Folder) {
            let wanted=root.join(locust_core::compare::compare_tree_id(&compare.compare_id,col.slot));
            if copy!=wanted || !std::fs::symlink_metadata(&copy).is_ok_and(|m|m.is_dir())
                || copy.canonicalize().ok().and_then(|p|p.parent().map(Path::to_path_buf))!=root.canonicalize().ok()
            {return Err("That column's copy could not be read.".into());}
        }
        let marker=format!("{}-{}",if retry{"retry"}else{"start"},col.slot.as_str());
        match marked_send(operation,&marker,|send_marker|send_column_turn_to(self.engine(),tm,&col.route,&compare.prompt,None,
            Origin{window_send_id:Some(send_marker),..origin})){
            Ok(started)=>{
                let saved=if retry{self.cmp_store.retry(&compare.compare_id,col.slot,&started.conversation_id)}
                    else{self.cmp_store.add_turn(&compare.compare_id,col.slot,&started.conversation_id)};
                saved.map_err(|_|locust_core::compare::admitted_receipt_problem(&started.conversation_id))?;
                operation.finish_send(&marker)?;
            }
            Err(why) if unknown_comparison(&why)=>return Err(why),
            Err(why)=>{self.cmp_store.refuse(&compare.compare_id,col.slot,&why)?;}
        }
        Ok(())
    }
}
impl CompareRerunsHost for NativeRerunsHost {
    // The application only starts via the checked methods, below. The
    // legacy trait entry points are used by core stand-ins, not this host.
    fn begin(&self,_:&Compare){}
    fn judge(&self,_:&Compare,_:&CompareRoute,_:Option<&str>,_:&[CompareRoute])->Option<String>{
        Some(locust_core::compare::UNKNOWN_COMPARISON.into())
    }
    fn retry(&self,_:&Compare,_:CompareSlotId)->Option<String>{Some(locust_core::compare::UNKNOWN_COMPARISON.into())}
    fn begin_checked(&self,compare:&Compare,operation:Option<&mut locust_core::compare::CompareOperation>,stopped:&dyn Fn()->bool)->Result<(),String>{
        let operation=operation.ok_or(locust_core::compare::UNKNOWN_COMPARISON)?;
        for col in &compare.slots{
            if stopped(){break;}
            self.start_column(compare,col,false,operation)?;
        }
        Ok(())
    }
    fn retry_checked(&self,compare:&Compare,slot:CompareSlotId,operation:Option<&mut locust_core::compare::CompareOperation>)->Result<(),String>{
        let col=compare.slots.iter().find(|c|c.slot==slot).ok_or("That comparison has no such column.")?;
        self.start_column(compare,col,true,operation.ok_or(locust_core::compare::UNKNOWN_COMPARISON)?)
    }
    fn judge_checked(&self,compare:&Compare,route:&CompareRoute,criteria:Option<&str>,panel:&[CompareRoute],
        operation:Option<&mut locust_core::compare::CompareOperation>,stopped:&dyn Fn()->bool)->Result<Option<String>,String>{
        let operation=operation.ok_or(locust_core::compare::UNKNOWN_COMPARISON)?;
        for col in &compare.slots{locust_core::desk_compare::checked_copy(&self.store,compare,col)?;}
        let spoken=desk_compare_write::judge_spoken(&self.store,compare,self.engine())?;
        let routes:Vec<_>=std::iter::once(route.clone()).chain(panel.iter().cloned()).collect();
        let teammates=routes.iter().map(|r|locust_core::desk_compare::teammate(&self.store,None,r)).collect::<Result<Vec<_>,_>>()?;
        match admit_judge_held(&self.store,&compare.compare_id,self.folder.clone(),routes,teammates,criteria.unwrap_or_default(),
            spoken,self.engine(),operation,stopped){
            Ok(_)=>Ok(None),
            Err(why) if operation.has_uncertain() || unknown_comparison(&why)=>Err(why),
            Err(why)=>Ok(Some(why)),
        }
    }
    fn live(&self,mission_id:&str)->bool{self.live_checked(&[mission_id.into()]).map_or(true,|ids|!ids.is_empty())}
    fn live_checked(&self,ids:&[String])->Result<Vec<String>,String>{
        let known=if let Some(live)=&self.recovery_live{live.initial.clone()}else{
            self.engine().running_missions_now().map_err(|_|locust_core::compare::UNKNOWN_COMPARISON)?.into_iter().collect()
        };
        Ok(ids.iter().filter(|id|known.contains(*id)).cloned().collect())
    }
    fn phase_of(&self,mission_id:&str)->Option<String>{self.phase_checked(mission_id).ok().flatten()}
    fn phase_checked(&self,mission_id:&str)->Result<Option<String>,String>{
        let snap=locust_core::desk_compare::snapshot(&self.store,mission_id).map_err(|_|locust_core::compare::UNKNOWN_COMPARISON)?;
        if snap.running||snap.run_end.is_none(){return Err(locust_core::compare::UNKNOWN_COMPARISON.into());}
        Ok(Some(if snap.failed{"failed"}else{"completed"}.into()))
    }
    fn stop_mission(&self,mission_id:&str){let _=self.stop_checked(mission_id);}
    fn stop_checked(&self,mission_id:&str)->Result<(),String>{
        match self.engine().stop_mission(mission_id){
            Ok(_)=>Ok(()),
            Err(why) if why==locust_core::native::STOP_MISSION_NOT_ACTIVE=>Ok(()),
            Err(_)=>Err(locust_core::compare::UNKNOWN_COMPARISON.into()),
        }
    }
    fn tidy(&self,compare:&Compare){self.tidy_copy(compare,self.recovery_live.is_some());}
    fn tidy_checked(&self,compare:&Compare,held:bool)->Result<(),String>{
        let _operation=if held{None}else{Some(locust_core::compare::begin_operation(&self.store,&compare.compare_id)?)};
        if held{for col in &compare.slots{locust_core::desk_compare::checked_copy(&self.store,compare,col)?;}}
        self.tidy(compare);
        Ok(())
    }
    fn recover_leftover(&self,store:&locust_core::compare::CompareStore,listed:&Compare)->Result<Option<Compare>,String>{
        self.recover_checked_leftover(store,listed,None)
    }
    fn tell(&self,_compares:Vec<Compare>,progress:Vec<RerunProgress>){
        *self.progress.lock().unwrap_or_else(|e|e.into_inner())=progress;
        self.wake();
    }
    fn problem(&self,_origin:&str,why:&str){
        self.receipt_problems.lock().unwrap_or_else(|e|e.into_inner()).push(why.to_owned());
        self.wake();
    }
}

#[derive(Clone)]
pub(super) struct RerunOwner {
    runner:Arc<CompareReruns>,
    host:Arc<NativeRerunsHost>,
}
impl RerunOwner {
    fn start(&self,store:&crate::store::Store,chosen:Option<&Path>,id:&str,times:usize,wait:bool,
        engine:Option<Arc<dyn locust_core::engine_api::EngineApi>>)->Result<Compare,String>{
        if self.host.store.root()!=store.root()||self.host.store.electron()!=store.electron(){return Err("That comparison is no longer here.".into());}
        if !locust_core::compare::RERUN_TIMES.contains(&times){return Err("Run it again once, or three times.".into());}
        if self.runner.progress().iter().any(|p|p.origin_id==id){
            return Err("It is running again already. Stop it, or wait for it to finish.".into());
        }
        let operation=locust_core::compare::begin_operation(store,id)?;
        let cmp=self.host.cmp_store.get(id)?.ok_or("That comparison is no longer here.")?;
        if let Some(why)=locust_core::compare::rerun_refusal_of(&cmp){return Err(why.into());}
        let folder=locust_core::desk_compare::checked_project(store,chosen,&cmp)?;
        let host=Arc::new(NativeRerunsHost{store:store.clone(),cmp_store:self.host.cmp_store.clone(),
            folder:Some(folder),progress:self.host.progress.clone(),dirty:self.host.dirty.clone(),
            receipt_problems:self.host.receipt_problems.clone(),recovery_live:None,engine,waker:self.host.waker.clone()});
        let ids:Vec<_>=cmp.slots.iter().flat_map(|c|c.mission_ids.iter().chain(c.retried.iter())).cloned()
            .chain(cmp.judge.as_ref().into_iter().flat_map(|j|j.mission_ids.iter().chain(j.panel_mission_ids.iter())).cloned()).collect();
        if !host.live_checked(&ids)?.is_empty(){return Err("Wait for the comparison to finish before running it again.".into());}
        for id in &ids{let snap=locust_core::desk_compare::snapshot(store,id)?;
            if snap.run_end.is_none()||snap.running{return Err(locust_core::compare::UNKNOWN_COMPARISON.into());}}
        // The origin has been checked in its own folder and owns the
        // parent gate. A deliberate new batch may repair an earlier
        // linked child; no background read, timer or retry does this.
        for child in &cmp.reruns {
            let previous=self.host.cmp_store.get(child)?.ok_or(locust_core::compare::UNKNOWN_COMPARISON)?;
            if previous.settled {
                if previous.rerun_of.as_deref()!=Some(id){return Err(locust_core::compare::UNKNOWN_COMPARISON.into());}
            }else{
                let over=host.recover_checked_leftover(&self.host.cmp_store,&previous,Some(id))?
                    .ok_or(locust_core::compare::UNKNOWN_COMPARISON)?;
                host.tell(vec![over],self.runner.progress());
            }
        }
        self.runner.start_checked(cmp,times,wait,host,operation)
    }
    fn checked(&self,origin:&str,cmp:&str)->Result<bool,String>{
        let Some(row)=self.host.cmp_store.get(cmp)? else{return Ok(false)};
        if row.rerun_of.as_deref()!=Some(origin){return Ok(false);}
        Ok(self.runner.checked(origin,cmp))
    }
    fn stop(&self,origin:&str){self.runner.stop(origin);}
}

fn ensure_reruns(s:&mut State)->Option<RerunOwner>{
    let store=s.data.clone()?;
    let scope=(store.root().to_owned(),store.electron().to_owned());
    if s.compare.rerun_scope.as_ref()!=Some(&scope){
        s.compare.reruns=None;s.compare.rerun_owner=None;
        s.compare.rerun_progress=Default::default();s.compare.rerun_dirty=Default::default();
        s.compare.rerun_receipt_problems=Default::default();
        s.compare.rerun_scope=Some(scope);
    }
    if let Some(owner)=&s.compare.rerun_owner{return Some(owner.clone());}
    let cmp_store=locust_core::compare::CompareStore::from_store(&store).ok()?;
    let host=Arc::new(NativeRerunsHost{store,cmp_store:cmp_store.clone(),folder:None,
        progress:s.compare.rerun_progress.clone(),dirty:s.compare.rerun_dirty.clone(),
        receipt_problems:s.compare.rerun_receipt_problems.clone(),recovery_live:None,engine:None,waker:s.compare.rerun_waker.clone()});
    let runner=Arc::new(CompareReruns::new(cmp_store,host.clone()));
    let owner=RerunOwner{runner:runner.clone(),host};
    s.compare.reruns=Some(runner);s.compare.rerun_owner=Some(owner.clone());
    Some(owner)
}

pub(super) fn desk_rerun_owner(s:&State)->Option<RerunOwner>{
    if s.compare.startup_recovery || s.compare.recover_when_joined {None}else{s.compare.rerun_owner.clone()}
}

pub(super) fn start_benchmark_rerun(s:&mut State,times:usize){
    // App.tsx:5303–5314 and CompareBenchmark.tsx:96,115 keep each
    // refused press's reason in its benchmark. Recovery owns the old
    // cleanup; an ignored press must neither replay nor look like it went.
    let origin=s.compare.active_id.clone().map(|id|{
        s.compare.compares.iter().find(|c|c.compare_id==id).and_then(|c|c.rerun_of.clone()).unwrap_or(id)
    });
    let held=if s.compare.startup_recovery {
        Some("Locust is still cleaning up earlier runs. Wait for it to finish, then run again.")
    }else if s.compare.rerun_start.is_pending(){
        Some("Locust is still starting a benchmark. Wait for its answer, then run again.")
    }else{None};
    if let Some(why)=held{
        if let Some(id)=origin{s.compare.benchmark_problem=Some((id,why.into()));}
        return;
    }
    s.compare.recover_when_joined=false;
    let Some(id)=origin else{return};
    let Some(folder)=active_folder(s) else{s.compare.benchmark_problem=Some((id,"No conversation folder.".into()));return;};
    let Some(store)=s.data.clone() else{return};
    let Some(owner)=ensure_reruns(s) else{return};
    s.compare.benchmark_problem=None;
    s.compare.rerun_start.request((store,folder,id,times,owner),|(store,folder,id,times,owner)|{
        let scope=(store.root().to_owned(),store.electron().to_owned());
        let answer=owner.start(&store,Some(&folder),&id,times,false,None).map(|_|());
        (scope,id,answer)
    });
}

pub(super) fn stop_benchmark_rerun(s:&mut State){
    let Some(id)=s.compare.active_id.as_deref() else{return};
    let origin=s.compare.compares.iter().find(|c|c.compare_id==id).and_then(|c|c.rerun_of.as_deref()).unwrap_or(id);
    if let Some(owner)=&s.compare.rerun_owner{owner.stop(origin);}
}

/// Electron main/index.ts:8389–8403, these three messages use the SAME
/// owner as the benchmark controls in the desktop window.
pub(crate) const DESK_RERUN_CHANNELS:&[&str]=&["compare:rerun","compare:rerun-checked","compare:rerun-stop"];
pub(super) fn desk_rerun(store:&crate::store::Store,chosen:Option<&Path>,owner:Option<RerunOwner>,
    engine:Option<Arc<dyn locust_core::engine_api::EngineApi>>,channel:&str,args:&[locust_core::desk_host::DeskValue])
    ->Result<locust_core::desk_host::DeskValue,String>{
    use locust_core::desk_host::DeskValue;
    use serde_json::{Value,json};
    fn id(arg:&DeskValue)->Option<&str>{match arg{DeskValue::Json(Value::String(s)) if locust_core::ledger::safe_id(s)=>Some(s.as_str()),_=>None}}
    let owner=owner.ok_or("Locust has not read its benchmark owner yet.")?;
    if owner.host.store.root()!=store.root()||owner.host.store.electron()!=store.electron(){return Err("The comparison's profile changed.".into());}
    match channel{
        "compare:rerun"=>{
            let outcome=(||{
                let invalid=||"That comparison cannot be run again.".to_owned();
                let [first,DeskValue::Json(times),rest@..]=args else{return Err(invalid());};
                let id=id(first).ok_or_else(invalid)?;
                let times=times.as_u64().and_then(|n|usize::try_from(n).ok()).ok_or_else(invalid)?;
                let wait=match rest{[]|[DeskValue::Undefined]=>false,[DeskValue::Json(Value::Bool(v))]=>*v,_=>return Err(invalid())};
                owner.start(store,chosen,id,times,wait,engine)
            })();
            Ok(DeskValue::Json(match outcome{Ok(c)=>json!({"ok":true,"compare":locust_core::desk_compare::public_compare(&c)}),Err(message)=>json!({"ok":false,"message":message})}))
        }
        "compare:rerun-checked"=>{
            let [first,second]=args else{return Ok(DeskValue::Json(json!(false)));};
            let (Some(origin),Some(cmp))=(id(first),id(second))else{return Ok(DeskValue::Json(json!(false)));};
            Ok(DeskValue::Json(json!(owner.checked(origin,cmp)?)))
        }
        "compare:rerun-stop"=>{
            if let [first]=args && let Some(origin)=id(first){owner.stop(origin);}
            Ok(DeskValue::Undefined)
        }
        _=>Err("That comparison request was rejected.".into())
    }
}

pub(super) fn poll(s: &mut State) -> bool {
    let _=ensure_reruns(s);
    let mut admissions = poll_admissions(s);
    if let Some((scope,id,result))=s.compare.rerun_start.take(){
        if compare_list_scope(s).as_ref()==Some(&scope) && let Err(why)=result{
            s.compare.benchmark_problem=Some((id,why));
        }
        admissions=true;
    }
    // The copy receipt's check stands for its hold, then goes: its press asked a wake for the end, and this poll is
    // where that wake lands. Without this the check stayed until something else rebuilt the window.
    let receipt_ended = s.compare.copied.as_ref().is_some_and(|(_, _, at)| at.elapsed() >= crate::look::motion::COMPARE_COPY_RECEIPT_HOLD);
    if receipt_ended {
        s.compare.copied = None;
    }
    let Some(store) = s.data.clone() else {
        s.compare.ledger_reader.poll(None, Vec::new());
        if s.compare.snapshot_profile.take().is_some() { s.compare.snapshots.clear(); }
        return receipt_ended | admissions;
    };
    let mut changed = compare_benchmark::poll_use_model(s) | receipt_ended | admissions;
    changed |= poll_compare_list(s);
    let rerun = s.compare.rerun_dirty.swap(false, Ordering::AcqRel);
    if rerun || (s.compare.list_asked != compare_list_scope(s) && (s.compare.list_asked.is_some() || !s.compare.loaded)) {
        reload_compares(s);
        changed = true;
    }
    let receipt_problems = std::mem::take(&mut *s.compare.rerun_receipt_problems.lock().unwrap_or_else(|e| e.into_inner()));
    if !receipt_problems.is_empty() {
        s.compare.problem = Some(receipt_problems.join("\n"));
        changed = true;
    }
    let mut ids: Vec<String> = Vec::new();
    let cmp = s.compare.active_id.as_deref().and_then(|id| s.compare.compares.iter().find(|c| c.compare_id == id));
    let mut collect_cmp = |c: &Compare| {
        for col in &c.slots { ids.extend(col.mission_ids.iter().cloned()); }
        ids.extend(newest_judge_mission_ids(c.judge.as_ref()));
    };
    if let Some(cmp) = cmp {
        collect_cmp(cmp);
        for rid in &cmp.reruns {
            if let Some(rc) = s.compare.compares.iter().find(|c| &c.compare_id == rid) { collect_cmp(rc); }
        }
    }
    let watched = ids.clone();
    ids.extend([&s.compare.draft_mission_id, &s.compare.tune_combine_mission_id, &s.compare.tune_note_mission_id]
        .into_iter().flatten().cloned());
    let profile = (store.root().to_owned(), store.electron().to_owned());
    // The rendered column cache survives closing Compare, unlike the live
    // sessions. Its own profile must therefore be checked independently.
    if s.compare.snapshot_profile.as_ref().is_some_and(|old| old != &profile) {
        changed |= !s.compare.snapshots.is_empty();
        s.compare.snapshots.clear();
    }
    s.compare.snapshot_profile = Some(profile);
    s.compare.ledger_reader.poll(Some(&store), ids);
    let load_mission = |s: &State, id: &str| s.compare.ledger_reader.get(id).cloned();

    if let Some(draft_id)=s.compare.draft_mission_id.clone(){
        let real_admission=s.compare.draft_wait.is_some();
        let terminal=load_mission(s,&draft_id).filter(|snap|!snap.running&&(!real_admission||snap.run_end.is_some())).map(|snap|{
            let pts=drafted_points(&snapshot_final_text(&snap));
            if pts.is_empty(){Err("It wrote no points. Write them yourself, or pick another model.".into())}else{Ok(pts)}
        });
        if terminal.is_some(){
            if s.compare.draft_resolution.is_none(){resolve_draft(s,terminal,false);changed=true;}
        }else if let Some(wait)=s.compare.draft_wait.as_mut(){
            let known=s.engine_presentation_known.then(||s.engine_presentation.as_ref()).flatten()
                .and_then(|reads|reads.live_mission_ids.as_ref()).map(|ids|ids.contains(&draft_id));
            if known==Some(true){wait.seen_live=true;wait.checked_absence=false;}
            if known.is_none(){wait.checked_absence=false;}
            let expired=Instant::now()>=wait.deadline&&!wait.stop_sent;
            let absent=known==Some(false)&&(wait.seen_live||wait.stop_sent)&&!wait.checked_absence;
            if s.compare.draft_resolution.is_none()&&(expired||absent){
                if expired{wait.stop_sent=true;}
                wait.checked_absence=true;
                resolve_draft(s,None,expired);changed=true;
            }
        }
    }
    if let Some(comb_mid) = s.compare.tune_combine_mission_id.clone()
        && let Some(snap) = load_mission(s, &comb_mid)
        && !snap.running
    {
        s.compare.tune_combine_mission_id = None;
        let cmp_opt = s
            .compare
            .tune_combine_compare_id
            .as_deref()
            .and_then(|cid| s.compare.compares.iter().find(|c| c.compare_id == cid))
            .cloned();
        let baseline = cmp_opt
            .as_ref()
            .and_then(|c| locust_core::tune::combine_setups(c))
            .map(|setups| setups.kept)
            .unwrap_or_default();
        if snap.failed {
            s.compare.tune_combine_error = Some(locust_core::tune::TUNE_COMBINE_FALLBACK.to_owned());
        } else {
            let text = snapshot_final_text(&snap);
            match locust_core::tune::parse_tune_combine_receipt(&text, &baseline) {
                Ok((inst, note)) => {
                    s.compare.tune_combine_instructions = Some(inst);
                    s.compare.tune_combine_note = Some(note);
                    s.compare.tune_combine_error = None;
                    // KeptInstructions.tsx:132-135: the combined words are offered afresh, even after Use or Not now.
                    if let Some(cid) = s.compare.tune_combine_compare_id.as_deref() {
                        let key = format!("{cid}:");
                        for state in std::iter::once(&mut s.compare.kept_offer)
                            .chain(s.compare.thread_kept_offer.as_mut().map(|(_, state)| state))
                            .filter(|state| state.for_key.starts_with(&key))
                        {
                            state.applied = false;
                            state.dismissed = false;
                        }
                    }
                }
                Err(msg) => s.compare.tune_combine_error = Some(msg.to_owned()),
            }
        }
        changed = true;
    }
    if let Some(note_mid) = s.compare.tune_note_mission_id.clone()
        && let Some(snap) = load_mission(s, &note_mid)
        && !snap.running
    {
        s.compare.tune_note_mission_id = None;
        s.compare.tune_note_error = None;
        let cmp_opt = s
            .compare
            .tune_note_compare_id
            .as_deref()
            .and_then(|cid| s.compare.compares.iter().find(|c| c.compare_id == cid))
            .cloned();
        s.compare.tune_note_edits.clear();
        s.compare.tune_note_saved = None;
        // Electron's TUNE_LESSON_NOTE_CHANNEL: a reply that will not read saves nothing and says so; one that reads
        // saves its one lesson, or says in one line why there is none.
        let parsed = if snap.failed {
            None
        } else {
            Some(locust_core::tune::parse_tune_lesson(&snapshot_final_text(&snap)))
        };
        match parsed {
            Some(parsed) if parsed.ok => {
                s.compare.tune_note_edits = parsed.edits;
                s.compare.tune_note_status = parsed.message.map(str::to_owned);
                if let Some(lesson) = parsed.lesson
                    && let Some(cmp) = cmp_opt
                    && let Some(store) = s.data.clone()
                    && let Some(tm_id) = cmp.teammate_id
                {
                    let job = s.compare.file_work.sibling().own_workers();
                    let here = store.clone();
                    let id = cmp.compare_id;
                    job.request((store, tm_id, id.clone(), lesson), |(store, tm_id, id, lesson)| {
                        locust_core::tune_lesson_store::add(&store, locust_core::tune_lesson_store::NewTuneLesson {
                            teammate_id: &tm_id, compare_id: &id, lesson: &lesson,
                        })
                    });
                    s.compare.tune_note_save = Some(Admission { store: here, compare_id: id, job });
                }
            }
            _ => {
                s.compare.tune_note_status = Some(locust_core::tune::TUNE_LESSON_FALLBACK.to_owned());
            }
        }
        changed = true;
    }

    if cmp_is_not_shown(s) { return changed | count_changes(s); }
    let answer = crate::read_engine_presentation(s);
    let owned = answer.as_ref().or(s.engine_presentation.as_ref()).cloned();
    for id in watched {
        let Some(mut snap) = load_mission(s, &id) else { continue };
        if answer.is_none() && !snap.running && !s.compare.snapshots.contains_key(&id) {
            // First terminal-looking read has not yet been confirmed. Keep
            // this column loading; otherwise its count-changes receipt is lost.
            continue;
        }
        // A quiet ledger can look interrupted while its engine still owns the turn. A terminal
        // receipt takes precedence even while the engine is finishing its bookkeeping.
        if answer.is_none() && !snap.running && s.compare.snapshots.get(&id).is_some_and(|was| was.running) {
            // Keep the last live card until the engine's next real answer.
            snap.running = true;
            snap.interrupted = false;
            snap.recovery = None;
        }
        if snap.interrupted && owned.as_ref().is_some_and(|owned| owned.owns(&id) || owned.owns(&snap.tip)) {
            snap.running = true;
            snap.interrupted = false;
            snap.recovery = None;
        }
        if s.compare.snapshots.get(&id) != Some(&snap) {
            s.compare.snapshots.insert(id, snap);
            changed = true;
        }
    }
    changed |= count_changes(s);
    changed |= ask_waiting_judge(s);
    changed
}

// Older fixtures wrote a ledger and immediately inspected the synchronous
// poll. Await the same real reader: settle an outstanding answer (which may
// predate a fixture's write), ask its next normal look, and take that receipt.
#[cfg(test)]
pub(super) fn readers_for_test(s: &State) -> [(&'static str, Latest<()>); 2] {
    [("a comparison's columns", s.compare.ledger_reader.beside_for_test()), ("a kept tune's sources", s.compare.kept_read_job.sibling())]
}
#[cfg(test)]
pub(super) fn await_display_ledgers(s: &mut State) {
    let requested = s.compare.ledger_reader.requested;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        s.compare.ledger_reader.wait_for_answer();
        poll(s);
        if s.compare.ledger_reader.scope.is_none() { return; }
        if s.compare.ledger_reader.requested > requested {
            s.compare.ledger_reader.wait_for_answer();
            poll(s);
            return;
        }
        assert!(std::time::Instant::now() < deadline, "a fresh comparison read did not begin");
    }
}

fn cmp_is_not_shown(s: &State) -> bool {
    s.compare.active_id.as_deref().is_none_or(|id| !s.compare.compares.iter().any(|cmp| cmp.compare_id == id))
}

/// A judge asked while a copy's check ran is asked again once every check has said (0.811), and once only: the wait
/// is cleared before asking, so a refusal (no model to judge, no points for three) is said and not asked every tick.
pub(super) fn ask_waiting_judge(s: &mut State) -> bool {
    if s.compare.judge_admission.is_some() { return false }
    let Some(id) = s.compare.judge_waiting.clone() else { return false };
    if s.compare.active_id.as_deref() != Some(id.as_str()) {
        return false;
    }
    let Some(cmp) = s.compare.compares.iter().find(|c| c.compare_id == id).cloned() else {
        s.compare.judge_waiting = None;
        return false;
    };
    if checks_running(s, &cmp) {
        return false;
    }
    s.compare.judge_waiting = None;
    ask_judge(s);
    true
}

/// A column's time is each of its runs' own first event to last, added up (App.tsx's `runSpanMs` per cell): the wait
/// between one turn and the next was nobody's work, so it is never counted.
fn snapshot_span_ms(snap: &ledger::Snapshot) -> Option<u64> {
    let ms: i64 = snap
        .timings
        .iter()
        .filter_map(|turn| {
            let t0 = chrono::DateTime::parse_from_rfc3339(turn.first_at.as_deref()?).ok()?;
            let t1 = chrono::DateTime::parse_from_rfc3339(turn.last_at.as_deref()?).ok()?;
            Some((t1 - t0).num_milliseconds().max(0))
        })
        .sum();
    (ms > 0).then_some(ms as u64)
}

fn format_span(snap: &ledger::Snapshot) -> Option<String> {
    snapshot_span_ms(snap).map(ledger::duration_text)
}

fn snapshot_cost(snap: &ledger::Snapshot) -> Option<RunCost> {
    snap.cost.clone()
}

fn format_cost(snap: &ledger::Snapshot) -> Option<String> {
    cost_line(snapshot_cost(snap).as_ref())
}

pub(super) fn benchmark_runs_for(s: &State, origin: &Compare) -> Vec<BenchmarkRunInput> {
    let mut runs_cmps: Vec<&Compare> = vec![origin];
    for rid in &origin.reruns {
        if let Some(rc) = s.compare.compares.iter().find(|c| &c.compare_id == rid) {
            runs_cmps.push(rc);
        }
    }
    let setups = has_column_instructions(origin);
    runs_cmps
        .into_iter()
        .map(|cmp| {
            let slot_ids: Vec<CompareSlotId> = cmp.slots.iter().map(|c| c.slot).collect();
            let slot_strs: Vec<&str> = slot_ids.iter().map(|sl| sl.as_str()).collect();
            let scorecard = cmp.judge.as_ref().and_then(|j| {
                // App.tsx:5371–5372 uses no scorecard until all judges have finished.
                if newest_judge_mission_ids(Some(j)).iter().any(|id| s.compare.snapshots.get(id).is_some_and(|sn| sn.running)) {
                    return None;
                }
                let points = criteria_lines(j.criteria.as_deref());
                let weights = criteria_weights(j.criteria.as_deref());
                let first_text = j
                    .mission_ids
                    .last()
                    .and_then(|id| s.compare.snapshots.get(id))
                    .map(snapshot_final_text)
                    .unwrap_or_default();
                if j.panel.is_empty() {
                    weighted(parse_scorecard(&first_text, &slot_strs, &points), &weights)
                } else {
                    let mut cards: Vec<Option<Scorecard>> = Vec::new();
                    let mut all_ids: Vec<Option<&str>> = vec![j.mission_ids.last().map(String::as_str)];
                    for m in &j.panel {
                        all_ids.push(Some(m.mission_id.as_str()));
                    }
                    for id_opt in all_ids {
                        let card = id_opt
                            .and_then(|id| s.compare.snapshots.get(id))
                            .filter(|sn| !sn.running)
                            .map(snapshot_final_text)
                            .filter(|t| !t.is_empty())
                            .and_then(|t| parse_scorecard(&t, &slot_strs, &points));
                        cards.push(card);
                    }
                    let refs: Vec<Option<&Scorecard>> = cards.iter().map(|c| c.as_ref()).collect();
                    weighted(panel_vote(&refs), &weights)
                }
            });

            let answers = cmp
                .slots
                .iter()
                .map(|col| {
                    let snap = col.mission_ids.last().and_then(|id| s.compare.snapshots.get(id));
                    // App.tsx:5387 and :5593–5613: completed answers only; a stopped turn
                    // is not an answer even when its transcript contains some words.
                    let answered = snap.is_some_and(|sn| {
                        !sn.running && !sn.failed && !sn.interrupted
                            && !matches!(sn.run_end, Some(ledger::RunEnd::Cancelled))
                    }) && !col.mission_ids.iter().any(|id| s.compare.snapshots.get(id).is_some_and(|sn| sn.running));
                    let (met, of) = scorecard
                        .as_ref()
                        .map(|sc| {
                            score_of(
                                sc.verdicts.get(col.slot.as_str()).map(Vec::as_slice),
                                sc.weights.as_deref(),
                            )
                        })
                        .filter(|(_, of)| *of > 0)
                        .map_or((None, None), |(m, o)| (Some(m), Some(o)));
                    // A check still running says nothing yet: the run is not counted as checked (App.tsx 0.811).
                    let check = snap
                        .and_then(|sn| snapshot_check(sn, &s.running_checks))
                        .filter(|c| c.outcome != JudgedCheckOutcome::Running)
                        .map(|c| match c.outcome {
                            JudgedCheckOutcome::Passed => BenchmarkCheck::Passed,
                            JudgedCheckOutcome::Failed => BenchmarkCheck::Failed,
                            JudgedCheckOutcome::TimedOut => BenchmarkCheck::TimedOut,
                            _ => BenchmarkCheck::CouldNotRun,
                        });
                    let key = if setups {
                        format!("{}:{}#{}", col.route.runtime, col.route.model, col.slot.as_str())
                    } else {
                        format!("{}:{}", col.route.runtime, col.route.model)
                    };
                    let name = if setups && origin.kept.is_some() {
                        locust_core::compare::setup_name(col)
                    } else if setups {
                        blind_name(col.slot, true)
                    } else {
                        compare_route_name(&col.route)
                    };
                    BenchmarkAnswer {
                        key,
                        runtime: col.route.runtime.clone(),
                        model: col.route.model.clone(),
                        effort: col.route.effort.clone(),
                        name,
                        answered,
                        met,
                        of,
                        span_ms: snap.and_then(snapshot_span_ms),
                        cost: snap.and_then(snapshot_cost),
                        check,
                        slot: setups.then_some(col.slot),
                    }
                })
                .collect();

            BenchmarkRunInput {
                compare_id: cmp.compare_id.clone(),
                answers,
            }
        })
        .collect()
}

pub(super) fn benchmark_entries(s: &State) -> Vec<BenchmarkEntry> {
    let prog_list = s
        .compare
        .rerun_progress
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    s.compare
        .compares
        .iter()
        .filter(|c| c.rerun_of.is_none() && !c.reruns.is_empty())
        .map(|origin| {
            let runs_input = benchmark_runs_for(s, origin);
            let rows = benchmark_rows(&runs_input);
            let models = origin
                .slots
                .iter()
                .map(|c| c.route.label.clone().unwrap_or_else(|| c.route.model.clone()))
                .collect();
            let judge_name = origin
                .judge
                .as_ref()
                .map(|j| j.route.label.clone().unwrap_or_else(|| j.route.model.clone()));
            let last_at = origin
                .reruns
                .last()
                .and_then(|rid| s.compare.compares.iter().find(|c| &c.compare_id == rid))
                .map_or_else(|| origin.created_at.clone(), |c| c.created_at.clone());
            let progress = prog_list
                .iter()
                .find(|p| p.origin_id == origin.compare_id)
                .cloned();
            BenchmarkEntry {
                compare_id: origin.compare_id.clone(),
                question: origin.prompt.clone(),
                teammate_id: origin.teammate_id.clone(),
                models,
                runs: 1 + origin.reruns.len(),
                judge_name,
                last_at,
                rows,
                progress,
                changes: origin.changes,
            }
        })
        .collect()
}

// ---- Composer controls ----------------------------------------------------------------------------------------------

/// Composer.tsx:98-101.
const AUTO_COMPARE_CONSEQUENCE: &str = "Each model works in its own copy and runs what it needs without asking; only the one you keep comes into your folder. A copy is not a wall: like Auto anywhere, a model can still change files outside it.";
/// Composer.tsx:103-106: the same choice in a folder too big to copy.
const AUTO_COMPARE_IN_PLACE: &str = "This folder is too big to copy, so each model works in the folder itself and runs what it needs without asking: every model\u{2019}s changes land in your folder as it makes them, whichever one you keep.";
/// Composer.tsx:2548,2652.
const ASK_COMPARE_CONSEQUENCE: &str = "Each model answers. Nothing in your folder changes.";

/// Composer.tsx:1095: models are picked, so the box speaks for the comparison and not for one route.
pub(super) fn comparing(s: &State) -> bool {
    s.compare.composer_mode != CompareComposerMode::Direct && !s.compare.picks.is_empty()
}

/// The comparison on screen, kept or not.
pub(super) fn on_screen(s: &State) -> Option<&Compare> {
    if !crate::pages::is(s, crate::pages::Page::Compare) {
        return None;
    }
    let id = s.compare.active_id.as_deref()?;
    s.compare.compares.iter().find(|cmp| cmp.compare_id == id)
}

/// The conversation behind a comparison that has none kept (App.tsx:9418-9422 opens it, then the comparison over it):
/// what is typed under the comparison stays with it.
pub(super) fn asked_conversation(cmp: &Compare) -> Option<&str> {
    cmp.slots.iter().find_map(|slot| slot.mission_ids.first()).map(String::as_str)
}

/// The comparison on screen that the message box asks (App.tsx:11066-11068 `asking`): every column gets the next message
/// until one is kept. Its models and its mode are its own, and fixed.
pub(super) fn asked(s: &State) -> Option<&Compare> {
    on_screen(s).filter(|cmp| cmp.kept.is_none())
}

/// How many of its columns started (App.tsx:11068 `columns`).
pub(super) fn asked_columns(cmp: &Compare) -> usize {
    cmp.slots.iter().filter(|slot| !slot.mission_ids.is_empty()).count()
}

/// The list of models to tick is open: Composer.tsx's route picker on fewer than two picks.
pub(super) fn checklist_open(s: &State) -> bool {
    pick_place(s) == Some(PickPlace::Checklist)
}

/// Where a picked model goes: into one column (Composer.tsx `slotPicker`), or on to the list being ticked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PickPlace {
    /// The column with this index; one past the last adds a column.
    Slot(usize),
    Checklist,
}

/// Which model picker is open over the message box while a comparison is set up.
pub(super) fn pick_place(s: &State) -> Option<PickPlace> {
    let slot = s.compare.model_menu.filter(|_| ticks_models(s))?;
    if s.compare.slot_picker {
        (!s.compare.picks.is_empty() && slot <= s.compare.picks.len() && slot < MAX_COMPARE_SLOTS).then_some(PickPlace::Slot(slot))
    } else {
        (s.compare.picks.len() < MIN_COMPARE_SLOTS).then_some(PickPlace::Checklist)
    }
}

/// The route chip opens the checklist and not the turn's own picker (Composer.tsx:2925 `compare`).
pub(super) fn ticks_models(s: &State) -> bool {
    s.compare.composer_mode != CompareComposerMode::Direct && !composer_running(s) && asked(s).is_none()
}

pub(super) fn toggle_checklist(s: &mut State) {
    let open = checklist_open(s);
    crate::thread_view::close_composer_menus(s);
    if !open {
        open_checklist(s);
    }
}

/// The list that picks the first models, wherever it is opened from.
pub(super) fn open_checklist(s: &mut State) {
    let next = s.compare.picks.len();
    open_picker(s, next, false);
}

fn open_picker(s: &mut State, at: usize, slot_picker: bool) {
    crate::thread_view::close_composer_menus(s);
    agent_accounts_card::reload(s);
    // RoutePicker.tsx:417–418: a new picker starts with no search and its folds closed.
    s.older_models_open = false;
    s.model_query = Default::default();
    // RoutePicker.tsx:421–430: the same picker, opened on its search.
    s.model_query.focused = true;
    crate::picker_limits::opened(s);
    s.compare.slot_picker = slot_picker;
    s.compare.model_menu = Some(at);
    read_catalog_if_needed(s);
}

/// App.tsx:4865 `compareChoiceRefusal`: why an agent cannot join this comparison.
fn choice_refusal(s: &State, runtime: &str, changes: bool) -> Option<String> {
    let through_cli = s.settings_panel.agents.as_ref()
        .and_then(|agents| agents.iter().find(|agent| agent.id == runtime)).is_none_or(|agent| agent.through_cli);
    if let Some(why) = compare_refusal_of(runtime, through_cli) {
        return Some(why.to_owned());
    }
    let mode = if changes { "accept-edits" } else { "ask" };
    if locust_core::mode_facts::runs_on(mode, runtime) || !changes && locust_core::compare::compare_needs_copy(runtime) {
        return None;
    }
    let why = locust_core::mode_facts::unavailable_reason(mode, runtime);
    Some(if changes {
        format!("{} So it cannot join a comparison that edits.", why.as_deref().unwrap_or("It cannot edit here."))
    } else {
        format!("{} A comparison answers read-only, so it cannot join one.", why.as_deref().unwrap_or("It cannot answer read-only here."))
    })
}

/// Why this model cannot be picked there (RoutePicker.tsx:526–531): its agent cannot join, or another column has it.
pub(super) fn pick_refusal(s: &State, place: PickPlace, pick: &ComparePick) -> Option<String> {
    choice_refusal(s, &pick.runtime, s.compare.changes).or_else(|| match place {
        PickPlace::Slot(slot) => s.compare.picks.iter().enumerate()
            .any(|(other, taken)| other != slot && same_pick(taken, pick))
            .then(|| "Already in this comparison.".to_owned()),
        PickPlace::Checklist => None,
    })
}

/// Whether the checklist has this model ticked; `None` where nothing is ticked.
pub(super) fn ticked(s: &State, place: PickPlace, pick: &ComparePick) -> Option<bool> {
    (place == PickPlace::Checklist).then(|| s.compare.picks.iter().any(|taken| same_pick(taken, pick)))
}

/// A picked model takes its column, or is added after the last (App.tsx:4908-4923 `onReplace`, `onToggle`). Ticked again
/// in the checklist it is taken off; two ticked are a comparison, and the list goes (Composer.tsx:1118-1124).
pub(super) fn choose_model(s: &mut State, place: PickPlace, pick: ComparePick) {
    if pick_refusal(s, place, &pick).is_some() {
        return;
    }
    let ticked = s.compare.picks.iter().position(|taken| same_pick(taken, &pick));
    match (place, ticked) {
        (PickPlace::Checklist, Some(at)) => { s.compare.picks.remove(at); }
        (PickPlace::Slot(slot), _) if slot < s.compare.picks.len() => s.compare.picks[slot] = pick,
        _ if s.compare.picks.len() < MAX_COMPARE_SLOTS => s.compare.picks.push(pick),
        _ => {}
    }
    if place == PickPlace::Checklist && s.compare.picks.len() < MIN_COMPARE_SLOTS {
        s.compare.model_menu = Some(s.compare.picks.len());
    } else {
        crate::thread_view::close_composer_menus(s);
    }
}

/// `.lc-picker__check` (RoutePicker.tsx:603; shell.css:14362-14378).
pub(super) fn pick_check(l: &crate::look::controls::Look, ticked: bool) -> El {
    let size = crate::look::type_::PICKER_FOLD_COUNT.size;
    let mut check = row().size(14.0, 14.0).shrink_weight(0.0).center().radius(crate::look::shape::COMPARE_PICK_CHECK)
        .border(1.0, l.c(if ticked { "text-primary" } else { "border-strong" })).a11y_hidden();
    if ticked {
        check = check.fill(l.c("text-primary"))
            .child(text("✓").font(rune::TextStyle { size, line_height: size, ..l.ty.body }).color(l.tick_ink()));
    }
    check
}

/// `.lc-picker__foot--compare` (shell.css:14380-14396): the sentence keeps 260 points or takes a line of its own.
fn compare_foot(l: &crate::look::controls::Look, said: &str, button: El) -> El {
    row().w_full().flex_wrap().center_y().gaps(6.0, l.t.px("space-4"))
        .child(col().w(260.0).grow(1.0).shrink().min_w(0.0)
            .child(text(said.to_owned()).font(crate::look::type_::BODY).color(l.c("text-muted")).wrap()))
        .child(button)
}

/// The foot of a picker that has one of its own: the checklist's, or the remove of a column that can go.
pub(super) fn picker_foot(s: &State, l: &crate::look::controls::Look, place: PickPlace) -> Option<El> {
    let slot = match place {
        PickPlace::Checklist => return Some(checklist_foot(s, l)),
        PickPlace::Slot(slot) => slot,
    };
    // RoutePicker.tsx:839-845, Composer.tsx:2823: only a column that is there, and only while two would be left.
    let drawn = s.compare.picks.get(slot).filter(|_| s.compare.picks.len() > MIN_COMPARE_SLOTS)?.clone();
    let remove = crate::look::controls::button(l, "Remove this model", crate::look::controls::Tone::Neutral, false)
        .key("compare-remove-model")
        .on_press(move |s: &mut State| {
            s.compare.picks.retain(|pick| !same_pick(pick, &drawn));
            crate::thread_view::close_composer_menus(s);
        });
    Some(compare_foot(l, "Compare two instead of three.", remove))
}

/// The checklist's foot (RoutePicker.tsx:827-838). It is up only while fewer than two are ticked, so Done waits.
fn checklist_foot(s: &State, l: &crate::look::controls::Look) -> El {
    let said = format!("Pick {}. {}", if s.compare.picks.is_empty() { "two or three models" } else { "one or two more" },
        if s.compare.changes { "Each works in its own copy of your folder." } else { "Each answers the same ask without changing files." });
    compare_foot(l, &said, crate::look::controls::primary_button(l, "Done", true).key("compare-pick-done"))
}

/// Composer.tsx:1122: a chip per model in the route chip's place. Not while a turn runs, nor under the list that picks
/// the first two.
pub(super) fn slots_shown(s: &State) -> bool {
    comparing(s) && !composer_running(s) && !checklist_open(s) && asked(s).is_none()
}

/// The models a comparison is set up from, the message box's own list first: what a chip shows, what its panel offers
/// and what is sent are all read from here.
fn catalogue(s: &State) -> Vec<engine::Models> {
    let target = composer_target(s).map(|target| target.teammate.id.as_str());
    let mut lists: Vec<_> = s.models.iter().collect();
    lists.sort_by(|(left, _), (right, _)| {
        (Some(left.as_str()) != target, left.as_str()).cmp(&(Some(right.as_str()) != target, right.as_str()))
    });
    // One entry an agent, with every model any of its lists names.
    let mut agents: Vec<engine::Models> = Vec::new();
    for listed in lists.into_iter().flat_map(|(_, models)| models) {
        match agents.iter_mut().find(|agent| agent.runtime == listed.runtime) {
            Some(agent) => for model in &listed.models {
                if !agent.models.iter().any(|known| known.id == model.id) {
                    agent.models.push(model.clone());
                }
            },
            None => agents.push(listed.clone()),
        }
    }
    agents
}

fn auto_consequence(s: &State) -> &'static str {
    if in_place_here(s) { AUTO_COMPARE_IN_PLACE } else { AUTO_COMPARE_CONSEQUENCE }
}

/// What the mode chip says while models are picked, and its hover (Composer.tsx:2647-2657): Auto only when Settings'
/// Auto is on, otherwise the columns run in Edit and the chip says so.
pub(super) fn comparison_mode_words(s: &State) -> Option<(&'static str, String)> {
    let asked = asked(s);
    if asked.is_none() && !comparing(s) {
        return None;
    }
    Some(if !asked.map_or(s.compare.changes, |cmp| cmp.changes) {
        ("Ask", ASK_COMPARE_CONSEQUENCE.to_owned())
    } else {
        (if s.settings_panel.settings.auto_mode { "Auto" } else { "Edit" }, format!("Auto: {}", auto_consequence(s)))
    })
}

/// "What the comparison does" (Composer.tsx:2544-2575), over the mode chip in the permission modes' place. Electron
/// greys Auto only on a refusal main has not given since 0.555 (main/index.ts:8486), so neither row is ever greyed.
pub(super) fn comparison_mode_menu(s: &State, l: &crate::look::controls::Look) -> El {
    let mut menu = crate::window_glass::frosted_surface(s, l.dark,
        crate::thread_view::menu_card(l, "comparison-mode-menu", crate::thread_view::MENU_W, "mode-chip"))
        .label("What the comparison does");
    for (edits, key, name, consequence) in [
        (false, "comparison-mode-ask", "Ask", ASK_COMPARE_CONSEQUENCE),
        (true, "comparison-mode-auto", "Auto", auto_consequence(s)),
    ] {
        let chosen = s.compare.changes == edits;
        menu = menu.child(crate::thread_view::menu_item(l, key, name, Some((consequence, l.c("text-muted"))), chosen, true)
            .role("menuitemradio").checked(chosen).focusable(true)
            .on_press(move |s: &mut State| choose_comparison_mode(s, edits)));
    }
    menu
}

/// Composer.tsx:2559-2564: choosing Auto here is switching Auto on, as in the permission modes' menu.
fn choose_comparison_mode(s: &mut State, edits: bool) {
    if edits {
        crate::thread_view::enable_auto_mode(s);
    }
    s.compare.changes = edits;
    s.mode_menu = false;
}

/// The digit of a row in that menu (Composer.tsx `menuRowFromDigit`), while it is the menu that is open.
pub(super) fn comparison_mode_digit(s: &mut State, nth: usize) -> bool {
    let Some(edits) = [false, true].get(nth).copied() else { return false };
    choose_comparison_mode(s, edits);
    true
}

pub(super) fn asking_label(s: &State) -> Option<String> {
    if let Some(cmp) = asked(s) {
        let setups = has_column_instructions(cmp);
        let names: Vec<String> = cmp.slots.iter().map(|slot| {
            if cmp.blind { blind_name(slot.slot, setups) } else { column_route_name(s, &slot.route) }
        }).collect();
        // App.tsx:11068 joins them itself.
        return Some(names.join(" vs "));
    }
    if s.compare.composer_mode == CompareComposerMode::Direct || s.compare.picks.is_empty() {
        return None;
    }
    if s.compare.composer_mode == CompareComposerMode::Blind {
        let names: Vec<String> = [CompareSlotId::A, CompareSlotId::B, CompareSlotId::C]
            .into_iter()
            .take(s.compare.picks.len())
            .map(|slot| locust_core::compare::blind_name(slot, false))
            .collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        Some(locust_core::compare::versus_label(&refs))
    } else {
        let names: Vec<_> = s.compare.picks.iter().map(|pick| picker_name(s, pick)).collect();
        let refs: Vec<_> = names.iter().map(String::as_str).collect();
        Some(locust_core::compare::versus_label(&refs))
    }
}

pub(super) fn composer_mode_chip(s: &State, l: &crate::look::controls::Look) -> El {
    let computer = crate::cloud_window::selected_agent(s);
    let cloud_on = s.cloud.on || s.cloud.codex.on;
    let background_on = crate::background_runs::chosen(s);
    let asked = asked(s);
    let computer = if asked.is_none() { computer } else { None };
    let (cloud_on, background_on) = (cloud_on && asked.is_none() && computer.is_none(),
        background_on && asked.is_none() && computer.is_none());
    let mode = asked.map_or(s.compare.composer_mode, |cmp| {
        if cmp.blind { CompareComposerMode::Blind } else { CompareComposerMode::Compare }
    });
    let label = if computer.is_some_and(|agent| agent.is_some()) { "Cloud computer" }
        else if computer.is_some() { "Cloud" }
        else if background_on { "Background" } else if cloud_on { "Cloud" } else { mode.label() };
    // Composer.tsx:504–514,2496: the chip titles the route's description.
    let help = if let Some(agent) = computer {
        agent.map_or(crate::cloud_window::COMPUTER_CLOUD_DESC, crate::cloud_window::agent_computer_desc)
    } else if background_on {
        crate::background_runs::DESCRIPTION
    } else if cloud_on {
        if s.cloud.on { CLAUDE_CLOUD_DESC } else { codex_cloud_desc(s) }
    } else {
        match mode {
            CompareComposerMode::Direct => "Chat with one model at a time",
            CompareComposerMode::Compare => "Two or three models of your choice, side by side",
            CompareComposerMode::Blind => "Compare with the names hidden until you keep one",
        }
    };
    // Composer.tsx `lc-control--chatmode`: the mode's glyph at 14 (a speech bubble for Direct), its name beside it only
    // when it is not Direct, and a chevron; named "Chat mode: ..." for a screen reader (Colin's look of 28 Nov, row 51).
    let glyph = if computer.is_some_and(|agent| agent.is_some()) {
        &crate::look::icons::SERVER
    } else if computer.is_some() {
        &crate::look::icons::CLOUD
    } else if background_on {
        &crate::look::icons::CLOCK
    } else if cloud_on {
        &crate::look::icons::CLOUD
    } else {
        match mode {
            CompareComposerMode::Direct => &crate::look::icons::MESSAGE,
            CompareComposerMode::Compare => &crate::look::icons::COLUMNS,
            CompareComposerMode::Blind => &crate::look::icons::EYE_OFF,
        }
    };
    let words = if computer.is_none() && !cloud_on && !background_on && mode == CompareComposerMode::Direct { "" } else { label };
    // Composer.tsx:2497 `disabled={running || asking !== undefined}`: the chat mode is not changed while a turn runs or
    // under a comparison on screen, and the chip keeps the muted ink (`.lc-control:disabled`, shell.css:9153-9156).
    let locked = composer_running(s) || asked.is_some();
    let hovered = s.chat_mode_chip_hover && !locked;
    let ink = crate::look::controls::composer_footer_ink(l, hovered);
    let lead = crate::look::controls::glyph(l, glyph, 14.0, Some(ink));
    let chip = crate::look::controls::composer_footer_chip(l, Some(lead), words, true, 6.0, hovered)
        .key("compare-mode-chip")
        .focusable(!locked)
        .expanded(s.compare.mode_menu)
        .on_hover_change(|s: &mut State, over, _| s.chat_mode_chip_hover = over)
        .role("button")
        .label(format!("Chat mode: {label}"))
        .help(help)
        .disabled(locked);
    if locked {
        return chip;
    }
    chip.on_press(|s: &mut State| {
        s.compare.mode_menu = !s.compare.mode_menu;
        s.mode_menu = false;
        s.reference_menu = false;
        agent_accounts_card::reload(s);
    })
}

pub(super) fn read_catalog_if_needed(s: &mut State) {
    if cfg!(test) || s.demo || s.model_job.is_pending() || s.models.values().any(|catalog| !catalog.is_empty()) {
        return;
    }
    let id = selected_conversation(s).map(|(teammate, _)| teammate.id.clone())
        .unwrap_or_else(|| LEDGER_TARGET.to_owned());
    request_models(s, id);
}

/// The Cloud choice when a Claude model is picked (Composer.tsx `CLAUDE_CLOUD_DESC`, 0.538).
const CLAUDE_CLOUD_DESC: &str = "Runs in Claude’s cloud; follow it on claude.ai, tell it more from here, bring it home when it is done";
/// The Cloud choice when a Codex model is picked (Composer.tsx `CHAT_MODES` `cloud`, 0.503).
const CODEX_CLOUD_DESC: &str = "Runs in Codex Cloud on this repository, on the model Codex Cloud chooses; bring the change home when it is done";
/// The same where the task is a chat, which goes to the model picked for it.
const CODEX_CLOUD_CHAT_DESC: &str = "Runs in Codex Cloud on this repository, with the model you picked; bring the change home when it is done";

fn codex_cloud_desc(s: &State) -> &'static str {
    if crate::cloud_tasks::can_be_a_chat(s) { CODEX_CLOUD_CHAT_DESC } else { CODEX_CLOUD_DESC }
}

/// Composer.tsx:2431–2486: the leading symbol and selected check frame a single column of words.
fn chat_mode_item(l: &crate::look::controls::Look, key: &str, title: &str, desc: &str,
                  icon: &'static rune::Icon, chosen: bool, disabled: bool) -> El {
    // shell.css:29,9144–9147,13402–13418,13424–13454; tokens.css:544–545,576,600.
    let tone = l.c("text-secondary");
    let words = col().grow(1.0).shrink().min_w(0.0).gap(2.0)
        .child(text(title.to_owned()).font(l.ty.control.lh(l.ty.control.size * crate::look::type_::LEADING))
            .color(l.c(if disabled { "text-muted" } else { "text-primary" })))
        .child(text(desc.to_owned()).font(l.ty.body.lh(l.ty.body.size * 1.4))
            .color(l.c("text-muted")).w_full().pretty_lines());
    let hover = rune::Curve::tween(crate::look::motion::CHAT_MODE_ITEM_HOVER_SECONDS, rune::Easing::EASE);
    row().key(key.to_owned()).w_full().items_start().gap(l.t.px("space-4")).py(10.0).px(12.0)
        .child(col().pt(2.0).child(crate::look::controls::glyph(l, icon, 15.0, Some(tone)).key(format!("{key}-glyph"))))
        .child(words)
        .children(chosen.then(|| crate::look::controls::glyph(l, &crate::look::icons::CHECK, 13.0, Some(tone))
            .key(format!("{key}-check"))))
        .hover(if disabled { rune::Color::TRANSPARENT } else { l.c("hover-surface-strong") }).hover_motion(hover, hover)
        .role("menuitemradio").label(title.to_owned()).checked(chosen).focusable(!disabled)
        .disabled(disabled)
}

fn managed_cloud_press(item: El, managed: Option<&str>, press: impl Fn(&mut State) + 'static) -> El {
    if let Some(why) = managed { item.help(why.to_owned()).description(why.to_owned()).hit() }
    else { item.on_press(press) }
}

pub(super) fn composer_mode_menu(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    use crate::look::icons::{CLOUD, COLUMNS, EYE_OFF, MESSAGE};
    if !s.compare.mode_menu {
        return None;
    }
    let computer = crate::cloud_window::selected_agent(s);
    let offered = crate::cloud_window::offered_agent(s);
    let managed = s.cloud_computer.switch.then(crate::cloud_window::policy_refusal).flatten();
    let cloud_on = s.cloud.on || s.cloud.codex.on;
    let background_on = crate::background_runs::chosen(s);
    // Composer.tsx:504–524,2430: the cloud rows follow the picked agent.
    let options = [
        (CompareComposerMode::Direct, "compare-mode-direct", "Direct", "Chat with one model at a time", &MESSAGE),
        (CompareComposerMode::Compare, "compare-mode-compare", "Compare", "Two or three models of your choice, side by side", &COLUMNS),
        (CompareComposerMode::Blind, "compare-mode-blind", "Blind", "Compare with the names hidden until you keep one", &EYE_OFF),
    ];
    let mut menu = crate::window_glass::frosted_surface(s, l.dark, crate::thread_view::menu_card(l, "compare-mode-menu", crate::thread_view::MENU_W, "compare-mode-chip"))
        .label("Direct or compare");
    // Composer.tsx:2429, organizationPolicy.tsx:7–9, shell.css:12872–12876.
    if managed.is_some() {
        menu = menu.child(text("Set by your organization").font(l.ty.body)
            .color(l.c("text-secondary")).pretty_lines());
    }
    let managed = managed.as_deref();
    for (mode, key, title, desc, icon) in options {
        let chosen = computer.is_none() && !cloud_on && !background_on && s.compare.composer_mode == mode;
        menu = menu.child(chat_mode_item(l, key, title, desc, icon, chosen, false).on_press(move |s: &mut State| {
            s.compare.composer_mode = mode;
            crate::cloud_window::unchoose(s);
            s.compare.mode_menu = false;
            crate::background_runs::choose(s, false);
            crate::claude_cloud_panel::choose(s, false);
            crate::cloud_tasks::choose(s, false);
            if mode == CompareComposerMode::Direct {
                s.compare.picks.clear();
                s.compare.changes = false;
                s.compare.model_menu = None;
            } else {
                ensure_default_picks(s);
                if s.compare.picks.is_empty() {
                    open_checklist(s);
                }
            }
        }));
    }
    // Cloud (Composer.tsx's fourth choice), while a Claude or Codex model is picked.
    if offered == Some(None) {
        // App.tsx:11000–11003: OpenCode's Cloud is the person's own computer.
        menu = menu.child(managed_cloud_press(chat_mode_item(l, "compare-mode-cloud", "Cloud",
            crate::cloud_window::COMPUTER_CLOUD_DESC, &CLOUD, computer == offered, managed.is_some()),
            managed, |s: &mut State| crate::cloud_window::choose(s, None)));
    } else if offered == Some(Some(locust_core::cloud_turns::CloudAgent::Claude))
        || (!s.cloud_computer.switch && crate::claude_cloud_panel::claude_picked(s))
    {
        menu = menu.child(managed_cloud_press(chat_mode_item(l, "compare-mode-cloud", "Cloud", CLAUDE_CLOUD_DESC,
            &CLOUD, computer.is_none() && s.cloud.on, managed.is_some()), managed, |s: &mut State| {
                if s.cloud_computer.switch && crate::cloud_window::policy_refusal().is_some() { return; }
                crate::cloud_window::unchoose(s);
                s.compare.composer_mode = CompareComposerMode::Direct;
                s.compare.mode_menu = false;
                s.compare.picks.clear();
                s.compare.changes = false;
                s.compare.model_menu = None;
                crate::background_runs::choose(s, false);
                crate::cloud_tasks::choose(s, false);
                crate::claude_cloud_panel::choose(s, true);
            }));
    } else if offered == Some(Some(locust_core::cloud_turns::CloudAgent::Codex))
        || (!s.cloud_computer.switch && crate::cloud_tasks::codex_picked(s))
    {
        let refusal = crate::cloud_tasks::menu_refusal(s);
        let desc = refusal.unwrap_or(codex_cloud_desc(s));
        let mut item = chat_mode_item(l, "compare-mode-cloud", "Cloud", desc, &CLOUD, computer.is_none() && s.cloud.codex.on, managed.is_some());
        if let Some(why) = refusal {
            item = item.help(why);
        }
        menu = menu.child(managed_cloud_press(item, managed, move |s: &mut State| {
            if s.cloud_computer.switch && crate::cloud_window::policy_refusal().is_some() { return; }
            s.compare.mode_menu = false;
            crate::cloud_window::unchoose(s);
            if let Some(why) = refusal {
                s.composer_note = Some(why.to_owned());
                return;
            }
            s.compare.composer_mode = CompareComposerMode::Direct;
            s.compare.picks.clear();
            s.compare.changes = false;
            s.compare.model_menu = None;
            crate::background_runs::choose(s, false);
            crate::claude_cloud_panel::choose(s, false);
            crate::cloud_tasks::choose(s, true);
        }));
    } else if composer_target(s).is_some_and(|target| {
        // App.tsx:10996–11040 always passes Cloud. OpenCode is the exception here:
        // Electron routes it to a Codespace which the Native composer cannot launch.
        crate::thread_view::route_on_the_chip(s, &target).0 != "opencode"
    }) {
        const REFUSAL: &str = "Cloud runs on Codex, Claude or OpenCode: pick one of their models first.";
        // Composer.tsx:2438,2458–2463,2483: aria-disabled in Electron still
        // takes a press to surface the reason, unlike a disabled HTML button.
        menu = menu.child(managed_cloud_press(chat_mode_item(l, "compare-mode-cloud", "Cloud", REFUSAL, &CLOUD,
            false, managed.is_some()).help(REFUSAL), managed, |s: &mut State| {
                s.compare.mode_menu = false;
                s.composer_note = Some(REFUSAL.to_owned());
            }));
    }
    // App.tsx:11012–11024 and Composer.tsx:512: beside the makers' Cloud, before Background.
    if let Some(Some(agent)) = offered {
        menu = menu.child(managed_cloud_press(chat_mode_item(l, "compare-mode-computer", "Cloud computer",
            crate::cloud_window::agent_computer_desc(agent), &crate::look::icons::SERVER, computer == offered,
            managed.is_some()), managed, move |s: &mut State| crate::cloud_window::choose(s, Some(agent))));
    }
    if crate::background_runs::offered(s) {
        menu = menu.child(chat_mode_item(l, "compare-mode-background", "Background",
            crate::background_runs::DESCRIPTION, &crate::look::icons::CLOCK, computer.is_none() && background_on, false)
            .on_press(|s: &mut State| {
                crate::cloud_window::unchoose(s);
                s.compare.composer_mode = CompareComposerMode::Direct;
                s.compare.mode_menu = false;
                s.compare.picks.clear();
                s.compare.changes = false;
                s.compare.model_menu = None;
                crate::claude_cloud_panel::choose(s, false);
                crate::cloud_tasks::choose(s, false);
                s.cloud.open = false;
                crate::background_runs::choose(s, true);
            }));
    }
    Some(menu)
}

#[cfg(test)]
#[path = "composer_chat_mode_audit_tests.rs"]
mod composer_chat_mode_audit_tests;

/// `.lc-compare-slots { gap: 8px }` (shell.css:6673).
const COMPARE_SLOTS_GAP: f32 = 8.0;

/// The hover ink of one control in the slots row; `hover::tip` takes the wrapper's own hover, so this is the chip's.
fn slot_hover(chip: El, key: &str) -> El {
    let own = key.to_owned();
    chip.on_hover_change(move |s: &mut State, over, _| {
        if over {
            s.compare.hovered_slot = Some(own.clone());
        } else if s.compare.hovered_slot.as_ref() == Some(&own) {
            s.compare.hovered_slot = None;
        }
    })
}

/// A chip per model being compared, in the route chip's place (Composer.tsx:2790-2915, `.lc-compare-slots`).
pub(super) fn composer_slots(s: &State, l: &crate::look::controls::Look, narrow: bool) -> Option<El> {
    if !slots_shown(s) {
        return None;
    }
    let models = catalogue(s);
    let hovered = |key: &str| s.compare.hovered_slot.as_deref() == Some(key);
    let mut slots = row().key("compare-slots").center_y().min_w(0.0).shrink().gap(COMPARE_SLOTS_GAP);
    for (idx, pick) in s.compare.picks.iter().enumerate() {
        let name = picker_name(s, pick);
        let letter = slot_letter(idx);
        let effort = effort_aria_label(idx, pick, &models).zip(slot_effort(pick, &models));
        let key = format!("compare-pick-{idx}");
        let ink = crate::look::controls::composer_footer_ink(l, hovered(&key));
        let chip = crate::look::controls::composer_slot_chip(l, crate::look::controls::agent_mark(l, &pick.runtime, 13.0, ink),
            &name, effort.is_some(), narrow, hovered(&key))
            .key(key.clone())
            .label(format!("Model {letter}: {name}"))
            .focusable(true)
            .expanded(pick_place(s) == Some(PickPlace::Slot(idx)))
            .on_press(move |s: &mut State| toggle_slot_picker(s, idx))
            .on_key(move |s: &mut State, event, _| {
                if event.key != rune::Key::Enter || event.mods != rune::Mods::default() { return false; }
                toggle_slot_picker(s, idx); true
            });
        let said = format!("{} / {name}", runtime_display_name(&pick.runtime));
        let chip = crate::hover::tip(s, l, &format!("{key}-tip"), &said,
            row().min_w(0.0).shrink().child(slot_hover(chip, &key))).min_w(0.0).shrink();
        // `.lc-slotgroup` (shell.css:6701): the effort is joined to the model it belongs to.
        let mut group = row().key(format!("compare-slot-{idx}")).center_y().min_w(0.0).shrink().child(chip);
        if let Some((eff_label, SlotEffort { levels, level })) = effort {
            let (base, fast) = locust_core::effort_levels::split_effort(&level);
            let filled = locust_core::effort_levels::meter_bars(&locust_core::effort_levels::effort_scale(&levels).bases, base);
            let key = format!("compare-effort-{idx}");
            let chip = crate::look::controls::composer_effort_chip(l, filled, fast, hovered(&key))
                .key(key.clone())
                .label(eff_label)
                .focusable(true)
                .expanded(s.compare.effort_menu == Some(idx))
                .on_press(move |s: &mut State| toggle_slot_effort(s, idx))
            .on_key(move |s: &mut State, event, _| {
                if event.key != rune::Key::Enter || event.mods != rune::Mods::default() { return false; }
                toggle_slot_effort(s, idx); true
            });
            group = group.child(crate::hover::tip(s, l, &format!("{key}-tip"), &format!("How hard {name} thinks"),
                row().child(slot_hover(chip, &key))));
        }
        slots = slots.child(group);
    }
    let picked = s.compare.picks.len();
    if picked < MAX_COMPARE_SLOTS {
        // Composer.tsx:2911-2923: the one after those picked.
        let said = format!("Add a {} model", if picked == 1 { "second" } else { "third" });
        let key = "compare-add-model";
        let plus = crate::look::controls::glyph(l, &crate::look::icons::PLUS, 13.0,
            Some(crate::look::controls::composer_footer_ink(l, hovered(key))));
        let chip = crate::look::controls::composer_footer_chip(l, Some(plus), "", false, 6.0, hovered(key))
            .key(key)
            .label(said.clone())
            .focusable(true)
            .expanded(pick_place(s) == Some(PickPlace::Slot(picked)))
            .on_press(move |s: &mut State| toggle_slot_picker(s, picked))
            .on_key(move |s: &mut State, event, _| {
                if event.key != rune::Key::Enter || event.mods != rune::Mods::default() { return false; }
                toggle_slot_picker(s, picked); true
            });
        slots = slots.child(crate::hover::tip(s, l, "compare-add-model-tip", &said, row().child(slot_hover(chip, key))));
    }
    Some(slots)
}

fn slot_letter(index: usize) -> &'static str {
    ["A", "B", "C"].get(index).copied().unwrap_or("A")
}

/// Composer.tsx:2851-2854: a chip opens the picker for its own model, and a second press puts it away.
fn toggle_slot_picker(s: &mut State, slot: usize) {
    if pick_place(s) == Some(PickPlace::Slot(slot)) {
        crate::thread_view::close_composer_menus(s);
    } else {
        open_picker(s, slot, true);
    }
}

/// One of Compare's own menus over the message box is open.
pub(super) fn compare_menu_open(s: &State) -> bool {
    pick_place(s).is_some() || s.compare.effort_menu.is_some() || s.compare.mode_menu
}

/// Composer.tsx:2869-2872: the effort of one model, and a second press puts it away.
pub(super) fn toggle_slot_effort(s: &mut State, slot: usize) {
    let open = s.compare.effort_menu == Some(slot);
    crate::thread_view::close_composer_menus(s);
    s.compare.effort_menu = (!open).then_some(slot);
}

/// The effort chord while models are being picked (Composer.tsx:1140-1144): opens, never closes.
pub(super) fn open_first_effort(s: &mut State) {
    crate::thread_view::close_composer_menus(s);
    s.compare.effort_menu = Some(0);
}

/// The model chord (Composer.tsx:1145-1152): the first column's picker, or the list that picks the first two.
pub(super) fn open_first_picker(s: &mut State) {
    if slots_shown(s) {
        open_picker(s, 0, true);
    } else {
        open_checklist(s);
    }
}

/// The width of `.lc-effortpanel` (shell.css:18299).
const EFFORT_MENU_W: f32 = 244.0;

/// The effort of the model whose meter was pressed, over that model's chip (Composer.tsx:2884-2905): the slider the
/// model picker ends with, with its Fast variant and its footer where they apply.
pub(super) fn comparison_effort_menu(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    let idx = s.compare.effort_menu.filter(|_| slots_shown(s))?;
    let drawn = s.compare.picks.get(idx)?.clone();
    let SlotEffort { levels, level } = slot_effort(&drawn, &catalogue(s))?;
    let runtime = drawn.runtime.clone();
    // The level is the drawn model's: another put in its place since is not given it.
    let choose: crate::effort_slider::PickLevel = std::rc::Rc::new(move |s: &mut State, level: String| {
        if let Some(pick) = s.compare.picks.get_mut(idx).filter(|pick| same_pick(pick, &drawn)) {
            pick.effort = Some(level);
        }
    });
    let panel = crate::effort_slider::standalone_effort_panel(s, l, &levels, Some(level.as_str()), &runtime, choose);
    let chip = format!("compare-slot-{idx}");
    Some(crate::window_glass::frosted_surface(s, l.dark,
        crate::thread_view::menu_card_overflow_visible(l, "compare-effort-menu", EFFORT_MENU_W, &chip))
        .role("group").label(format!("Reasoning effort for model {}", slot_letter(idx)))
        .padding(l.t.px("space-5"))
        .anchored(chip, rune::Side::Top, rune::Align::End, l.t.px("space-4"))
        .child(panel))
}

/// The model picker over the message box while a comparison is set up: the message box's own, for one column or for the
/// list of models to tick (Composer.tsx:2800-2826, 2925-2966).
pub(super) fn composer_picks_row(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    let place = pick_place(s)?;
    let agents = catalogue(s);
    // The column's own model is the one in use; for one not picked yet, the message box's route is.
    let slot = match place {
        PickPlace::Slot(slot) => s.compare.picks.get(slot),
        PickPlace::Checklist => None,
    };
    let (runtime, model, account) = match slot {
        Some(pick) => (Some(pick.runtime.clone()), pick.model.clone(), pick.account.clone()),
        None => crate::group_settings_dialog::current_composer_route(s)
            .map_or_else(Default::default, |route| (Some(route.runtime), route.model, route.account)),
    };
    // A Cursor route on one of a family's levels is on that family's row.
    let model = agents.iter().filter(|agent| Some(&agent.runtime) == runtime.as_ref())
        .find_map(|agent| catalog_model(agent, &model)).map_or(model.clone(), |entry| entry.id.clone());
    let route = locust_core::engine::Teammate {
        id: String::new(), name: String::new(), role: String::new(), runtime, model: Some(model.clone()), account,
        busy: false, runs_in: String::new(), folder: None,
    };
    Some(crate::thread_view::model_picker_for(s, l, "", &route, None, &model, None, &agents,
        crate::thread_view::PickerFor::Compare(place)))
}

// ---- Main CompareView -----------------------------------------------------------------------------------------------

/// `.lc-compare__judgebadge` (shell.css): 11 on 16 in the interface face.
pub(super) fn judge_badge_style(l: &crate::look::controls::Look) -> rune::TextStyle {
    rune::TextStyle { size: crate::look::type_::COMPARE_JUDGE_BADGE_PX, line_height: 16.0, ..l.ty.body }
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let Some(active_id) = s.compare.active_id.as_deref() else {
        return col().grow(1.0).h_full();
    };
    let Some(cmp) = s.compare.compares.iter().find(|c| c.compare_id == active_id) else {
        return col().grow(1.0).h_full();
    };

    let veiled = cmp.blind && cmp.kept.is_none();
    let setups = has_column_instructions(cmp);
    let kept_slot = cmp.kept.as_ref().map(|k| k.slot);

    let mut col_names: Vec<String> = Vec::new();
    let mut col_answers: Vec<String> = Vec::new();
    let mut col_spans: Vec<Option<String>> = Vec::new();
    let mut col_costs: Vec<Option<String>> = Vec::new();
    let mut col_checks: Vec<Option<ColumnCheck>> = Vec::new();
    let mut col_running: Vec<bool> = Vec::new();
    let mut col_failed: Vec<bool> = Vec::new();
    let mut col_interrupted: Vec<bool> = Vec::new();
    let mut col_keepable: Vec<bool> = Vec::new();
    let mut col_pages: Vec<Vec<String>> = Vec::new();

    for slot in &cmp.slots {
        let name = if veiled {
            blind_name(slot.slot, setups)
        } else if setups {
            compare_route_name(&slot.route)
        } else {
            column_route_name(s, &slot.route)
        };
        let newest = slot.mission_ids.last().and_then(|id| s.compare.snapshots.get(id));
        let running = newest.is_some_and(|snap| snap.running);
        let failed = newest.is_some_and(|snap| snap.failed);
        let interrupted = newest.is_some_and(|snap| snap.interrupted);
        let ans = newest.map(compare_turn_answer).unwrap_or_default();
        let span = newest.and_then(format_span);
        let cost = if veiled { None } else { newest.and_then(format_cost) };
        let check = newest.and_then(|snap| snapshot_check(snap, &s.running_checks));
        let keepable = !running && !failed && !interrupted && !ans.is_empty();
        let pages = newest.filter(|snap| !snap.running).map(column_html_pages).unwrap_or_default();

        col_names.push(name);
        col_answers.push(ans);
        col_spans.push(span);
        col_costs.push(cost);
        col_checks.push(check);
        col_running.push(running);
        col_failed.push(failed);
        col_interrupted.push(interrupted);
        col_keepable.push(keepable);
        col_pages.push(pages);
    }

    // Judge evaluation
    let judge_view = cmp.judge.as_ref().map(|j| {
        let first_id = j.mission_ids.last();
        let first_snap = first_id.and_then(|id| s.compare.snapshots.get(id));
        let mut all_snaps: Vec<(&CompareRoute, Option<&ledger::Snapshot>)> = vec![(&j.route, first_snap)];
        for m in &j.panel {
            all_snaps.push((&m.route, s.compare.snapshots.get(&m.mission_id)));
        }
        let any_running = all_snaps.iter().any(|(_, snap)| snap.is_some_and(|sn| sn.running));
        let first_text = first_snap.map(snapshot_final_text).unwrap_or_default();
        // CompareView.tsx:506–509: say no answer only for a known empty
        // terminal judge, never while its ledger is still unknown.
        let empty_finished = first_snap.is_some_and(|sn| !sn.running && !sn.failed && !sn.interrupted
            && sn.items.iter().all(|item| matches!(item, ledger::Item::User(_) | ledger::Item::Trace(_))));
        let slot_ids: Vec<CompareSlotId> = cmp.slots.iter().map(|c| c.slot).collect();
        let slot_strs: Vec<&str> = slot_ids.iter().map(|s| s.as_str()).collect();
        let points = criteria_lines(j.criteria.as_deref());
        let weights = criteria_weights(j.criteria.as_deref());

        let (scorecard, pick, panel_names, silent_names) = if j.panel.is_empty() {
            let card = weighted(parse_scorecard(&first_text, &slot_strs, &points), &weights);
            let p = judge_pick_of(&first_text, &slot_ids);
            (card, p, Vec::new(), Vec::new())
        } else {
            let mut cards: Vec<Option<Scorecard>> = Vec::new();
            let mut picks: Vec<Option<CompareSlotId>> = Vec::new();
            let mut answered = 0usize;
            let mut p_names = Vec::new();
            let mut s_names = Vec::new();
            for (r, snap_opt) in &all_snaps {
                let r_name = r.label.clone().unwrap_or_else(|| r.model.clone());
                p_names.push(r_name.clone());
                if let Some(snap) = snap_opt
                    && !snap.running
                {
                    let txt = snapshot_final_text(snap);
                    if txt.is_empty() {
                        s_names.push(r_name);
                        cards.push(None);
                        picks.push(None);
                    } else {
                        answered += 1;
                        cards.push(parse_scorecard(&txt, &slot_strs, &points));
                        picks.push(judge_pick_of(&txt, &slot_ids));
                    }
                } else {
                    cards.push(None);
                    picks.push(None);
                }
            }
            let card_refs: Vec<Option<&Scorecard>> = cards.iter().map(|c| c.as_ref()).collect();
            let voted = weighted(panel_vote(&card_refs), &weights);
            let p = panel_pick(&picks, answered);
            (voted, p, p_names, s_names)
        };

        let judge_title = if j.panel.is_empty() {
            let name = j.route.label.clone().unwrap_or_else(|| j.route.model.clone());
            format!(
                "THE JUDGE'S VIEW · {name}{}",
                if any_running { " · reading" } else { "" }
            )
        } else {
            let names = joined_names(&panel_names);
            format!(
                "THE JUDGES' VIEW · {names}{}",
                if any_running { " · reading" } else { "" }
            )
        };
        let prose = without_scorecard(&first_text);
        let words_of = j.route.label.clone().unwrap_or_else(|| j.route.model.clone());
        (judge_title, any_running, scorecard, pick, prose, j.panel.is_empty(), panel_names, silent_names, words_of, empty_finished)
    });

    // Top bar sentence
    let bar_sentence = if let Some(ks) = kept_slot {
        let kept_idx = cmp.slots.iter().position(|c| c.slot == ks).unwrap_or(0);
        let kept_name = &col_names[kept_idx];
        let ran_in = cmp.slots.get(kept_idx).and_then(|c| c.route.mode.as_deref());
        kept_sentence(Some(kept_name), conversation_mode(s, cmp).as_deref(), ran_in)
    } else {
        let names = joined_names(&col_names);
        let hidden = if veiled {
            ", names hidden until you keep one"
        } else {
            ""
        };
        let mode_sentence = if !cmp.changes {
            "They answer without changing files."
        } else if cmp.changes_in == Some(ChangesIn::Folder) {
            "This folder is too big to give each its own copy, so they all work in your folder itself."
        } else if cmp.slots.iter().any(|slot| slot.route.mode.as_deref() == Some("auto")) {
            // Said, not promised (CompareView 0.555): Auto runs with the whole disk, and a model told to can write
            // outside its copy.
            "Each changes its own copy of your project; only the one you keep comes into your folder. On Auto, a model can still change files outside its copy if it is asked to."
        } else {
            "Each changes its own copy of your project; only the one you keep comes into your folder."
        };
        let lead = if cmp.rerun_of.is_none() { "Comparing" } else { "A run of your benchmark, comparing" };
        format!("{lead} {names}{hidden}. {mode_sentence}")
    };

    let mut root_col = col().grow(1.0).h_full().fill(p.bg);

    // Top bar
    // `.lc-compare__bar` (shell.css): 10 by space-6, space-4 apart, the description size in muted, a hairline under it.
    let mut bar = row()
        .key("compare-bar")
        .w_full()
        .px(l.t.px("space-6"))
        .py(10.0)
        .gap(l.t.px("space-4"))
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(text(bar_sentence).key("compare-bar-said").font(type_::BODY).color(l.c("text-muted")).grow(1.0).wrap());
    if let Some(prob) = &s.compare.problem {
        bar = bar.child(text(prob.clone()).key("compare-problem").font(l.ty.body).color(l.c("amber-text")));
        if prob.lines().any(unknown_comparison){
            let id=cmp.compare_id.clone();let busy=file_work_busy(s);
            let mut button=crate::look::controls::button(&l,"I checked — reopen",crate::look::controls::Tone::Neutral,busy)
                .key("compare-reopen-unknown").help("The earlier ask may already have been sent. Check its conversations before reopening.");
            if !busy{button=button.on_press(move|s:&mut State|acknowledge_unknown_compare(s,&id));}
            bar=bar.child(button);
        }
    }
    // A way back only from a benchmark's run (to it) or once one is kept (App.tsx:9880-9883): before keeping there is
    // none, the comparison being where the conversation stands.
    let back = match (&cmp.rerun_of, &cmp.kept) {
        (Some(origin), _) => Some(("Back to the benchmark", Some(origin.clone()))),
        (None, Some(_)) => Some(("Back to the conversation", None)),
        (None, None) => None,
    };
    if let Some((words, origin)) = back {
        bar = bar.child(
            crate::look::controls::button(&l, words, crate::look::controls::Tone::Neutral, false)
                .key("compare-back")
                .on_press_tx(move |s: &mut State, tx| {
                    if origin.is_none() {
                        crate::pages::show(s, crate::pages::Page::Conversation);
                    }
                    s.compare.active_id = origin.clone();
                    if origin.is_some() {
                        // App.tsx:9880–9883, CompareBenchmark.tsx:61–66: land on the origin's section, once.
                        tx.scroll_key_to("compare-benchmark", 0.0);
                    }
                }),
        );
    }
    root_col = root_col.child(bar);

    if locust_core::tune::is_kept_tune(cmp) {
        root_col = root_col.child(render_kept_tune_strip(s, cmp, p, &l));
    }

    // CSS grid minmax(300px, 1fr) or one flex track with the other heads railed to 168px.
    // The feet use exactly those tracks and follow the horizontal scrollbar in the same frame.
    let focused = s.compare.focused.as_ref().filter(|(id, slot)|
        id == active_id && cmp.slots.iter().any(|column| column.slot == *slot)).map(|(_, slot)| *slot);
    let grid_padding = l.t.px("space-5");
    let rails = if focused.is_some() { cmp.slots.len().saturating_sub(1) } else { 0 };
    let wide_columns = cmp.slots.len().saturating_sub(rails).max(1) as f32;
    let available = s.compare.scroll.port[2] - COMPARE_GUTTER - 2.0 * grid_padding - rails as f32 * COLUMN_RAIL;
    let main_width = (available / wide_columns).max(COLUMN_MIN);
    // The pane's width is known only once it has been laid out. Before that the columns stand at their least width,
    // with the names run into their states: that one frame is not shown, and they take their own width at once.
    let shown = if s.compare.scroll.port[2] > 0.0 { 1.0 } else { 0.0 };
    let grid_width = rails as f32 * COLUMN_RAIL + wide_columns * main_width;
    let outer_width = grid_width + 2.0 * grid_padding;
    let prompts = compare_questions(cmp, &s.compare.snapshots);
    let newest_index = prompts.len() - 1;
    let mut scroll_body = col().w(outer_width).pb(l.t.px("space-6"));
    let mut headings = row().key("compare-heads").w_full().px(grid_padding).items_stretch();
    let mut cols_row = row().key("compare-columns").w_full().px(grid_padding).items_stretch();
    let mut feet = row().key("compare-feet-tracks").w(outer_width).px(grid_padding).py(10.0)
        .items_stretch().live_offset(&s.compare.scroll.feet_shift);
    for (idx, slot) in cmp.slots.iter().enumerate() {
        let name = &col_names[idx];
        let ans = &col_answers[idx];
        let running = col_running[idx];
        let failed = col_failed[idx];
        let interrupted = col_interrupted[idx];
        let keepable = col_keepable[idx];
        let pages = &col_pages[idx];
        let span = col_spans[idx].as_deref();
        let cost = col_costs[idx].as_deref();
        let check = col_checks[idx].as_ref();
        let is_kept = kept_slot == Some(slot.slot);
        let railed = focused.is_some_and(|one| one != slot.slot);
        let column_width = if railed { COLUMN_RAIL } else { main_width };
        let left_rule = if idx == 0 { 0.0 } else { 1.0 };
        let column_edge = l.c("border-card");
        let is_pick = judge_view.as_ref().and_then(|jv| jv.3) == Some(slot.slot);

        let layout = &s.compare.scroll.columns[idx];
        let letter = slot.slot.as_str();
        let answer_label = format!("{name}'s answer");
        let name_hover = if veiled { name.clone() } else { format!("{name} · {}", runtime_display_name(&slot.route.runtime)) };
        let name_text = text(name.clone())
            .key(format!("compare-name-text-{letter}"))
            .font(rune::TextStyle::new(crate::look::type_::COMPARE_COLUMN_NAME_PX, 600.0))
            .description(name_hover.clone())
            .color(p.text)
            .truncate();
        let hover_key = format!("compare-name-{letter}");
        let mut tooltip = Vec::new();
        let anchor = rune_kit::Tooltip::new(&hover_key)
            .trigger(name_text)
            .text(&l.k, name_hover)
            .open(s.hover.is_open(&hover_key))
            .build(&l.k, &mut tooltip);
        // Keep the hover target in place when its tooltip opens inside the scrolling header.
        let name = row().shrink().min_w(0.0)
            .hover_delays(crate::hover::HOVER_DELAY, Duration::ZERO)
            .on_hover_change(move |s: &mut State, over, _| s.hover.set(&hover_key, over))
            .child(anchor.shrink())
            .children(tooltip);
        // `.lc-compare__head` (shell.css): space-3 apart, a card-coloured rule under it, lime under the kept one; its
        // 13px runtime mark first (CompareView.tsx:360-362).
        let mark = (!veiled)
            .then(|| crate::look::controls::runtime_mark(&l, &slot.route.runtime, 13.0, l.c("text-primary"), None, false))
            .flatten()
            .map(|m| m.key(format!("compare-mark-{letter}")));
        let mut head = crate::window_glass::kept_over_the_scroll(s, &l, row())
            .key(format!("compare-head-{letter}"))
            .w(column_width).shrink_weight(0.0)
            .h(COLUMN_HEAD_HEIGHT)
            .live_offset(&layout.head_shift)
            .gap(l.t.px("space-3"))
            .center_y()
            .px(grid_padding).pl(grid_padding + left_rule)
            .pt(12.0).pb(10.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], l.c(if is_kept { "lime-border" } else { "border-card" }))
            .children((left_rule > 0.0).then(|| el().pin(Some(0.0), Some(0.0), None, Some(0.0)).w(left_rule).fill(column_edge)))
            .children(mark)
            .child(name);
        if railed {
            let title = format!("{}: {}. Focus on it.", col_names[idx], compare_cell_state(slot, running, failed, interrupted, ans));
            let id = cmp.compare_id.clone();
            let slot_id = slot.slot;
            let mut rail = crate::window_glass::kept_over_the_scroll(s, &l, row()).key(format!("compare-rail-{letter}")).role("button").label(col_names[idx].clone())
                .help(title).focusable(true).w(column_width).shrink_weight(0.0)
                .h(COLUMN_HEAD_HEIGHT).live_offset(&layout.head_shift).px(grid_padding).pl(grid_padding + left_rule).pt(12.0).pb(10.0)
                .gap(l.t.px("space-3")).center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], l.c(if is_kept { "lime-border" } else { "border-card" }))
                .children((left_rule > 0.0).then(|| el().pin(Some(0.0), Some(0.0), None, Some(0.0)).w(left_rule).fill(column_edge)));
            if !veiled {
                rail = rail.children(crate::look::controls::runtime_mark(&l, &slot.route.runtime, 13.0, l.c("text-primary"), None, false));
            }
            head = rail.child(
                text(col_names[idx].clone())
                    .font(rune::TextStyle { weight: 500.0, size: type_::COMPARE_COLUMN_NAME_PX, ..l.ty.body })
                    .grow(1.0).truncate().color(l.c("text-muted")),
            ).children(running.then(|| crate::working_spark::working_spark(&l, format!("compare-state-{letter}-spark"))))
                .on_press(move |s: &mut State| focus_column(s, &id, slot_id));
        }
        if !railed && is_pick {
            // `.lc-compare__judgebadge` (shell.css): a pill, 1 by 7, the control edge, 11 on 16 in muted.
            let (badge_label, badge_title) = if judge_view.as_ref().is_some_and(|jv| !jv.5) {
                ("Judges' pick", "Most of the judges would keep this answer. Their view, not a decision.")
            } else {
                ("Judge's pick", "The judge would keep this answer. Its view, not a decision.")
            };
            head = head.child(
                row()
                    .key(format!("compare-judgebadge-{letter}"))
                    .help(badge_title)
                    .px(7.0)
                    .py(1.0)
                    .radius(crate::look::shape::COMPARE_VIEW_COMPARE_JUDGEBADGE)
                    .border(1.0, l.c("border-control"))
                    .border_layout()
                    .child(text(badge_label).font(judge_badge_style(&l)).color(l.c("text-muted"))),
            );
        }
        // shell.css:14972–14984: the query measures the sticky head's inner content.
        if !railed && !veiled && column_width - 2.0 * grid_padding - left_rule > 380.0 {
            // `.lc-compare__runtime`: the mono caption, muted, cut short before the name is.
            head = head.child(
                text(runtime_display_name(&slot.route.runtime))
                    .key(format!("compare-runtime-{letter}"))
                    .font(l.ty.mono)
                    .color(l.c("text-muted"))
                    .shrink()
                    .min_w(0.0)
                    .truncate(),
            );
        }
        let state_word = compare_cell_state(slot, running, failed, interrupted, ans);
        if !railed {
        // CompareView.tsx `{column.running && <WorkingSpark />}{column.state}`, in `.lc-compare__state`: a pill, 1 by 8,
        // the card edge, the mono caption in muted, 6 apart.
        // .lc-compare__state's auto margin (shell.css:14986–14998) leaves the runtime beside the name.
        head = head.child(el().grow(1.0)).child(
            row()
                .key(format!("compare-state-{letter}"))
                .gap(6.0)
                .center_y()
                .px(8.0)
                .py(1.0)
                .radius(crate::look::shape::COMPARE_VIEW_COMPARE_STATE)
                .border(1.0, l.c("border-card"))
                .border_layout()
                .children(running.then(|| crate::working_spark::working_spark(&l, format!("compare-state-{letter}-spark"))))
                .child(text(state_word).font(l.ty.mono).color(l.c("text-muted"))),
        );
        // The Copy tool (CompareView.tsx:378-388; `.lc-compare__tool`, shell.css): 24 square, radius 6, a 14px glyph in
        // muted, the hover surface; dimmed to 0.4 with nothing to copy.
        let copied_now = s.compare.copied.as_ref().is_some_and(|(id, c, at)| *id == cmp.compare_id && *c == slot.slot && at.elapsed() < crate::look::motion::COMPARE_COPY_RECEIPT_HOLD);
        let nothing = ans.is_empty();
        let mut copy_tool = row()
            .key(format!("compare-copy-{letter}"))
            .role("button")
            .label(format!("Copy {}'s answer", col_names[idx]))
            .help(if nothing { "No answer to copy yet." } else if copied_now { "Copied." } else { "Copy its answer." })
            .w(24.0)
            .h(24.0)
            .center()
            .radius(crate::look::shape::COMPARE_VIEW_COPY_ANSWER_BUTTON)
            .disabled(nothing)
            .child(crate::look::controls::glyph(
                &l,
                if copied_now { &crate::look::icons::CHECK } else { &crate::look::icons::COPY },
                14.0,
                Some(l.c("text-muted")),
            ));
        if nothing {
            copy_tool = copy_tool.opacity(0.4);
        } else {
            let answer = ans.clone();
            let slot_id = slot.slot;
            let compare_id = cmp.compare_id.clone();
            copy_tool = copy_tool.focusable(true).hover(l.c("hover-surface")).on_press_tx(move |s: &mut State, tx: &mut Tx| {
                tx.copy(answer.clone());
                s.compare.copied = Some((compare_id.clone(), slot_id, std::time::Instant::now()));
                tx.wake_after(crate::look::motion::COMPARE_COPY_RECEIPT_HOLD);
            });
        }
        head = head.child(copy_tool);
        if cmp.slots.len() > 1 {
            head = head.child(column_focus_tool(&l, cmp, slot.slot, &col_names[idx], focused == Some(slot.slot)));
        }
        }

        let cell = col()
            .key(format!("compare-col-{letter}"))
            .role("group")
            .label(answer_label)
            .w(column_width)
            .shrink_weight(0.0)
            .px(grid_padding).pl(grid_padding + left_rule)
            .pb(l.t.px("space-4"))
            .border_sides([0.0, 0.0, 0.0, left_rule], column_edge)
            .on_layout_tx(move |s: &mut State, rect, tx| {
                let scroll = &mut s.compare.scroll;
                scroll.columns[idx].foot_y = rect[1] + rect[3] + COLUMN_GAP;
                scroll.columns[idx].place(scroll.port);
                crate::page_card_ui::place(s);
                tx.live_only();
            });
        let mut body = col()
            .key(format!("compare-body-{letter}"))
            .w_full()
            .gap(COLUMN_GAP)
            .live_offset(&layout.body_shift)
            .on_layout_tx(move |s: &mut State, rect, tx| {
                let scroll = &mut s.compare.scroll;
                scroll.columns[idx].body = rect;
                scroll.columns[idx].place(scroll.port);
                crate::page_card_ui::place(s);
                tx.live_only();
            })
            .children((!railed).then(|| column_answer(s, p, cmp, slot, newest_index, format!("compare-said-{letter}"), &col_names[idx], kept_page_name(cmp, &col_names))));

        // What your check said in its copy after that turn (0.810): its judges read the same.
        if let Some(chk) = check
            && !running && slot.mission_ids.len() == prompts.len()
        {
            body = body.child(column_check_card(slot.slot, chk, p, s));
        }

        for page in pages.iter().filter(|_| !crate::page_card_ui::comparison_here(s) && slot.mission_ids.len() == prompts.len()) {
            let slot_id = slot.slot;
            let req = page.clone();
            let short = page.rsplit(['/', '\\']).next().unwrap_or(page.as_str()).to_owned();
            body = body.child(
                crate::look::controls::button(
                    &l,
                    &format!("Preview {short}"),
                    crate::look::controls::Tone::Neutral,
                    false,
                )
                .key(format!("compare-preview-{}-{short}", slot.slot.as_str()))
                .on_press(move |s: &mut State| preview_column_page(s, slot_id, &req)),
            );
        }

        // Footer with line changes, span, cost (hidden when veiled), and Keep / Try again buttons
        let mut parts: Vec<String> = Vec::new();
        if cmp.changes && cmp.changes_in != Some(ChangesIn::Folder)
            && let Some(line) = s.compare.changes_lines.get(&(cmp.compare_id.clone(), slot.slot))
        {
            parts.push(line.clone());
        }
        if let Some(sp) = span {
            parts.push(sp.to_owned());
        }
        if let Some(cs) = cost {
            parts.push(cs.to_owned());
        }

        let count = parts.len();
        let numbers = row().grow(1.0).min_w(0.0).gap(l.t.px("space-3")).flex_wrap().children(parts.into_iter().enumerate().map(|(index, number)| {
            let separator = if index + 1 < count { "\u{a0}·" } else { "" };
            text(format!("{number}{separator}"))
                .key(format!("compare-number-{letter}-{index}"))
                .font(l.ty.mono.lh(l.ty.mono.size * 1.5))
                .color(l.c("text-muted"))
        }));
        let mut foot = row()
            .key(format!("compare-foot-{letter}"))
            .w(column_width)
            .shrink_weight(0.0)
            .px(grid_padding).pl(grid_padding + left_rule)
            .gap(l.t.px("space-3"))
            .center_y()
            .border_sides([0.0, 0.0, 0.0, left_rule], column_edge)
            .children((!railed).then_some(numbers));

        // App.tsx:5591: asked again when its newest turn did not finish, or it was refused (not for a folder too big
        // to copy: asking again gives the same answer).
        let too_big = slot.refused.as_deref().is_some_and(|r| r.contains("too big to copy"));
        let retryable = !running && !too_big && if slot.mission_ids.is_empty() { slot.refused.is_some() } else { failed || interrupted };
        if !railed && cmp.kept.is_none() && cmp.rerun_of.is_none() && retryable {
            // CompareView.tsx:595-605: a `.lc-button` in Keep's place.
            let slot_id = slot.slot;
            let keeping = keeping_comparison(s) || s.compare.retry_admission.is_some();
            let starting = s.compare.retry_admission.as_ref().is_some_and(|(slot, _)| *slot == slot_id);
            let mut retry = crate::look::controls::button(&l, if starting { "Starting…" } else { "Try again" }, crate::look::controls::Tone::Neutral, keeping)
                .key(format!("compare-retry-{}", slot.slot.as_str()))
                .help("Ask it again, on the same model. The answer it gives takes this one's place.")
                .shrink_weight(0.0);
            if !keeping {
                let id = cmp.compare_id.clone();
                retry = retry.on_press(move |s: &mut State| {
                    if s.compare.active_id.as_deref() == Some(&id) { retry_column(s, slot_id); }
                });
            }
            foot = foot.child(footer_focus_action(retry, &cmp.compare_id, idx));
        } else if !railed && cmp.kept.is_none() && cmp.rerun_of.is_none() {
            let slot_id = slot.slot;
            // CompareView.tsx:606-623: `.lc-primarybutton`.
            let mut keep_btn = crate::look::controls::primary_button(&l, "Keep this one", !keepable || file_work_busy(s))
            .key(format!("compare-keep-{}", slot.slot.as_str()))
            // CompareView's Keep title: what keeping does to the folder, or why there is nothing to keep.
            .help(if !keepable {
                if running { "Still answering." } else { "Nothing to keep: its answer did not finish." }
            } else if cmp.changes && cmp.changes_in == Some(ChangesIn::Folder) {
                "Keep this one: the conversation carries on with it. They all worked in your folder, so its changes are there already, with the others’."
            } else if cmp.changes {
                "Keep this one. Its changes come into your folder, not committed; the others stop, and their copies are removed."
            } else {
                "Keep this one. The others stop, and the conversation carries on with it."
            });
            if keepable && !file_work_busy(s) {
                let id = cmp.compare_id.clone();
                keep_btn = keep_btn.on_press(move |s: &mut State| keep_column(s, &id, slot_id));
            }
            foot = foot.child(footer_focus_action(keep_btn.shrink_weight(0.0), &cmp.compare_id, idx));
        } else if !railed && cmp.rerun_of.is_none() && is_kept {
            // CompareView.tsx:624-626, `.lc-compare__kept` (shell.css): the mono caption in primary, a lime edge, radius
            // 6, 2 by 8.
            foot = foot.child(
                row().child(
                    row()
                        .key(format!("compare-kept-{letter}"))
                        .px(8.0)
                        .py(2.0)
                        .radius(crate::look::shape::COMPARE_VIEW_COMPARE_KEPT)
                        .border(1.0, l.c("lime-border"))
                        .border_layout()
                        .child(text("Kept").font(type_::COMPARE_KEPT_NOTE).color(l.c("text-primary"))),
                ),
            );
        }
        headings = headings.child(head.on_layout_tx(move |s: &mut State, rect, tx| {
            let scroll = &mut s.compare.scroll;
            scroll.columns[idx].cell_y = rect[1] - COLUMN_PADDING;
            scroll.columns[idx].place(scroll.port);
            crate::page_card_ui::place(s);
            tx.live_only();
        }));
        cols_row = cols_row.child(cell.children((!railed).then_some(body)));
        feet = feet.child(foot);

    }
    // The common ask appears below the sticky column headings, above all answers.
    let mut turn_grid = col().key("compare-turn-grid").w_full().child(el().h(COLUMN_HEAD_HEIGHT));
    for (index, prompt) in prompts.iter().take(newest_index).enumerate() {
        let mut earlier = row().key(format!("compare-columns-{index}")).w_full().px(grid_padding).items_stretch();
        for (at, slot) in cmp.slots.iter().enumerate() {
            let rail = focused.is_some_and(|one| one != slot.slot);
            let width = if rail { COLUMN_RAIL } else { main_width };
            let mut cell = col().key(format!("compare-col-{}-{index}", slot.slot.as_str()))
                .w(width).shrink_weight(0.0).px(grid_padding).pb(l.t.px("space-4"))
                .border_sides([0.0, 0.0, 0.0, if at == 0 { 0.0 } else { 1.0 }], l.c("border-card"));
            if !rail {
                cell = cell.role("group").label(format!("{}'s answer", col_names[at]))
                    .child(column_answer(s, p, cmp, slot, index, format!("compare-said-{}-{index}", slot.slot.as_str()), &col_names[at], kept_page_name(cmp, &col_names)));
                if slot.mission_ids.len().saturating_sub(1) == index && !col_running[at]
                    && let Some(check) = &col_checks[at] {
                    cell = cell.child(column_check_card(slot.slot, check, p, s));
                }
            }
            earlier = earlier.child(cell);
        }
        turn_grid = turn_grid.child(cols_row_with_question(&l, outer_width, index, prompt.clone(), earlier));
    }
    let turn_grid = turn_grid.child(cols_row_with_question(&l, outer_width, newest_index, prompts[newest_index].clone(), cols_row))
        .child(headings.pin(Some(0.0), Some(0.0), Some(0.0), None));
    scroll_body = scroll_body.child(turn_grid);

    // JUDGES SEE THE CHECK (0.810): in copies, each column ran your check after its turn, and every judge reads it.
    let in_copies = cmp.changes && cmp.changes_in != Some(ChangesIn::Folder);
    let judged_checks: Vec<Option<JudgedCheck>> = col_checks.iter().map(|c| c.as_ref().map(ColumnCheck::judged)).collect();
    if in_copies && check_failed_everywhere(&judged_checks.iter().map(Option::as_ref).collect::<Vec<_>>()) {
        scroll_body = scroll_body.child(
            text(CHECK_FAILED_EVERYWHERE)
                .key("compare-check-across")
                .font(l.ty.label)
                .color(p.muted)
                .wrap(),
        );
    }
    let check_said: Vec<Option<(&str, JudgedCheckOutcome)>> =
        col_checks.iter().map(|c| c.as_ref().map(|c| (c.command.as_str(), c.outcome))).collect();
    let folder_command = folder_check_command(s);
    let judge_check_note = check_note(in_copies, &check_said, folder_command.as_deref());

    // App.tsx:5355–5358: a benchmark belongs to its scored origin, not to an unjudged comparison.
    let benchmark_ready = cmp.rerun_of.is_none() && cmp.judge.is_some()
        && (!cmp.reruns.is_empty()
            || judge_view.as_ref().is_some_and(|(_, running, card, ..)| !*running && card.is_some()));
    // Judge's view & Scorecard
    if let Some((judge_title, any_running, scorecard_opt, _pick, prose, is_single, panel_names, silent_names, words_of, empty_finished)) = judge_view {
        let mut jbox = compare_margin_note(&l, "compare-judge-view").role("group").label("The judge's view")
            .child(
                row().gap(l.t.px("space-3")).center_y()
                    .children(any_running.then(|| crate::working_spark::working_spark(&l, "compare-judge-spark")))
                    .child(text(judge_title).font(type_::COMPARE_RECORD_LABEL).color(p.muted)),
            );

        if let Some(sc) = scorecard_opt {
            jbox = jbox.child(compare_scorecard::view(
                s, &sc, &cmp.slots, &col_names, &col_spans, &col_costs, &judged_checks, veiled, p, &l,
            ));
        }

        if !is_single && !any_running {
            let intro = if silent_names.is_empty() {
                format!(
                    "The {} judges scored every point on their own; a point counts when more of them say met than not. The dots are their votes. The words below are {}'s.",
                    panel_names.len(),
                    words_of
                )
            } else {
                let active_count = panel_names.len().saturating_sub(silent_names.len());
                format!(
                    "{} did not answer, so the other {} scored every point on their own; a point counts when more of them say met than not. The dots are their votes. The words below are {}'s.",
                    joined_names(&silent_names),
                    if active_count == 1 { "judge".into() } else { format!("{active_count} judges") },
                    words_of
                )
            };
            jbox = jbox.child(text(intro).font(type_::LABEL).color(p.muted).wrap());
        }

        if !prose.is_empty() {
            jbox = jbox.child(text(prose).font(l.ty.body.prose()).color(p.text).wrap());
        } else if any_running {
            jbox = jbox.child(text("Starting the judge…").font(l.ty.body).color(p.muted));
        } else if empty_finished {
            jbox = jbox.child(text("No answer was recorded.").font(l.ty.body).color(p.muted));
        }

        let subject = if setups { "setup" } else { "model" };
        let note = if is_single {
            format!("It read the answers as Answer A, Answer B and so on, not by {subject}. Its view, not a decision: you keep the answer.")
        } else {
            format!("They read the answers as Answer A, Answer B and so on, not by {subject}. Their view, not a decision: you keep the answer.")
        };
        jbox = jbox.child(text(note).font(type_::LABEL).color(p.muted).wrap());
        scroll_body = scroll_body.child(jbox);
    }

    let mut judge_menus = Vec::new();
    // Ask a judge form (when >= 2 keepable and none running)
    let finished_count = col_keepable.iter().filter(|&&k| k).count();
    let any_col_running = col_running.iter().any(|&r| r);
    if finished_count >= 2 && !any_col_running {
        let mut ask_box = compare_margin_note(&l, "compare-judge-ask")
            .child(compare_note_heading(&l, match (s.compare.three_judges, cmp.judge.is_some()) {
                (false, false) => "ASK A JUDGE",
                (false, true) => "ASK ANOTHER JUDGE",
                (true, false) => "ASK THREE JUDGES",
                (true, true) => "ASK THREE OTHER JUDGES",
            }));
        let (choices, judges) = visible_judges(s);
        // shell.css:14664–14666 is the later rule: the criterion can
        // grow; the judge and picker stay at its top, not its midpoint.
        let mut judge_row = row().w_full().gap(l.t.px("space-2")).items_start().flex_wrap();
        if let Some(picker) = compare_model_picker(s, &l, &choices, &judges, 0, &mut judge_menus) {
            judge_row = judge_row.child(picker);
        }

        let empty = TextEdit::default().max_utf16(1000);
        let criteria = s.compare.criteria.get(&cmp.compare_id).unwrap_or(&empty);
        let criteria_id = cmp.compare_id.clone();
        judge_row = judge_row.child(
            text_input(criteria, l.ty.control.lh(18.0))
                .key("compare-judge-criteria")
                .label("What a good answer does, one point a line")
                .placeholder("What a good answer does, one point a line (optional)", p.muted)
                .fits_placeholder() // shell.css:14596 `field-sizing: content`
                // shell.css:14583–14601: 220px basis, at least one 34px line, seven lines at most.
                .grow(1.0).flex_basis(220.0).min_w(0.0)
                .min_h(34.0).max_h(7.0 * 18.0 + 16.0)
                .px(11.0).py(7.0)
                .radius(l.t.px("radius-button"))
                .border(1.0, l.c("border-card")).border_layout()
                .fill(l.c("bg-raised"))
                .color(p.text)
                .on_edit(move |s: &mut State| s.compare.criteria.entry(criteria_id.clone()).or_insert_with(|| TextEdit::default().max_utf16(1000))),
        );
        let waiting = s.compare.judge_waiting.as_deref() == Some(cmp.compare_id.as_str());
        let busy = waiting || s.compare.judge_admission.is_some() || judge_view_running(cmp, &s.compare.snapshots);
        // CompareView.tsx:715,720–737,759–760: points are optional for one judge; a
        // panel needs three different choices and written points. Drafting disables
        // the button without changing its label to Asking, and belongs to this compare.
        let points_written = criteria.text.chars().any(|c| c != '\u{feff}' && (!c.is_whitespace() || c == '\u{85}'));
        let drafting = s.compare.drafting && s.compare.draft_compare_id.as_deref() == Some(cmp.compare_id.as_str());
        let ready = !drafting && !judges.is_empty()
            && (!s.compare.three_judges || (judges.len() == 3 && points_written));
        let disabled = busy || !ready;
        let mut ask_btn = crate::look::controls::button(&l, if busy { "Asking…" } else { "Judge" },
                crate::look::controls::Tone::Neutral, disabled)
            .key("compare-ask-judge");
        if s.compare.three_judges && !points_written {
            ask_btn = ask_btn.help("Write the points they vote on first");
        }
        if !disabled {
            let id = cmp.compare_id.clone();
            ask_btn = ask_btn.on_press(move |s: &mut State| {
                if s.compare.active_id.as_ref() == Some(&id) { ask_judge(s); }
            });
        }
        ask_box = ask_box.child(judge_row.child(ask_btn));
        if s.compare.three_judges {
            let mut others = row().w_full().gap(l.t.px("space-2")).center_y().flex_wrap()
                .child(text("with").font(type_::LABEL).color(l.c("text-muted")));
            for index in 1..3 {
                if let Some(picker) = compare_model_picker(s, &l, &choices, &judges, index, &mut judge_menus) {
                    others = others.child(picker);
                }
            }
            let owner = cmp.compare_id.clone();
            ask_box = ask_box.child(others.child(compare_note_link(&l, "compare-judge-three-toggle", "One judge", true)
                .on_press(move |s: &mut State| {
                    if s.compare.active_id.as_deref() == Some(owner.as_str()) {
                        s.compare.three_judges = false;
                    }
                })));
        }
        let blind_setups = setups && cmp.kept.is_none();
        let subject = if blind_setups { "setups’" } else { "models’" };
        let explain = if s.compare.three_judges {
            format!("Each reads the answers without the {subject} names and scores every point on its own; a point counts when two of the three agree. They vote on the points you write. Nothing is kept.")
        } else {
            format!("It reads the answers without the {subject} names, scores each on every point, and says which it would keep. With no points written, it sets three from your request. It keeps nothing itself.")
        };
        let point_note = if points_written { " End a point with ×2 to count it twice." } else { "" };
        let owner = cmp.compare_id.clone();
        // CompareView.tsx:770–779 and shell.css:4029–4037,14555–14559: the
        // inherited, underlined button is the last words of this very paragraph.
        const ASK_THREE: &str = "Ask three judges to vote";
        const PANEL_TOGGLE: &str = "compare-judge-three-toggle";
        let offer_panel = !s.compare.three_judges && choices.len() >= 3;
        let mut words = format!("{explain}{point_note}");
        let action = offer_panel.then(|| {
            words.push(' ');
            let start = words.len();
            words.push_str(ASK_THREE);
            start..words.len()
        });
        let mut note = text(words).key("compare-judge-note").font(type_::LABEL).color(l.c("text-muted")).wrap();
        if let Some(action) = action {
            let ink = l.c("lime");
            let owner = owner.clone();
            note = note.spans(vec![rune::Span::new(action.start, action.end).color(ink).underline(ink)])
                .link(rune::Link::new(action, PANEL_TOGGLE).role("button").label(ASK_THREE))
                .on_link(move |s: &mut State, key, _| {
                    if key == PANEL_TOGGLE && s.compare.active_id.as_deref() == Some(owner.as_str())
                        && judge_choices(s).len() >= 3 {
                        s.compare.three_judges = true;
                    }
                });
        }
        ask_box = ask_box.child(note);
        if !points_written {
            let drafter = judges.first().and_then(|key| choices.iter().find(|choice| &choice.key == key));
            if let Some(drafter) = drafter {
                let name = if drafter.model == "account-default" { runtime_display_name(&drafter.runtime) } else { drafter.label.as_str() };
                let mut draft = row().key("compare-draft-line").w_full().flex_wrap().center_y().gap(l.t.px("space-1"));
                if drafting {
                    draft = draft.role("status")
                        .child(crate::working_spark::working_spark(&l, "compare-draft-spark"))
                        .child(text(format!("{name} is drafting the points from your question…")).font(type_::LABEL).color(l.c("text-muted")));
                    if s.compare.draft_wait.as_ref().is_some_and(|wait|wait.stop_sent){
                        let busy=s.compare.draft_resolution.is_some();
                        let mut check=crate::look::controls::button(&l,"Check the draft",crate::look::controls::Tone::Neutral,busy)
                            .key("compare-check-draft").help("Ask the engine whether this draft has ended. Nothing is started again.");
                        if !busy{check=check.on_press(|s:&mut State|resolve_draft(s,None,false));}
                        draft=draft.child(check);
                    }
                } else {
                    let mut link = compare_note_link(&l, "compare-draft-points", "Draft the points", !s.compare.drafting);
                    if !s.compare.drafting {
                        link = link.on_press(move |s: &mut State| {
                            if s.compare.active_id.as_deref() == Some(owner.as_str()) && !s.compare.drafting
                                && s.compare.criteria.get(&owner).is_none_or(|edit| edit.text.trim().is_empty())
                            {
                                draft_points(s);
                            }
                        });
                    }
                    draft = draft.child(link).child(text(format!("from your question with {name}, then edit them."))
                        .font(type_::LABEL).color(l.c("text-muted")).wrap());
                }
                ask_box = ask_box.child(draft);
            }
        }
        // CompareView.tsx:797; shell.css:14482–14484: the judge's live status, in amber ink.
        if !drafting && let Some((id, problem)) = &s.compare.draft_problem && id == &cmp.compare_id {
            ask_box = ask_box.child(text(problem.clone()).key("compare-draft-problem").role("status")
                .font(l.ty.body).color(l.c("amber-text")).wrap());
        }
        if blind_setups {
            ask_box = ask_box.child(text("One run of each setup can be luck. Once the judge has scored them, run the three again, and keep the setup whose scores hold up.")
                .font(type_::LABEL).color(p.muted).wrap());
        }
        if let Some(note) = &judge_check_note {
            ask_box = ask_box.child(text(note.clone()).key("compare-check-note").font(type_::LABEL).color(p.muted).wrap());
        }
        scroll_body = scroll_body.child(ask_box);
    }

    // CompareView.tsx:528–541,943–962. Another model gets the same original question, never a follow-up.
    if cmp.rerun_of.is_none() && !cmp.changes && !any_col_running && cmp.slots.len() < MAX_COMPARE_SLOTS {
        let choices = add_column_choices(s, cmp);
        if !choices.is_empty() && cmp.slots.iter().all(|c| c.mission_ids.len() <= 1) {
            let chosen = add_column_pick(s, cmp, &choices);
            let selections = [String::new(), String::new(), String::new(), chosen.map_or_else(String::new, |c| c.key.clone())];
            let mut r = row().w_full().gap(l.t.px("space-2")).center_y().flex_wrap();
            if let Some(picker) = compare_model_picker(s, &l, &choices, &selections, ADD_MODEL_PICKER, &mut judge_menus) {
                r = r.child(picker);
            }
            let busy = s.compare.add_admission.is_some();
            let mut button = crate::look::controls::button(&l, if busy { "Asking…" } else { "Ask it too" }, crate::look::controls::Tone::Neutral, chosen.is_none() || busy)
                .key("compare-add-model");
            if let Some(chosen) = chosen.filter(|_| !busy) {
                let id = cmp.compare_id.clone();
                let key = chosen.key.clone();
                button = button.on_press(move |s: &mut State| add_chosen_model(s, &id, &key));
            }
            scroll_body = scroll_body.child(compare_margin_note(&l, "compare-ask-another")
                .child(compare_note_heading(&l, "ASK ANOTHER MODEL"))
                .child(r.child(button))
                .child(text("It is asked the same question, as a new column. What you kept stays kept.")
                    .font(type_::LABEL).color(l.c("text-muted")).wrap()));
        } else if !choices.is_empty() {
            scroll_body = scroll_body.child(compare_margin_note(&l, "compare-add-after-followup")
                .child(text("Another model can join only before the first follow-up: it would be asked the first question and miss the turns since. Start a new comparison to add one.")
                    .font(type_::LABEL).color(l.c("text-muted")).wrap()));
        }
    }

    if cmp.kept.is_some() && let Some(record) = render_compare_record(s, &l) {
        scroll_body = scroll_body.child(record);
    }
    if benchmark_ready {
        scroll_body = scroll_body.child(render_benchmark_section(s, cmp, p, &l));
    }

    let feet_shift = s.compare.scroll.feet_shift.clone();
    root_col.child(
        col()
            .key("compare-scroll")
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .scroll_xy()
            .on_scroll_offset(move |at| { feet_shift.set([-at.offset[0], 0.0]); })
            .on_layout_tx(|s: &mut State, rect, tx| {
                let scroll = &mut s.compare.scroll;
                if scroll.port[2] <= 0.0 { tx.instant(); }
                let resized = (scroll.port[2] - rect[2]).abs() > 0.5;
                scroll.port = rect;
                for column in &scroll.columns {
                    column.place(rect);
                }
                crate::page_card_ui::place(s);
                if !resized { tx.live_only(); }
            })
            .child(scroll_body.opacity(shown)),
    ).child(
        col().key("compare-feet").w_full().min_w(0.0).clip_rounded(crate::look::shape::COMPARE_FEET_CLIP)
            .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
            .child(feet.opacity(shown)),
    ).children(judge_menus)
}

/// A pane is stitched with its parent; these are just this recorded turn's items.
fn compare_own_turn(snap: &ledger::Snapshot) -> &[ledger::Item] {
    let start = snap.timings.last().map(|turn| turn.before_item)
        .filter(|&at| at <= snap.items.len())
        .or_else(|| snap.items.iter().rposition(|item| matches!(item, ledger::Item::User(_))))
        .unwrap_or(0);
    &snap.items[start..]
}

fn compare_turn_answer(snap: &ledger::Snapshot) -> String {
    // App.tsx:5592–5594: Copy joins everything it said on this recorded turn, not its earlier conversation.
    compare_own_turn(snap).iter().filter_map(|item| {
        let ledger::Item::Assistant { text, .. } = item else { return None };
        (!text.trim().is_empty()).then_some(text.trim())
    }).collect::<Vec<_>>().join("\n\n")
}

fn compare_questions(cmp: &Compare, snapshots: &HashMap<String, ledger::Snapshot>) -> Vec<String> {
    // App.tsx:5603–5605: the longest column supplies the prompts, with the stored first ask replacing the first.
    let longest = cmp.slots.iter().fold(&[][..], |best: &[String], col| {
        if col.mission_ids.len() > best.len() { &col.mission_ids } else { best }
    });
    std::iter::once(cmp.prompt.clone()).chain(longest.iter().skip(1).map(|id| {
        let Some(snap) = snapshots.get(id) else { return String::new(); };
        let prompt = snap.turn_metas.iter().find(|turn| &turn.mission_id == id).map(|turn| turn.prompt.as_str())
            .or_else(|| compare_own_turn(snap).iter().find_map(|item| {
                if let ledger::Item::User(words) = item { Some(words.as_str()) } else { None }
            }));
        locust_core::attachments::split_attachments(prompt.unwrap_or_default()).0
    })).collect()
}

/// CompareView.tsx:411–418,436–448: a file action belongs to the specific recorded column,
/// including when another conversation or a second column has a file with the same name.
#[derive(Clone)]
pub(super) struct ColumnFiles {
    compare: String,
    slot: CompareSlotId,
    mission: String,
    folder: Option<PathBuf>,
    pub(super) runtime: String,
    pub(super) running: bool,
    pinned_page: Option<String>,
}

enum ColumnFileRefusal { Missing, Outside }

/// Only the in-memory identity of a known column; no durable store read
/// when the window is taking a completed picture worker's answer.
pub(super) fn column_picture_current(s: &State, key: &(String, String, String)) -> bool {
    pages::is(s, pages::Page::Compare)
        && s.compare.active_id.as_deref() == Some(key.0.as_str())
        && s.compare.compares.iter().any(|compare| {
            compare.compare_id == key.0
                && compare.slots.iter().any(|slot| slot.slot.as_str() == key.1 && slot.mission_ids.contains(&key.2))
                && !(compare.changes && compare.changes_in != Some(ChangesIn::Folder)
                    && (compare.settled || compare.kept.as_ref().is_some_and(|kept| kept.slot.as_str() != key.1)))
        })
}


impl ColumnFiles {
    fn drawn(s: &State, compare: &Compare, slot: &locust_core::compare::CompareSlot, mission: &str, snap: &ledger::Snapshot) -> Self {
        Self {
            compare: compare.compare_id.clone(), slot: slot.slot, mission: mission.to_owned(),
            folder: Self::folder_of(s, compare, slot.slot, mission),
            runtime: slot.route.runtime.clone(), running: snap.running, pinned_page: None,
        }
    }

    fn folder_of(s: &State, compare: &Compare, slot: CompareSlotId, mission: &str) -> Option<PathBuf> {
        if compare.changes && compare.changes_in != Some(ChangesIn::Folder) {
            if compare.settled || compare.kept.as_ref().is_some_and(|kept| kept.slot != slot) {
                return None;
            }
            // Same safe name as compare_copies.rs. The draw records the configured path without
            // a filesystem probe on every frame, even for historical cells.
            let id = compare.compare_id.strip_prefix("cmp_")?;
            if !(1..=40).contains(&id.len()) || !id.bytes().all(|c| c.is_ascii_alphanumeric()) { return None; }
            return Some(compare_root(s.data.as_ref()?).join(locust_core::compare::compare_tree_id(&compare.compare_id, slot)));
        }
        // An in-folder turn's admitted cwd is its authority. The selected teammate's current folder is not.
        let snap = s.compare.snapshots.get(mission)?;
        let cwd = Path::new(snap.turn_metas.iter().find(|m| m.mission_id == mission)?.cwd.as_deref()?);
        cwd.is_absolute().then(|| cwd.to_owned())
    }

    pub(super) fn page_is_pinned(&self, path: &str) -> bool {
        self.pinned_page.as_deref().is_some_and(|pinned| {
            Path::new(pinned) == Path::new(path)
                || self.folder().is_some_and(|folder| folder.join(pinned) == folder.join(path))
        })
    }

    pub(super) fn folder(&self) -> Option<&Path> { self.folder.as_deref() }

    /// A file menu hangs from the exact comparison, slot and admitted turn that drew it.
    pub(super) fn menu_key(&self) -> (String, String, String) {
        (self.compare.clone(), self.slot.as_str().to_owned(), self.mission.clone())
    }

    /// Rebuild the authority before a secondary press and again before a menu action.
    /// In particular this reads the durable comparison, not just the window's old drawing.
    pub(super) fn menu_column(s: &State, key: &(String, String, String)) -> Option<Self> {
        let compare = s.compare.compares.iter().find(|c| c.compare_id == key.0)?;
        let slot = compare.slots.iter().find(|slot| slot.slot.as_str() == key.1 && slot.mission_ids.contains(&key.2))?;
        let snapshot = s.compare.snapshots.get(&key.2)?;
        let column = Self::drawn(s, compare, slot, &key.2, snapshot);
        column.current_folder(s)?;
        Some(column)
    }

    pub(super) fn picture_scope(&self, s: &State) -> Option<PathBuf> {
        Some(s.data.as_ref()?.root().join("compare-picture-cache").join(&self.compare))
    }


    fn matches_record(&self, compare: &Compare) -> bool {
        compare.compare_id == self.compare
            && compare.slots.iter().any(|slot| slot.slot == self.slot && slot.mission_ids.contains(&self.mission))
            && !(compare.changes && compare.changes_in != Some(ChangesIn::Folder)
                && (compare.settled || compare.kept.as_ref().is_some_and(|kept| kept.slot != self.slot)))
    }

    fn matches(&self, s: &State, compare: &Compare) -> bool {
        s.compare.active_id.as_deref() == Some(self.compare.as_str()) && self.matches_record(compare)
    }

    pub(super) fn active(&self, s: &State) -> bool {
        pages::is(s, pages::Page::Compare) && s.compare.compares.iter().any(|c| self.matches(s, c))
    }

    fn recorded_cwd(&self, s: &State) -> Option<PathBuf> {
        s.compare.snapshots.get(&self.mission)
            .and_then(|snap| snap.turn_metas.iter().find(|m| m.mission_id == self.mission))
            .and_then(|m| m.cwd.as_deref()).map(PathBuf::from)
    }

    /// The same durable folder check for a file press and a picture's
    /// first read. Only the current drawn identity is captured in memory;
    /// all filesystem proof is performed by the caller's worker.
    fn checked_folder(&self, data: &locust_core::store::Store, recorded: Option<&Path>) -> Option<PathBuf> {
        let current = locust_core::compare::CompareStore::from_store(data).ok()?.get(&self.compare).ok()??;
        if !self.matches_record(&current) { return None; }
        let folder = self.folder()?;
        if current.changes && current.changes_in != Some(ChangesIn::Folder) {
            let id = current.compare_id.strip_prefix("cmp_")?;
            if !(1..=40).contains(&id.len()) || !id.bytes().all(|c| c.is_ascii_alphanumeric()) { return None; }
            let named = locust_core::compare::compare_tree_id(&current.compare_id, self.slot);
            let copy_root = compare_root(data);
            if copy_root.join(&named) != folder { return None; }
            let root = folder.canonicalize().ok()?;
            // The configured root may be a symlink, but its named copy cannot.
            if root != copy_root.canonicalize().ok()?.join(named) { return None; }
            if let Some(recorded) = recorded && recorded.canonicalize().ok().as_ref() != Some(&root) { return None; }
            Some(root)
        } else {
            if !folder.is_absolute() || recorded != Some(folder) { return None; }
            folder.canonicalize().ok()
        }
    }

    fn current_folder(&self, s: &State) -> Option<PathBuf> {
        if !self.active(s) { return None; }
        self.checked_folder(s.data.as_ref()?, self.recorded_cwd(s).as_deref())
    }

    pub(super) fn picture_request(&self, s: &State, path: &str)
        -> Option<impl FnOnce() -> Result<PathBuf, &'static str> + Send + 'static>
    {
        if !self.active(s) { return None; }
        let data = s.data.clone()?;
        let recorded = self.recorded_cwd(s);
        let column = self.clone();
        let path = path.to_owned();
        Some(move || {
            let folder = column.folder().ok_or("No workspace.")?;
            let root = column.checked_folder(&data, recorded.as_deref()).ok_or("Outside the workspace.")?;
            let checked = column.file_at(&root, &path).map_err(|_| "Outside the workspace.")?;
            let picture = crate::workspace_image::workspace_image(&path, folder, &[folder.to_path_buf()])?;
            (picture == checked).then_some(picture).ok_or("Outside the workspace.")
        })
    }

    fn file_at(&self, root: &Path, path: &str) -> Result<PathBuf, ColumnFileRefusal> {
        let folder=self.folder().unwrap_or(root);
        let wanted=folder.join(path);
        use locust_core::file_authority::{checked_regular_file,ReadRefusal};
        match checked_regular_file(&wanted,&[folder.to_path_buf(),root.to_path_buf()]) {
            Ok(resolved) if resolved.starts_with(root)=>Ok(resolved),
            Err(ReadRefusal::Missing)=>Err(ColumnFileRefusal::Missing),
            _=>Err(ColumnFileRefusal::Outside),
        }
    }

    pub(super) fn file_for_copy_with_root(&self, s: &State, path: &str) -> Result<(PathBuf,PathBuf), Option<&'static str>> {
        let root = self.current_folder(s).ok_or(None)?;
        self.file_at(&root, path).map(|file|(file,root)).map_err(|why| match why {
            ColumnFileRefusal::Missing => Some(locust_core::text_files::NOT_THERE),
            ColumnFileRefusal::Outside => None,
        })
    }

    #[cfg(test)]
    pub(super) fn file_for_copy(&self,s:&State,path:&str)->Result<PathBuf,Option<&'static str>>{
        self.file_for_copy_with_root(s,path).map(|(file,_)|file)
    }

    pub(super) fn open(&self, s: &mut State, path: &str) {
        if !self.active(s) { return; }
        let Some(data) = s.data.clone() else { return };
        let recorded = self.recorded_cwd(s);
        let column = self.clone();
        let path = path.to_owned();
        let target = |path: String| super::reply_actions::FileTarget { path, start: 0, end: 0 };
        super::reply_actions::open_file_for_column(s, target(path.clone()), self.clone(), move || {
            let root = column.checked_folder(&data, recorded.as_deref())?;
            match column.file_at(&root, &path) {
                Ok(file) => Some((target(file.to_string_lossy().into_owned()), root, None)),
                Err(ColumnFileRefusal::Missing) => Some((target(path), root, Some(locust_core::text_files::NOT_THERE.into()))),
                Err(ColumnFileRefusal::Outside) => None,
            }
        });
    }

    pub(super) fn reveal(&self, s: &mut State, key: &str, path: &str) {
        let Some(root) = self.current_folder(s) else { return };
        let file = match self.file_at(&root, path) {
            Ok(file) => file,
            Err(ColumnFileRefusal::Missing) => {
                s.handed_file_refusal = Some((key.to_owned(), locust_core::text_files::NOT_THERE.into()));
                return;
            }
            Err(ColumnFileRefusal::Outside) => return,
        };
        #[cfg(test)]
        if compare_column_files_tests::capture_reveal(&file) { return; }
        let owner = self.clone();
        let checked_owner = owner.clone();
        let path = path.to_owned();
        let key = key.to_owned();
        crate::desktop_open_ui::request(s, move || {
            let current = checked_owner.file_at(&root, &path).ok().filter(|current| current == &file)
                .ok_or_else(|| "Locust could not reach that file.".to_owned())?;
            crate::file_menu::reveal_checked(&current)
        }, move |s, result| {
            if owner.active(s) { s.handed_file_refusal = result.err().map(|err| (key, err)); }
        });
    }
}

pub(super) fn column_viewer_shown(s: &State) -> bool {
    s.compare.file_column.as_ref().is_some_and(|owner| owner.active(s))
}

/// The first ADDED HTML file of this recorded turn, never a Read or an
/// argument that merely mentions a page (CompareView.tsx:96–104).
fn built_page(items: &[ledger::Item]) -> Option<String> {
    items.iter().flat_map(locust_core::activity_entries::files)
        .find(|entry| entry.file.status == "ADDED" && locust_core::page_preview::is_page_path(Path::new(&entry.file.path)))
        .map(|entry| entry.file.path)
}

fn copies(compare: &Compare) -> bool { compare.changes && compare.changes_in != Some(ChangesIn::Folder) }

fn kept_page_name<'a>(cmp: &Compare, names: &'a [String]) -> &'a str {
    cmp.kept.as_ref().and_then(|kept| cmp.slots.iter().position(|slot| slot.slot == kept.slot))
        .and_then(|index| names.get(index)).map(String::as_str).unwrap_or("another model")
}

/// The page stage has no authority to use the selected conversation's folder.
/// Every owner is an exact recorded comparison turn in an exact profile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PageOwner {
    profile: PathBuf,
    compare: String,
    slot: CompareSlotId,
    at: usize,
    mission: String,
    cwd: PathBuf,
    workspace: Option<String>,
    folder: PathBuf,
    copied: bool,
    kept: bool,
}

impl PageOwner {
    fn drawn(s: &State, cmp: &Compare, slot: CompareSlotId, at: usize, mission: &str) -> Option<Self> {
        let data = s.data.as_ref()?;
        let meta = s.compare.snapshots.get(mission)?.turn_metas.iter().find(|meta| meta.mission_id == mission)?;
        let cwd = PathBuf::from(meta.cwd.as_deref()?);
        if !cwd.is_absolute() || meta.cloud_computer { return None; }
        let copied = copies(cmp);
        let kept = copied && cmp.kept.as_ref().is_some_and(|kept| kept.slot == slot);
        let folder = if copied {
            let id = cmp.compare_id.strip_prefix("cmp_")?;
            if !(1..=40).contains(&id.len()) || !id.bytes().all(|c| c.is_ascii_alphanumeric()) { return None; }
            let named = locust_core::compare::compare_tree_id(&cmp.compare_id, slot);
            if cwd != compare_root(data).join(named) { return None; }
            if kept {
                let project = active_folder(s)?;
                if meta.workspace_id.as_deref() != Some(locust_core::people::workspace_id(&project).as_str()) { return None; }
                project
            } else {
                if cmp.settled || cmp.kept.is_some() { return None; }
                cwd.clone()
            }
        } else { cwd.clone() };
        Some(Self { profile: data.root().to_owned(), compare: cmp.compare_id.clone(), slot, at,
            mission: mission.to_owned(), cwd, workspace: meta.workspace_id.clone(), folder, copied, kept })
    }
    pub(super) fn mission(&self) -> &str { &self.mission }

    /// Only the newest row's body slides below the pinned column heads.
    /// Its natural scroll-layout rectangle is translated by the same live
    /// value as the cell's children (the earlier rows have no such shift).
    pub(super) fn body_shift(&self, s: &State) -> f32 {
        let Some(compare) = s.compare.compares.iter().find(|cmp| self.record_matches(cmp)) else { return 0.0 };
        if compare.slots.iter().map(|slot| slot.mission_ids.len()).max() != Some(self.at + 1) { return 0.0; }
        compare.slots.iter().position(|slot| slot.slot == self.slot)
            .map_or(0.0, |idx| s.compare.scroll.columns[idx].body_shift.get()[1])
    }


    fn record_matches(&self, compare: &Compare) -> bool {
        compare.compare_id == self.compare
            && compare.slots.iter().any(|slot| slot.slot == self.slot && slot.mission_ids.get(self.at) == Some(&self.mission))
            && copies(compare) == self.copied
            && (!self.copied || if self.kept {
                compare.kept.as_ref().is_some_and(|kept| kept.slot == self.slot)
            } else { compare.kept.is_none() && !compare.settled })
    }

    pub(super) fn current(&self, s: &State) -> bool {
        pages::is(s, pages::Page::Compare)
            && !(self.copied && !self.kept && keep_pending_for(s, &self.profile, &self.compare))
            && s.compare.active_id.as_deref() == Some(self.compare.as_str())
            && !s.compare.focused.as_ref().is_some_and(|(id, slot)| id == &self.compare && *slot != self.slot)
            && s.compare.snapshots.get(&self.mission).is_some_and(|snap| !snap.running)
            && s.compare.compares.iter().any(|compare| self.record_matches(compare)
                && Self::drawn(s, compare, self.slot, self.at, &self.mission).as_ref() == Some(self))
    }

    /// Same durable copy-name and canonical-folder proof as ColumnFiles.
    /// The kept page may move to its stamped workspace, never to a current
    /// project simply because the copy has gone.
    pub(super) fn open_target(&self, s: &State, path: &str) -> Result<(PathBuf, PathBuf), String> {
        let refused = || "The page's folder could not be checked.".to_owned();
        if !self.current(s) { return Err(refused()); }
        let data = s.data.as_ref().ok_or_else(refused)?;
        let current = locust_core::compare::CompareStore::from_store(data)?.get(&self.compare)?.ok_or_else(refused)?;
        if !self.record_matches(&current) { return Err(refused()); }
        let root = self.folder.canonicalize().map_err(|_| refused())?;
        if self.copied && !self.kept {
            let named = locust_core::compare::compare_tree_id(&self.compare, self.slot);
            if root != compare_root(data).canonicalize().map_err(|_| refused())?.join(named) { return Err(refused()); }
        }
        if self.kept && self.workspace.as_deref() != Some(locust_core::people::workspace_id(&root).as_str()) { return Err(refused()); }
        let path = Path::new(path);
        let relative = if path.is_absolute() { path.strip_prefix(&self.cwd).map_err(|_| refused())? } else { path };
        // Reject traversal before the stage host's existing canonical
        // page-authority check. The recorded absolute path is not a new root.
        if relative.components().any(|part| !matches!(part, std::path::Component::Normal(_) | std::path::Component::CurDir)) {
            return Err(refused());
        }
        Ok((root.join(relative), root))
    }
}

/// Compare's pinned column heads cover the top of its horizontal and
/// vertical scroller. A separate thread viewport is never a substitute.
pub(super) fn page_viewport(s: &State) -> [f32; 4] {
    let [x, y, w, h] = s.compare.scroll.port;
    [x, y + COLUMN_HEAD_HEIGHT, w, (h - COLUMN_HEAD_HEIGHT).max(0.0)]
}

/// CompareView.tsx:404–449: the shared ask is above the columns. Each answer renders its
/// own recorded turn, with the thread's activity and prose, but no face gutter.
/// Copy still reads just the words, through compare_turn_answer.
fn column_answer(s: &State, p: &Palette, cmp: &Compare, slot: &locust_core::compare::CompareSlot, at: usize, key: String, name: &str, kept_name: &str) -> El {
    let mission = slot.mission_ids.get(at);
    let snapshot = mission.and_then(|id| s.compare.snapshots.get(id));
    if let Some(snap) = snapshot {
        let mut reply = col().w_full().min_w(0.0).gap(crate::look::controls::Look::of(p).t.px("space-4"));
        let mut any = false;
        use locust_core::steps_fold::{Piece, thread_pieces};
        let items = compare_own_turn(snap);
        let mission = mission.expect("a column snapshot has a mission");
        let mut column = ColumnFiles::drawn(s, cmp, slot, mission, snap);
        if !snap.running && let Some(path) = built_page(items) {
            if copies(cmp) && cmp.kept.as_ref().is_some_and(|kept| kept.slot != slot.slot) {
                any = true;
                reply = reply.child(text(format!("Its copy was removed when you kept {kept_name}, so the page it made is no longer on this computer. What it said about it is below."))
                    .key(format!("{key}/copy-gone")).font(crate::look::type_::BODY).color(crate::look::controls::Look::of(p).c("text-muted")).w_full().wrap_anywhere());
                column.pinned_page = Some(path);
            } else if copies(cmp) && cmp.kept.is_none()
                && s.data.as_ref().is_some_and(|store| keep_pending_for(s, store.root(), &cmp.compare_id))
                && crate::page_card_ui::comparison_here(s)
            {
                // The pressed Keep closed this copy's page, not a folder
                // refusal. Keep the original file's fold while the worker
                // owns the copies; a failed Keep may draw it again.
                column.pinned_page = Some(path);
            } else if crate::page_card_ui::comparison_here(s) {
                let l = crate::look::controls::Look::of(p);
                let owner = PageOwner::drawn(s, cmp, slot.slot, at, mission);
                let page_key = format!("compare/page/{}/{}/{mission}/{at}", cmp.compare_id, slot.slot.as_str());
                let page = owner.and_then(|owner| crate::page_card_ui::comparison_page(s, &l, &page_key, name, &path, owner))
                    .unwrap_or_else(|| text("The page's folder could not be checked.").font(l.ty.body).color(l.c("text-muted")).w_full().wrap_anywhere());
                column.pinned_page = Some(path);
                any = true;
                reply = reply.child(page);
            }
        }
        let scope = format!("compare/{}/{key}/{}", cmp.compare_id, snap.tip);
        for piece in thread_pieces(items, snap.running) {
            let item = match piece {
                Piece::Item(at) => &items[at],
                Piece::Steps { group, .. } => {
                    let grouped: Vec<_> = group.items.iter().map(|&at| items[at].clone()).collect();
                    any = true;
                    reply = reply.child(crate::activity_drawers::activity_group_for_column(
                        &grouped, p, s, &scope, group.position, &column,
                    ));
                    continue;
                }
            };
            match item {
                ledger::Item::Assistant { text: body, r#final, .. } => {
                    let shown = locust_core::protocol_tags::shown_text_shared(body);
                    if !shown.trim().is_empty() {
                        any = true;
                        // CompareView.tsx:443–444 resolves paths in the column's own workspace. Do not
                        // give this cell the main thread's file controls until it has that authority.
                        let wrote = p.for_client(&slot.route.runtime);
                        let (dark, ink, names_files) = (wrote.dark, wrote.code, wrote.names_files);
                        let live = snap.running && !*r#final;
                        let style = crate::reply_actions::reply_style(&wrote, &s.settings_panel.settings.reply_size);
                        reply = reply.child(rune_kit::Markdown::new(shown.as_ref())
                            .prose_lines()
                            .streaming(live).selectable(true)
                            .passive_links(move |url, base| crate::reply_actions::file_label(url, base, ink))
                            .link_image(move |url| names_files.then(|| crate::reply_actions::file_label_icon(url, dark)).flatten())
                            .on_link(|s: &mut State, url| {
                                if url.starts_with("https://") || url.starts_with("http://") {
                                    crate::published_cards::open_web_link_later(s, url);
                                }
                            })
                            .link_help(crate::markdown_prep::link_host)
                            .link_note(crate::markdown_prep::link_host_note)
                            .link_style(move |url| crate::markdown_prep::reply_link_look(url, dark))
                            .highlighter(crate::reply_actions::reply_highlighter(live))
                            .omit_unavailable_images().render(&style));
                    }
                }
                ledger::Item::Plan { .. } => {
                    any = true;
                    reply = reply.child(crate::activity_drawers::activity_plan_for_column(item, p, s, &scope, &column));
                }
                _ => (),
            }
        }
        if any {
            return reply.key(key);
        }
    }
    // CompareView.tsx:422–425; shell.css:15099–15103.
    let words = if mission.is_none() {
        if at == 0 { slot.refused.as_deref() } else { None }.unwrap_or("Not asked this.")
    } else if snapshot.is_some_and(|sn| sn.running) {
        "Starting…"
    } else {
        "No answer was recorded."
    };
    let l = crate::look::controls::Look::of(p);
    text(words).key(key).font(l.ty.body).color(l.c("text-muted")).w_full().wrap()
}

fn cols_row_with_question(l: &crate::look::controls::Look, grid_width: f32, index: usize, prompt: String, columns: El) -> El {
    // CompareView.tsx:404–406; shell.css:14999–15018.
    col().w_full().pt(l.t.px("space-6")).gap(l.t.px("space-4"))
        .child(row().w_full().justify_center().child(
            text(prompt).key(if index == 0 { "compare-question".to_owned() } else { format!("compare-question-{index}") })
                .max_w(720.0f32.min(grid_width * 0.9))
                .font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING).prose())
                .color(l.c("text-primary")).pretty_lines().px(l.t.px("space-5")).py(l.t.px("space-4"))
                .fill(l.c("bg-bubble-user")).radius(l.t.px("radius-card")),
        ))
        .child(columns)
}

fn judge_view_running(cmp: &Compare, snapshots: &HashMap<String, ledger::Snapshot>) -> bool {
    newest_judge_mission_ids(cmp.judge.as_ref()).iter().any(|id| snapshots.get(id).is_some_and(|sn| sn.running))
}

fn visible_judges(s: &State) -> (Vec<ModelChoice>, Vec<String>) {
    let offered = judge_choices(s);
    let chosen = three_judges(&offered, judge_picks_for(s), if s.compare.three_judges { 3 } else { 1 });
    (offered, chosen)
}

fn judge_picks_for(s: &State) -> &[Option<String>; 3] {
    const NONE: &[Option<String>; 3] = &[None, None, None];
    if s.compare.judge_picks_for.is_some() && s.compare.judge_picks_for != s.compare.active_id { NONE }
    else { &s.compare.judge_picks }
}

#[derive(Clone)]
struct JudgeMenu {
    compare: String,
    picker: usize,
    active: Option<String>,
    query: String,
    typed: Option<std::time::Instant>,
}

impl JudgeMenu {
    fn new(compare: &str, picker: usize, active: Option<&String>) -> Self {
        Self { compare: compare.to_owned(), picker, active: active.cloned(), query: String::new(), typed: None }
    }

    fn is_for(&self, compare: &str, picker: usize) -> bool {
        self.compare == compare && self.picker == picker
    }
}

/// CompareView.tsx:640–671: the first offered model is ungrouped, then every other choice under its agent.
fn judge_menu_groups(choices: &[ModelChoice], judges: &[String], index: usize) -> Vec<(String, Vec<ModelChoice>)> {
    let mut by_group: Vec<(String, Vec<ModelChoice>)> = Vec::new();
    for choice in choices.iter().filter(|c| judges.get(index) == Some(&c.key) || !judges.contains(&c.key)) {
        let group = if by_group.is_empty() { "" }
            else if locust_core::own_models::is_own_route_model(&choice.model) { locust_core::route_rows::OWN_MODELS_GROUP }
            else { runtime_display_name(&choice.runtime) };
        if let Some((_, members)) = by_group.iter_mut().find(|(g, _)| g == group) {
            members.push(choice.clone());
        } else {
            by_group.push((group.to_owned(), vec![choice.clone()]));
        }
    }
    by_group
}

/// A frame can outlive a closed comparison or a refreshed catalogue. The handler captures the route's identity,
/// not its index in an old menu: if it is no longer offered to this judge, it does nothing.
fn choose_compare_model(s: &mut State, compare: &str, index: usize, key: &str) {
    if !crate::pages::is(s, crate::pages::Page::Compare) || s.compare.active_id.as_deref() != Some(compare) {
        return;
    }
    if index == ADD_MODEL_PICKER {
        if let Some(cmp) = s.compare.compares.iter().find(|c| c.compare_id == compare)
            && may_add_column(s, cmp) && add_column_choices(s, cmp).iter().any(|choice| choice.key == key) {
            s.compare.add_model_pick = Some((compare.to_owned(), key.to_owned()));
        }
        return;
    }
    if index > 0 && !s.compare.three_judges { return; }
    let (choices, judges) = visible_judges(s);
    let offered = choices.iter().any(|choice| choice.key == key)
        && (judges.get(index).is_some_and(|this| this == key) || !judges.iter().any(|other| other == key));
    if !offered { return; }
    if s.compare.judge_picks_for.as_deref() != Some(compare) {
        s.compare.judge_picks = Default::default();
        s.compare.judge_picks_for = Some(compare.to_owned());
    }
    s.compare.judge_picks[index] = Some(key.to_owned());
}

fn compare_model_picker(s: &State, l: &crate::look::controls::Look, choices: &[ModelChoice], judges: &[String], index: usize, menus: &mut Vec<El>) -> Option<El> {
    use crate::look::select_keys::{SelectKeyInput, TYPEAHEAD_SECONDS, apply_select_key, dom_key};
    use crate::settings_panel::components::select_face;
    let compare = s.compare.active_id.as_deref()?;
    let key = ["compare-judge-model", "compare-judge-model-2", "compare-judge-model-3", "compare-add-model-picker"][index];
    let label = match (index, s.compare.three_judges) {
        (0, false) => "The model that judges",
        (0, true) => "The first judge",
        (1, _) => "The second judge",
        (2, _) => "The third judge",
        _ => "The model to ask too",
    };
    let groups = judge_menu_groups(choices, judges, index);
    let options: Vec<(&ModelChoice, &str)> = groups.iter().flat_map(|(group, members)| {
        members.iter().map(|choice| (choice, group.as_str()))
    }).collect();
    let active = judges.get(index);
    let seen = s.compare.judge_menu.as_ref().filter(|m| m.is_for(compare, index));
    let words = active.and_then(|k| choices.iter().find(|one| &one.key == k))
        .map_or("No options", |one| one.label.as_str());
    let mut face = select_face(l, key, label, words, seen.is_some(), options.is_empty(), 0.0)
        .max_w(340.0);
    // CompareView.tsx:739–741, shell.css:10821–10829,14568–14580.
    // The three judge pickers wear .lc-input, not the ordinary chip surface.
    if index < ADD_MODEL_PICKER {
        face=face.h(34.0).px(11.0).py(0.0).radius(l.t.px("radius-button"))
            .border(1.0,l.c("border-card")).border_layout().fill(l.c("bg-raised"));
    } else {
        face=face.border(1.0,l.c("border-control")).fill(l.c("bg-control"));
    }
    if options.is_empty() { return Some(face); }

    let compare_id = compare.to_owned();
    let current = active.cloned();
    face = face.hover(l.c("hover-surface")).on_press(move |s: &mut State| {
        if !crate::pages::is(s, crate::pages::Page::Compare) || s.compare.active_id.as_deref() != Some(compare_id.as_str()) {
            return;
        }
        if s.compare.judge_menu.as_ref().is_some_and(|m| m.is_for(&compare_id, index)) {
            s.compare.judge_menu = None;
        } else {
            s.compare.judge_menu = Some(JudgeMenu::new(&compare_id, index, current.as_ref()));
        }
    });
    let compare_id = compare.to_owned();
    let current = active.cloned();
    let options_for_key: Vec<(String, String)> = options.iter().map(|(choice, _)| (choice.key.clone(), choice.label.clone())).collect();
    face = face.on_key(move |s: &mut State, event, _| {
        if !crate::pages::is(s, crate::pages::Page::Compare) || s.compare.active_id.as_deref() != Some(compare_id.as_str()) {
            return false;
        }
        let Some(dom) = dom_key(&event.key) else { return false };
        let mut menu = s.compare.judge_menu.as_ref().filter(|m| m.is_for(&compare_id, index)).cloned();
        let open = menu.is_some();
        let now = std::time::Instant::now();
        let menu = menu.get_or_insert_with(|| JudgeMenu::new(&compare_id, index, current.as_ref()));
        let labels: Vec<_> = options_for_key.iter().map(|(_, label)| label.as_str()).collect();
        let enabled: Vec<i64> = (0..labels.len() as i64).collect();
        let position = |choice: Option<&String>| options_for_key.iter().position(|(key, _)| Some(key) == choice).map_or(-1, |i| i as i64);
        let outcome = apply_select_key(&SelectKeyInput {
            open, active: position(menu.active.as_ref()), selected: position(current.as_ref()), enabled: &enabled,
            labels: &labels, key: &dom, alt: event.mods.alt, ctrl: event.mods.ctrl, meta: event.mods.cmd,
            query: &menu.query, query_live: menu.typed.is_some_and(|when| now.saturating_duration_since(when).as_secs_f64() < TYPEAHEAD_SECONDS),
        });
        if outcome.prevent {
            let picked = usize::try_from(outcome.active).ok().and_then(|i| options_for_key.get(i)).map(|(k, _)| k);
            if outcome.choose && let Some(picked) = picked {
                choose_compare_model(s, &compare_id, index, picked);
            }
            menu.active = picked.cloned();
            menu.query = outcome.query;
            menu.typed = Some(now);
            s.compare.judge_menu = outcome.open.then(|| menu.clone());
        } else if open && !outcome.open {
            // Tab: the list closes and the key goes on to move the focus.
            s.compare.judge_menu = None;
        }
        outcome.prevent
    });
    if let Some(menu) = seen {
        let select_tiny = type_::LABEL;
        let mut list = col().role("listbox").label(label).min_w(192.0).max_w(360.0).max_h(320.0)
            .min_h(0.0).shrink().scroll(ScrollSpec { stick_bottom: false });
        for (group, choices) in groups {
            // CompareView.tsx:640–671 and Select.tsx's grouped options: the heading names its group.
            let mut group_view = col().w_full();
            if !group.is_empty() {
                group_view = group_view.role("group").label(group.clone()).child(
                    text(group.clone()).font(select_tiny).color(l.c("text-muted")).px(12.0).py(5.0).a11y_hidden(),
                );
            }
            for choice in choices {
                let checked = active == Some(&choice.key);
                let focused = menu.active.as_ref() == Some(&choice.key);
                let words = if group.is_empty() { format!("{} / {}", runtime_display_name(&choice.runtime), choice.label) } else { choice.label };
                let id = compare.to_owned();
                let choice_key = choice.key;
                let mut item = row().key(format!("compare-judge-option-{index}-{choice_key}"))
                    .role("option").label(words.clone()).checked(checked).focus_selected(checked)
                    .w_full().px(12.0).py(10.0).gap(8.0).center_y()
                    .hover(l.c("hover-surface-strong"))
                    .child(text(words).font(l.ty.control).color(l.c("text-secondary")).a11y_hidden());
                if checked { item = item.child(rune::icon(&crate::look::icons::CHECK, 13.0).color(l.c("text-secondary")).a11y_hidden()); }
                if focused { item = item.fill(l.c("hover-surface-strong")); }
                group_view = group_view.child(item.on_press(move |s: &mut State| {
                    if s.compare.judge_menu.as_ref().is_some_and(|menu| menu.is_for(&id, index)) {
                        s.compare.judge_menu = None;
                        choose_compare_model(s, &id, index, &choice_key);
                    }
                }));
            }
            list = list.child(group_view);
        }
        let radius = crate::look::shape::SETTINGS_COMPONENTS_SELECT_MENU_SURFACE;
        let mut surface = col().key(format!("{key}-menu")).radius(radius).clip_rounded(radius).focus_return(key)
            .fill(l.c("bg-raised-2")).border(1.0, l.c("border-strong")).child(list)
            .anchored_fit(key, rune::Side::Bottom, rune::Align::Start, 4.0);
        for shadow in l.t.shadows("shadow-menu") { surface = surface.box_shadow(shadow); }
        menus.push(col().key("compare-judge-menu-layer").absolute(0.0, 0.0).w_full().h_full()
            .child(el().key("compare-judge-menu-scrim").absolute(0.0, 0.0).w_full().h_full()
                .role("presentation").on_press(|s: &mut State| s.compare.judge_menu = None))
            .child(crate::window_glass::frosted_surface(s, l.dark, surface)));
    }
    Some(face)
}

const ADD_MODEL_PICKER: usize = 3;

fn add_column_choices(s: &State, cmp: &Compare) -> Vec<ModelChoice> {
    available_choices(s).into_iter().filter(|c| !cmp.slots.iter().any(|slot| {
        slot.route.runtime == c.runtime && slot.route.model == c.model && slot.route.account == c.account
    })).collect()
}

fn add_column_pick<'a>(s: &State, cmp: &Compare, choices: &'a [ModelChoice]) -> Option<&'a ModelChoice> {
    s.compare.add_model_pick.as_ref().filter(|(id, _)| id == &cmp.compare_id)
        .and_then(|(_, key)| choices.iter().find(|choice| choice.key == *key)).or_else(|| choices.first())
}

fn may_add_column(s: &State, cmp: &Compare) -> bool {
    cmp.rerun_of.is_none() && !cmp.changes && cmp.slots.len() < MAX_COMPARE_SLOTS
        && cmp.slots.iter().all(|col| col.mission_ids.len() <= 1 && !col.mission_ids.iter()
            .any(|id| s.compare.snapshots.get(id).is_some_and(|snap| snap.running)))
}

fn add_chosen_model(s: &mut State, id: &str, key: &str) {
    if !crate::pages::is(s, crate::pages::Page::Compare) || s.compare.active_id.as_deref() != Some(id) { return; }
    let Some(cmp) = s.compare.compares.iter().find(|c| c.compare_id == id) else { return; };
    if !may_add_column(s, cmp) { return; }
    let choices = add_column_choices(s, cmp);
    if let Some(choice) = add_column_pick(s, cmp, &choices).filter(|choice| choice.key == key).cloned() {
        add_compare_column(s, choice);
    }
}

fn compare_margin_note(l: &crate::look::controls::Look, key: &'static str) -> El {
    // shell.css:14540–14558: top zero, twice space-5 at the sides, and space-5 under the note.
    col().key(key).w_full().max_w(720.0).gap(l.t.px("space-2"))
        .px(l.t.px("space-5") * 2.0).pb(l.t.px("space-5"))
}

// shell.css:4029–4037, 14555–14559 and 14668–14674: an underlined, unpadded button on the note's baseline.
fn compare_note_link(l: &crate::look::controls::Look, key: &'static str, words: &'static str, enabled: bool) -> El {
    let ink = l.c(if enabled { "lime" } else { "text-muted" });
    row().key(key).role("button").label(words).shrink_weight(0.0)
        .focusable(enabled).disabled(!enabled).focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(text(words).font(type_::LABEL).color(ink)
            .spans(vec![rune::Span::new(0, words.len()).underline(ink)]).a11y_hidden())
}

fn compare_note_heading(l: &crate::look::controls::Look, words: &'static str) -> El {
    // shell.css:14524–14530: mono label, .06em tracking.
    let mono = type_::COMPARE_RECORD_LABEL;
    text(words).font(mono).color(l.c("text-muted"))
}

fn render_compare_record(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    use locust_core::benchmark::{ColumnTook, compare_record_rows};
    let rows = compare_record_rows(&s.compare.compares, |cmp, slot| {
        let column = cmp.slots.iter().find(|c| c.slot == slot)?;
        let snap = column.mission_ids.last().and_then(|id| s.compare.snapshots.get(id));
        // The latest stitched pane contains the timings of its earlier turns too. Costs for old columns, which
        // may not have a pane open, come from the lightweight ledger summaries if already recorded there.
        Some(ColumnTook {
            ms: snap.and_then(snapshot_span_ms),
            cost: locust_core::relay::sum_costs(column.mission_ids.iter().map(|id| {
                s.ledger_summaries.get(id).and_then(|sum| sum.cost.clone())
                    .or_else(|| s.compare.snapshots.get(id).filter(|sn| sn.timings.len() <= 1).and_then(snapshot_cost))
            })),
        })
    }, compare_route_name);
    if rows.is_empty() { return None; }

    let headings = ["Model", "Kept", "Typical time", "Typical tokens"].map(str::to_owned);
    let lines: Vec<[String; 4]> = std::iter::once(headings).chain(rows.into_iter().map(|row| [
        row.name, format!("{} of {}", row.kept, row.compared), row.time.unwrap_or_else(|| "—".into()),
        row.cost.unwrap_or_else(|| "—".into()),
    ])).collect();
    let size = s.settings_panel.settings.reply_size.as_str();
    let font = type_::reply_table(size).features("'tnum' 1");
    let px = l.t.px("space-3");
    let py = l.t.px("space-2");
    let mut widths = [0.0f32; 4];
    for (i, line) in lines.iter().enumerate() {
        let style = if i == 0 { rune::TextStyle { weight: 500.0, ..font } } else { font };
        for (words, width) in line.iter().zip(&mut widths) {
            *width = width.max(rune::text::measure(words, &[], style, None).0 + 2.0 * px);
        }
    }
    let tail = lines.len() - 1;
    let mut table = col().key("compare-record-table").role("table").w(widths.iter().sum());
    for (i, line) in lines.into_iter().enumerate() {
        let mut row = row().role("row").key(format!("compare-record-row-{i}"));
        let style = if i == 0 { rune::TextStyle { weight: 500.0, ..font } } else { font };
        let ink = l.c(if i == 0 { "text-secondary" } else { "text-primary" });
        for (j, (words, width)) in line.into_iter().zip(widths).enumerate() {
            row = row.child(text(words).key(format!("compare-record-{i}-{j}"))
                .role(if i == 0 { "columnheader" } else { "cell" })
                .font(style).color(ink).w(width).px(px).py(py).no_wrap());
        }
        table = table.child(row);
        if i < tail { table = table.child(el().w_full().h(1.0).fill(l.c("border-hairline"))); }
    }
    Some(compare_margin_note(l, "compare-record").pb(l.t.px("space-6"))
        .child(compare_note_heading(l, "YOUR RECORD"))
        .child(col().w_full().min_w(0.0).py(py).scroll_x().child(table)))
}

fn compare_cell_state(slot: &locust_core::compare::CompareSlot, running: bool, failed: bool, interrupted: bool, answer: &str) -> &'static str {
    // App.tsx:5500–5508 sends the actual run's state to CompareView.
    if slot.refused.is_some() { "could not start" }
    else if running { "working" }
    else if failed { "failed" }
    else if interrupted { "interrupted" }
    else if !answer.is_empty() { "done" }
    else { "waiting" }
}

fn focus_column(s: &mut State, id: &str, slot: CompareSlotId) {
    if s.compare.active_id.as_deref() != Some(id)
        || !s.compare.compares.iter().any(|cmp| cmp.compare_id == id && cmp.slots.iter().any(|c| c.slot == slot))
    {
        return;
    }
    let set = s.compare.focused.as_ref().is_some_and(|(focused_id, column)| focused_id == id && *column == slot);
    s.compare.focused = (!set).then(|| (id.to_owned(), slot));
}

fn column_focus_tool(l: &crate::look::controls::Look, cmp: &Compare, slot: CompareSlotId, name: &str, focused: bool) -> El {
    // CompareView.tsx:386–399 and .lc-compare__tool (shell.css:14918–14941).
    let id = cmp.compare_id.clone();
    row().key(format!("compare-focus-{}", slot.as_str()))
        .role("button")
        .label(if focused { "Show every answer".to_owned() } else { format!("Focus on {name}") })
        .help(if focused { "Show every answer side by side." } else { "Give this answer the width. The others stay at the side." })
        .checked(focused).focusable(true)
        .w(24.0).h(24.0).center()
        .radius(crate::look::shape::COMPARE_VIEW_COPY_ANSWER_BUTTON)
        .hover(l.c("hover-surface"))
        .child(crate::look::controls::glyph(l,
            if focused { &crate::look::icons::COLLAPSE } else { &crate::look::icons::EXPAND }, 14.0, Some(l.c("text-muted"))))
        .on_press(move |s: &mut State| focus_column(s, &id, slot))
}

/// A benchmark row's Check passed cell (0.810): "2 of 2" green when every checked run passed, amber otherwise, a dash
/// in no colour for a model none of whose runs was checked.
pub(super) fn check_passed_cell(r: &BenchmarkRow, p: &Palette) -> (String, rune::Color) {
    if r.checked == 0 {
        ("\u{2014}".to_owned(), p.text)
    } else if r.check_passed == r.checked {
        (format!("{} of {}", r.check_passed, r.checked), p.green)
    } else {
        (format!("{} of {}", r.check_passed, r.checked), p.amber)
    }
}

fn render_benchmark_section(s: &State, origin: &Compare, p: &Palette, l: &crate::look::controls::Look) -> El {
    compare_benchmark::section(s, origin, p, l)
}

// ---- Kept tune strip (KeptInstructions.tsx) -------------------------------------------------------------------------

/// App.tsx:10560–10569: name the kept setup rather than listing rival models.
// The existing thread-column caller asks whether the outer recap owns
// this comparison before drawing its old standalone Open button. The
// outer recap now covers every comparison, including an unkept one.
pub(super) fn kept_tune_banner(cmp:&Compare)->Option<String>{
    Some(conversation_comparison_words(cmp))
}

fn tune_banner_words(cmp: &Compare) -> Option<String> {
    let kept = cmp.kept.as_ref()?;
    let slot = cmp.slots.iter().find(|s| s.slot == kept.slot)?;
    let setup = locust_core::compare::named_setup(&slot.route)?;
    let model = slot.route.label.as_deref().and_then(|label| label.split(" · ").next())
        .unwrap_or(&slot.route.model);
    let noun = if cmp.slots.iter().any(|column| column.route.skill.is_some()) { "setups" } else { "sets of instructions" };
    Some(format!("You tried {} {noun} on {model} and kept {setup}.", cmp.slots.len()))
}

/// KeptInstructions.tsx's decisions for one kept tune (3f8b2e0b2), with nothing drawn: what Use would save and its
/// words, whether Combine both edits is offered, which skill is offered, and the cost line beside Note what this
/// tune showed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct KeptTuneOffer {
    pub(super) use_instructions_label: Option<String>,
    /// What Use saves: the combined words once they came back, else the kept setup's (tune.ts `keptInstructions`).
    pub(super) instructions: Option<String>,
    pub(super) combine_label: Option<String>,
    /// The setup it came from, the skill, and whether that setup is the one kept.
    pub(super) skill: Option<(String, locust_core::tune::TuneSkill, bool)>,
    pub(super) skill_replaces: bool,
    pub(super) note_label: String,
    pub(super) note_cost: String,
}

/// shared/tune.ts:75-76 `TUNE_LESSON_COST(model, free)` at 3f8b2e0b2: the side turn's model and what it costs, in
/// one line beside Note what this tune showed.
pub(super) fn tune_lesson_cost(model: &str, free: bool) -> String {
    format!("One side turn on {model} — {}.", if free { "free" } else { "counts against your plan" })
}

/// The kept setup's name and the other's when there are two edits to combine: tune.ts:416-427 `combineSetups` at
/// 3f8b2e0b2, which also wants each edit to change Current's words.
fn tune_combine_names(cmp: &Compare) -> Option<(String, String)> {
    let setups = locust_core::tune::combine_setups(cmp)?;
    Some((setups.kept_name, setups.other_name))
}

/// KeptInstructions.tsx:78-110 at 3f8b2e0b2. `own_instructions` are the teammate's own standing words as saved now;
/// `combined` the words Combine both edits came back with; `own_skills` the teammate's kept skills.
pub(super) fn kept_tune_offer(
    cmp: &Compare,
    teammate_name: &str,
    teammate_runtime: Option<&str>,
    own_instructions: &str,
    combined: Option<&str>,
    own_skills: &[locust_core::tune::PublicTeammateSkill],
) -> Option<KeptTuneOffer> {
    if !locust_core::tune::is_kept_tune(cmp) {
        return None;
    }
    let kept = cmp.kept.as_ref()?.slot;
    let kept_slot = cmp.slots.iter().find(|s| s.slot == kept)?;
    // tune.ts:218-222 `keptInstructions`: the kept column's words, unless they are the teammate's own already; and
    // never Current's, which was only ever tried for this comparison (tuning-never-applies-instructions-by-itself
    // .test.tsx: "offers the kept draft, never an unkept column, Current or another teammate’s words").
    let kept_name = locust_core::compare::setup_name(kept_slot);
    let kept_words = kept_slot
        .route
        .instructions
        .clone()
        .filter(|words| kept_name != "Current" && words.as_str() != own_instructions);
    let instructions = combined.map(str::to_owned).or(kept_words);
    let use_instructions_label = instructions.as_ref().map(|_| {
        if combined.is_some() {
            format!("Use the combined instructions for {teammate_name}")
        } else {
            format!("Use these instructions for {teammate_name}")
        }
    });
    let combine_label = (combined.is_none() && tune_combine_names(cmp).is_some()).then(|| "Combine both edits".to_owned());
    // tune.ts:378-394: the kept setup's skill, or with a setup other than Current kept, the other setup's beside it.
    let offered = locust_core::tune::kept_skill(cmp).map(|sk| (kept_name.clone(), sk, true)).or_else(|| {
        (kept_name != "Current")
            .then(|| locust_core::tune::other_skill(cmp))
            .flatten()
            .map(|(setup, sk)| (setup, sk, false))
    });
    let (skill, skill_replaces) = match offered {
        Some((setup, sk, from_kept)) if locust_core::skill_runtimes::takes_skills(teammate_runtime) => {
            let used_here = own_skills.iter().any(|one| one.name == sk.name && one.compare_id.as_deref() == Some(cmp.compare_id.as_str()));
            let replaces = !used_here && own_skills.iter().any(|one| one.name == sk.name);
            if used_here { (None, false) } else { (Some((setup, sk, from_kept)), replaces) }
        }
        _ => (None, false),
    };
    // KeptInstructions.tsx:87-93: the model the tune ran on, free only for OpenCode's free model ids.
    let route = &cmp.slots.first()?.route;
    let model = locust_core::teammate_tooltip::route_model_name(&route.runtime, &route.model);
    let tail = route.model.rsplit(['-', '/']).next();
    let free = route.runtime == "opencode" && tail.is_some_and(|word| word.eq_ignore_ascii_case("free"));
    Some(KeptTuneOffer {
        use_instructions_label,
        instructions,
        combine_label,
        skill,
        skill_replaces,
        note_label: "Note what this tune showed".to_owned(),
        note_cost: tune_lesson_cost(&model, free),
    })
}

fn check_teammate_route_matches_tune(
    store: &locust_core::store::Store,
    cmp: &Compare,
    teammate_id: &str,
) -> Result<(), String> {
    let (_, _, cur_rt, cur_mdl, cur_acc, _, _) =
        crate::tune_teammate::read_teammate_saved(store, teammate_id)
            .ok_or_else(|| "This teammate could not be read. Nothing was started.".to_owned())?;
    let slot = cmp
        .kept
        .as_ref()
        .and_then(|k| cmp.slots.iter().find(|s| s.slot == k.slot))
        .or_else(|| cmp.slots.first())
        .ok_or_else(|| "No column found on this tune. Nothing was started.".to_owned())?;
    if slot.route.runtime != cur_rt
        || slot.route.model != cur_mdl
        || slot.route.account != cur_acc
    {
        return Err(
            "This teammate’s model or account changed since the tune. Nothing was started.".into(),
        );
    }
    Ok(())
}

/// App.tsx:4989-5002 `useTunedInstructions` at 3f8b2e0b2: the teammate read fresh, its words replaced, or why not.
#[cfg(test)]
pub(super) fn use_tune_instructions(s: &mut State, teammate_id: &str, instructions: &str) -> Result<(), String> {
    let Some(store) = s.data.clone() else { return Err("Locust is not ready. The teammate is unchanged.".into()) };
    save_tune_instructions(&store, teammate_id, instructions, None).map(|_| ())
}

fn save_tune_instructions(store: &crate::store::Store, teammate_id: &str, instructions: &str, expected: Option<&str>) -> Result<bool, String> {
    let entry = locust_core::people::team(store)
        .ok()
        .and_then(|team| team["teammates"].as_array().and_then(|arr| arr.iter().find(|r| r["teammateId"] == teammate_id)).cloned());
    let Some(mut entry) = entry else { return Err("That teammate is no longer available. Nothing was changed.".into()) };
    // The fresh saved words may have changed between the press and this worker.
    if expected.is_some_and(|expected| entry["instructions"].as_str().unwrap_or_default() != expected) {
        return Ok(false);
    }
    entry["instructions"] = serde_json::json!(instructions.trim());
    locust_core::people::save_teammate_id(store, entry)
        .map(|_| true)
        .map_err(|_| "The instructions could not be saved. The teammate is unchanged.".to_owned())
}

/// KeptInstructions.tsx:111-126 at 3f8b2e0b2: the offered skill added to the teammate's own, or why not.
fn use_tune_skill(
    store: &crate::store::Store,
    teammate_id: &str,
    compare_id: &str,
    skill: &locust_core::tune::TuneSkill,
) -> Result<(), String> {
    let Some((tm_name, _, cur_rt, _, _, _, _)) = crate::tune_teammate::read_teammate_saved(store, teammate_id) else {
        return Err("That teammate is no longer available. Nothing was changed.".into());
    };
    if !locust_core::skill_runtimes::takes_skills(Some(&cur_rt)) {
        return Err(format!(
            "{tm_name} no longer runs on an agent that takes skills, so a skill would not reach it. The teammate is unchanged."
        ));
    }
    // Its refusals are written for the person: too many skills, or a list that will not read.
    locust_core::teammate_skills::add(store, teammate_id, skill, Some(compare_id)).map(|_| ())
}

fn tune_side_busy(s: &State) -> bool {
    s.compare.tune_admission.is_some() || s.compare.tune_note_save.is_some() || s.compare.tune_note_mission_id.is_some() || s.compare.tune_combine_mission_id.is_some()
}

fn start_tune_admission(
    s: &mut State, store: crate::store::Store, cmp: &Compare, combine: bool,
    prompt: impl FnOnce(&crate::store::Store) -> Result<String, String> + Send + 'static,
) {
    if tune_side_busy(s) { return }
    let Some(tm_id) = cmp.teammate_id.as_deref() else { return };
    let Some(slot) = cmp.kept.as_ref().and_then(|kept| cmp.slots.iter().find(|slot| slot.slot == kept.slot)) else { return };
    let tm = synthetic_teammate(s, Some(tm_id), &slot.route);
    let folder = active_folder(s);
    let route = slot.route.clone();
    let here = store.clone();
    let id = cmp.compare_id.clone();
    let job = s.compare.file_work.sibling().own_workers();
    job.request((store, cmp.clone(), tm, route, folder), move |(store, cmp, tm, route, folder)| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // Reads only: a kept run that has not finished is said before anything about the teammate (main/index.ts:5639).
            let prompt = prompt(&store)?;
            let tm_id = cmp.teammate_id.as_deref().ok_or("This teammate could not be read. Nothing was started.")?;
            check_teammate_route_matches_tune(&store, &cmp, tm_id)?;
            // The visible lesson may have been saved elsewhere between paint and press.
            if !combine && locust_core::tune_lesson_store::list(&store, Some(tm_id)).iter().any(|lesson| lesson.compare_id == cmp.compare_id) {
                return Err(locust_core::tune::TUNE_LESSON_FALLBACK.into());
            }
            let model = (route.model != "account-default").then(|| route.model.clone());
            let started = locust_core::engine_api::api().send(
                native::Send { teammate: tm, conversation: None, prompt, model, effort: route.effort.clone() },
                Origin { mode: Some(locust_core::approval::Mode::Ask), folder,
                    runtime: Some(route.runtime.clone()), account: Some(route.account.clone()),
                    slot: Some(SlotOrigin {
                        key: format!("{}:{}", if combine { "tune-combine" } else { "tune-note" }, cmp.compare_id),
                        cwd: None, instructions: None, skill: None, sealed: true,
                    }), ..Default::default() },
            )?;
            Ok(started.conversation_id)
        })).unwrap_or_else(|_| Err(if combine { locust_core::tune::TUNE_COMBINE_FALLBACK } else { locust_core::tune::TUNE_LESSON_FALLBACK }.into()))
    });
    s.compare.tune_admission = Some((combine, Admission { store: here, compare_id: id, job }));
}

pub(super) fn start_tune_combine(s: &mut State, cmp: &Compare) {
    if tune_side_busy(s) { return }
    let Some(store) = s.data.clone() else { return };
    let Some(setups) = locust_core::tune::combine_setups(cmp) else {
        s.compare.tune_combine_error = Some("No two edits are available to combine.".into());
        return;
    };
    let ask = cmp.prompt.clone();
    start_tune_admission(s, store, cmp, true, move |_| Ok(locust_core::tune::tune_combine_prompt(&ask, &setups)));
}

const KEPT_RUN_UNFINISHED: &str = "Wait for the kept run to finish first. Nothing was started.";

/// One run's own record, from this profile's ledgers or Electron's; none when it is in neither or cannot be read.
fn recorded_run(store: &crate::store::Store, id: &str) -> Option<ledger::Transcript> {
    if !ledger::safe_id(id) { return None; }
    let leaf = format!("{id}.jsonl");
    let own = store.ledger_dir().ok()?.join(&leaf);
    let path = if own.exists() { own } else { store.electron().join("mission-ledger").join(&leaf) };
    let run = ledger::read_transcript(path);
    (run.error.is_none() && run.metadata.is_some()).then_some(run)
}

/// What a column changed, from its own record: its copy is gone once a column is kept (tune-lessons.ts
/// `columnChangesSummary`). `brought` are the files a Keep put into the project.
fn recorded_changes(run: &ledger::Transcript, brought: &[String]) -> String {
    fn add(items: &[ledger::Item], folder: Option<&str>, said: &mut Vec<String>) {
        use locust_core::activity_entries::{net_entries, unreported};
        let mut lines: Vec<String> = net_entries(items, folder)
            .into_iter()
            .map(|(_, entry)| {
                let path: String = locust_core::path_words::relative_path(&entry.file.path, folder).chars().take(120).collect();
                match entry.row_counts() {
                    Some((added, removed)) => format!("{path} (+{added} -{removed})"),
                    None => path,
                }
            })
            .collect();
        for item in items {
            let ledger::Item::Tool { status, detail, .. } = item else { continue };
            if *status != ledger::Status::Failed && let Some((what, true, _)) = unreported(item) {
                lines.push(what.trim().chars().take(160).collect());
            }
            add(&detail.children, folder, said);
        }
        for line in lines {
            if !line.is_empty() && !said.contains(&line) { said.push(line); }
        }
    }
    let mut said = Vec::new();
    add(&run.items, run.metadata.as_ref().and_then(|meta| meta.cwd.as_deref()), &mut said);
    for path in brought {
        if !said.iter().any(|line| line == path || line.starts_with(&format!("{path} ("))) { said.push(path.clone()); }
    }
    if said.is_empty() { return "no file changes".to_owned(); }
    said.truncate(20);
    said.join(", ")
}

/// The three setups as the lesson's prompt quotes them, each run read from its own record: a kept conversation opened
/// from the sidebar has none of them on screen, and Keep has cleaned their copies up (main/index.ts:5637-5660).
fn tune_note_setups(
    store: &crate::store::Store, cmp: &Compare, measured: &[locust_core::tune::TuneMeasured],
) -> Result<Vec<locust_core::tune::TuneLessonSetup>, String> {
    let kept = cmp.kept.as_ref().ok_or(KEPT_RUN_UNFINISHED)?;
    let mut setups = Vec::new();
    for slot in &cmp.slots {
        let run = slot.mission_ids.last().and_then(|id| recorded_run(store, id));
        if slot.slot == kept.slot && run.as_ref().is_none_or(|run| run.running) {
            return Err(KEPT_RUN_UNFINISHED.into());
        }
        let brought = kept.brought.as_deref().filter(|_| slot.slot == kept.slot).unwrap_or_default();
        setups.push(locust_core::tune::TuneLessonSetup {
            setup: locust_core::compare::setup_name(slot),
            instructions: slot.route.instructions.clone().unwrap_or_default(),
            why: slot.route.why.clone(),
            skill: slot.route.skill.clone(),
            answer: run.as_ref().map(|run| final_text(&run.items)).unwrap_or_default(),
            changes: cmp.changes.then(|| match &run {
                Some(run) => recorded_changes(run, brought),
                None => "its record could not be read, so its file changes are not known".to_owned(),
            }),
            measured: measured.iter().find(|m| m.slot == slot.slot).cloned(),
        });
    }
    Ok(setups)
}

pub(super) fn start_tune_note(s: &mut State, cmp: &Compare) {
    if tune_side_busy(s) { return }
    let Some(store) = s.data.clone() else { return };
    let Some(tm_id) = cmp.teammate_id.as_deref() else { return };
    let Some(kept) = cmp.kept.as_ref().map(|k| k.slot) else { return };
    // The lesson reads the kept run's answer: never one still being written (Electron's handler). What this window has
    // seen of it can say so at once; without that, its record is asked in the worker.
    let kept_run = cmp.slots.iter().find(|slot| slot.slot == kept).and_then(|slot| slot.mission_ids.last());
    if kept_run.is_none_or(|id| s.compare.snapshots.get(id).is_some_and(|snap| snap.running)) {
        s.compare.tune_note_error = Some(KEPT_RUN_UNFINISHED.into());
        return;
    }
    // A TUNE, MEASURED (0.811): each setup's record over every run, as its benchmark shows it, when it was run again.
    let runs_input = benchmark_runs_for(s, cmp);
    let measured = if runs_input.len() > 1 {
        locust_core::tune::tune_measured_of(cmp, &benchmark_rows(&runs_input))
    } else {
        Vec::new()
    };
    let kept_column = cmp.slots.iter().find(|c| c.slot == kept);
    let kept_name = kept_column.map(locust_core::compare::setup_name).unwrap_or_else(|| format!("Column {}", kept.upper()));
    // Electron: the kept setup's words are the teammate's already (Use was pressed), Current aside.
    let kept_instructions = kept_column.and_then(|c| c.route.instructions.clone());
    let tm_id = tm_id.to_owned();
    let ask = cmp.prompt.clone();
    let changed_files = cmp.changes;
    let tuned = cmp.clone();
    start_tune_admission(s, store, cmp, false, move |store| {
        let setups = tune_note_setups(store, &tuned, &measured)?;
        let saved = crate::tune_teammate::read_teammate_saved(store, &tm_id).map(|t| t.1).unwrap_or_default();
        let used_instructions = kept_name != "Current" && kept_instructions.as_deref() == Some(saved.as_str());
        Ok(locust_core::tune::tune_lesson_prompt(&locust_core::tune::TuneLessonPromptInput {
            ask, setups, kept: kept_name, used_instructions, changed_files,
        }))
    });
}

/// KeptInstructions.tsx's own state (3f8b2e0b2), which lives as long as the strip does: App.tsx keys the comparison
/// by `${compareId}:${kept slot}`, so keeping another column starts it afresh.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct KeptOfferState {
    pub(super) for_key: String,
    pub(super) dismissed: bool,
    pub(super) applied: bool,
    pub(super) skill_dismissed: bool,
    pub(super) skill_applied: bool,
    pub(super) problem: Option<String>,
    pub(super) review_open: bool,
    pub(super) skill_review_open: bool,
}

fn kept_offer_key(cmp: &Compare) -> Option<String> {
    Some(format!("{}:{}", cmp.compare_id, cmp.kept.as_ref()?.slot.as_str()))
}

fn kept_offer_mut<'a>(s: &'a mut State, key: &str, scope: Option<&ThreadKeptScope>) -> &'a mut KeptOfferState {
    let state = if let Some(scope) = scope {
        let state = &mut s.compare.thread_kept_offer;
        if state.as_ref().is_none_or(|(conversation, _)| *conversation != scope.conversation) {
            *state = Some((scope.conversation.clone(), KeptOfferState::default()));
        }
        &mut state.as_mut().expect("just mounted the thread offer").1
    } else {
        &mut s.compare.kept_offer
    };
    if state.for_key != key {
        *state = KeptOfferState { for_key: key.to_owned(), ..Default::default() };
    }
    state
}

/// Everything the strip shows, read from the window as it is now. The strip draws from it, and every press reads it
/// again before it acts, so a press that lands after the state moved but before the next frame acts on what is true
/// then, never on what was drawn.
pub(super) struct KeptStrip {
    key: String,
    teammate_id: String,
    name: String,
    own_instructions: String,
    offer: KeptTuneOffer,
    setups: Option<(String, String)>,
    combined: Option<(String, String)>,
    lesson: Option<locust_core::tune::PublicTuneLesson>,
    noting: bool,
    combining: bool,
    note_message: Option<String>,
    combine_message: Option<String>,
    state: KeptOfferState,
    write_busy: bool,
}

impl KeptStrip {
    fn offer_instructions(&self) -> bool {
        !self.state.applied && !self.state.dismissed && self.offer.instructions.is_some()
    }
    fn offer_skill(&self) -> bool {
        !self.state.skill_applied && !self.state.skill_dismissed && self.offer.skill.is_some()
    }
    /// Either side turn holds the other: one at a time on the teammate's route (KeptInstructions.tsx:95).
    fn side_busy(&self) -> bool {
        self.write_busy || self.noting || self.combining
    }
}

#[derive(Clone, PartialEq, Eq)]
struct KeptSourceKey {
    teammate: String,
    profile: std::path::PathBuf,
    electron: std::path::PathBuf,
}

type SavedTuneTeammate = (String, String, String);

fn read_kept_teammate(store: &locust_core::store::Store, id: &str) -> Result<Option<SavedTuneTeammate>, String> {
    let team = locust_core::people::team(store)?;
    Ok(team["teammates"].as_array().and_then(|rows| rows.iter().find(|row| row["teammateId"] == id)).map(|row| (
        row["name"].as_str().unwrap_or("teammate").to_owned(),
        row["instructions"].as_str().unwrap_or("").to_owned(),
        row["route"]["runtime"].as_str().unwrap_or("codex").to_owned(),
    )))
}

struct KnownKept<T> {
    value: Option<T>,
    #[cfg(test)]
    reads: usize,
}
impl<T> Default for KnownKept<T> {
    fn default() -> Self { Self { value: None, #[cfg(test)] reads: 0 } }
}
impl<T: Clone> KnownKept<T> {
    fn land(&mut self, reading: Option<Result<T, String>>, reads: usize) {
        // A missing/corrupt profile or lesson file is not proof that the
        // old teammate, skill or lesson no longer exists.
        if let Some(Ok(value)) = reading { self.value = Some(value); }
        #[cfg(test)] { self.reads = reads; }
        #[cfg(not(test))] let _ = reads;
    }
}

type Skills = Vec<locust_core::tune::PublicTeammateSkill>;
type Lessons = Vec<locust_core::tune::PublicTuneLesson>;
struct KeptSources {
    key: KeptSourceKey,
    teammate: KnownKept<Option<SavedTuneTeammate>>,
    skills: KnownKept<Skills>,
    lessons: KnownKept<Lessons>,
}

struct KeptSourceWorker {
    key: KeptSourceKey,
    teammate: crate::draw_cache::DiskValue<Option<Result<Option<SavedTuneTeammate>, String>>>,
    skills: crate::draw_cache::DiskValue<Option<Result<Skills, String>>>,
    lessons: crate::draw_cache::DiskValue<Option<Result<Lessons, String>>>,
}
struct KeptSourceReceipt {
    key: KeptSourceKey,
    teammate: Option<Result<Option<SavedTuneTeammate>, String>>,
    skills: Option<Result<Skills, String>>,
    lessons: Option<Result<Lessons, String>>,
    reads: [usize; 3],
}

impl KeptSourceKey {
    fn for_teammate(store: &locust_core::store::Store, teammate: &str) -> Self {
        Self { teammate: teammate.to_owned(), profile: store.root().to_owned(), electron: store.electron().to_owned() }
    }

    fn matches(&self, store: &locust_core::store::Store, teammate: &str) -> bool {
        self.teammate == teammate && self.profile == store.root() && self.electron == store.electron()
    }
}

/// App.tsx:10517–10533 / compareRows.ts:43–45: find the tune through any
/// recorded turn of the conversation on screen, never the last Compare page.
fn shown_comparison(s: &State) -> Option<(&str, &Compare)> {
    if !crate::pages::is(s, crate::pages::Page::Conversation) || s.compare.compares.is_empty() {
        return None;
    }
    let pane = s.ledger.as_ref().filter(|pane| !pane.loading)?;
    let conversation = pane.conversation.conversation_id.as_deref()?;
    let belongs = |id: &String| {
        id == conversation || id == &pane.snapshot.tip
            || pane.snapshot.turn_metas.iter().any(|meta| &meta.mission_id == id)
    };
    // comparisonOf takes the first belonging comparison, not the first kept
    // one. Borrow these IDs so a long conversation's paint copies no strings.
    let compare = s.compare.compares.iter().find(|cmp| {
        cmp.slots.iter().any(|slot| slot.mission_ids.iter().chain(&slot.retried).any(belongs))
    })?;
    Some((conversation,compare))
}

fn shown_kept_tune(s: &State) -> Option<(&str, &Compare)> {
    shown_comparison(s).filter(|(_,compare)|locust_core::tune::is_kept_tune(compare))
}

/// App.tsx:10485–10509. Keep the recap distinct from the subsequent tune offer.
fn conversation_comparison_words(cmp:&Compare)->String {
    let Some(kept)=cmp.kept.as_ref() else {
        return "This answer is one column of a comparison you have not kept an answer from yet.".into();
    };
    let mut words=tune_banner_words(cmp).unwrap_or_else(|| {
        let others=cmp.slots.iter().filter(|column|column.slot!=kept.slot).map(|column|compare_route_name(&column.route)).collect::<Vec<_>>();
        format!("Compared with {}.",others.join(" and "))
    });
    if let Some(files)=&kept.brought {
        if files.is_empty() {
            words.push_str(" It changed nothing, so nothing came into your folder.");
        }else{
            let fact=if files.len()==1 {files[0].clone()}else{format!("{} files",files.len())};
            words.push_str(&format!(" Its changes came into your folder: {fact}."));
        }
    }
    words
}

#[derive(Clone, PartialEq, Eq)]
struct ThreadKeptScope {
    conversation: String,
    compare: String,
    kept: CompareSlotId,
    profile: KeptSourceKey,
}

// KeptInstructions.tsx:95,111–126,174–188,214–217,234–254:
// the saving request shares one busy state across all of this strip's
// controls until its own answer. A different mounted tune owns another state.
enum KeptWriteKind { Instructions, Skill, RemoveLesson(String) }

struct KeptWrite {
    key: String,
    scope: Option<ThreadKeptScope>,
    profile: KeptSourceKey,
    visit: u64,
    compare: String,
    kind: KeptWriteKind,
    job: Latest<Result<bool, String>>,
    fallback: &'static str,
}

fn kept_write_busy(s: &State, key: &str, _scope: Option<&ThreadKeptScope>) -> bool {
    s.compare.kept_writes.iter().any(|write| write.key == key
        && s.data.as_ref().is_some_and(|store| write.profile.matches(store, &write.profile.teammate)))
}

fn start_kept_write(
    s: &mut State, now: &KeptStrip, compare: &str, scope: Option<&ThreadKeptScope>,
    kind: KeptWriteKind, fallback: &'static str,
    work: impl FnOnce(&crate::store::Store) -> Result<bool, String> + Send + 'static,
) {
    if kept_write_busy(s, &now.key, scope) || (scope.is_none() &&
        (s.compare.active_id.as_deref() != Some(compare) || !crate::pages::is(s, crate::pages::Page::Compare))) { return; }
    let Some(store) = s.data.clone() else { return };
    let profile = KeptSourceKey::for_teammate(&store, &now.teammate_id);
    kept_offer_mut(s, &now.key, scope).problem = None;
    let job = s.compare.file_work.sibling().own_workers();
    #[cfg(test)]
    let gate = s.compare.kept_write_gate.take();
    job.request(store, move |store| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            if let Some(gate) = gate { gate(); }
            work(&store)
        })).unwrap_or_else(|_| Err(fallback.into()))
    });
    s.compare.kept_writes.push(KeptWrite {
        key: now.key.clone(), scope: scope.cloned(), profile, visit: s.page_visit,
        compare: compare.to_owned(), kind, job, fallback,
    });
}

fn poll_kept_writes(s: &mut State) -> bool {
    let mut changed = false;
    for write in std::mem::take(&mut s.compare.kept_writes) {
        if write.job.is_pending() {
            s.compare.kept_writes.push(write);
            continue;
        }
        changed = true;
        let answer = write.job.take().unwrap_or_else(|| Err(write.fallback.into()));
        let same_profile = s.data.as_ref().is_some_and(|store| write.profile.matches(store, &write.profile.teammate));
        // This is a durable change to the original lesson, not a notice in
        // the current strip. A successful removal clears the matching
        // fallback cache even if the strip was unmounted before its answer.
        if same_profile && let (KeptWriteKind::RemoveLesson(lesson_id), Ok(true)) = (&write.kind, &answer) {
            if s.compare.tune_note_saved.as_ref().is_some_and(|one| &one.lesson_id == lesson_id) {
                s.compare.tune_note_saved = None;
            }
            if s.compare.tune_note_compare_id.as_deref() == Some(write.compare.as_str()) {
                s.compare.tune_note_status = None;
                s.compare.tune_note_error = None;
            }
        }
        let still_here = same_profile
            && s.page_visit == write.visit
            && match &write.scope {
                Some(scope) => shown_kept_tune(s).is_some_and(|(conversation, cmp)| conversation == scope.conversation
                    && cmp.compare_id == write.compare && kept_offer_key(cmp).as_deref() == Some(write.key.as_str())),
                None => crate::pages::is(s, crate::pages::Page::Compare)
                    && s.compare.active_id.as_deref() == Some(&write.compare)
                    && s.compare.compares.iter().any(|cmp| cmp.compare_id == write.compare
                        && kept_offer_key(cmp).as_deref() == Some(write.key.as_str())),
            };
        if !still_here { continue; }
        let scope = write.scope.as_ref();
        match (write.kind, answer) {
            (KeptWriteKind::Instructions, Ok(true)) => kept_offer_mut(s, &write.key, scope).applied = true,
            (KeptWriteKind::Skill, Ok(true)) => kept_offer_mut(s, &write.key, scope).skill_applied = true,
            (KeptWriteKind::RemoveLesson(_), Ok(true)) => {},
            (_, Err(why)) => kept_offer_mut(s, &write.key, scope).problem = Some(why),
            (_, Ok(false)) => {}
        }
    }
    changed
}

fn kept_scope_press<F>(scope: Option<&ThreadKeptScope>, action: F) -> impl Fn(&mut State) + 'static + use<F>
where F: Fn(&mut State, Option<&ThreadKeptScope>) + 'static
{
    let scope = scope.cloned();
    move |s| {
        if let Some(scope) = &scope {
            let Some((conversation, compare)) = shown_kept_tune(s) else { return };
            if conversation != scope.conversation || compare.compare_id != scope.compare
                || compare.kept.as_ref().is_none_or(|kept| kept.slot != scope.kept)
                || !s.data.as_ref().zip(compare.teammate_id.as_deref()).is_some_and(|(store, id)| scope.profile.matches(store, id))
            {
                return;
            }
        }
        action(s, scope.as_ref());
    }
}

/// The conversation band sits outside the thread scroller, like App.tsx:10517–10535.
pub(super) fn kept_in_conversation(s: &State, p: &Palette) -> Option<El> {
    let (conversation, cmp) = shown_comparison(s)?;
    let l = crate::look::controls::Look::of(p);
    // App.tsx:10500–10515: the comparison recap is the band before the offer.
    let words = conversation_comparison_words(cmp);
    let id = cmp.compare_id.clone();
    let link = "Open the comparison";
    let caption = type_::BODY;
    let banner = row().key("thread-kept-tune").w_full().items_baseline()
        .px(l.t.px("space-6")).py(l.t.px("space-4")).gap(l.t.px("space-3"))
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(text(words).key("thread-kept-tune-said").font(caption).color(l.c("text-muted")).min_w(0.0).shrink().wrap())
        .child(row().key("open-thread-comparison").role("button").label(link).focusable(true).shrink_weight(0.0)
            .child(text(link).font(caption).color(l.c("text-primary"))
                .spans(vec![rune::Span::new(0, link.len()).underline(l.c("lime-border"))]).a11y_hidden())
            .on_press(move |s: &mut State| {
                if shown_comparison(s).is_some_and(|(_, cmp)| cmp.compare_id == id) {
                    sidebar::open_comparison(s, &id);
                }
            }));
    let strip = locust_core::tune::is_kept_tune(cmp).then(||s.data.as_ref().zip(cmp.teammate_id.as_deref())).flatten().and_then(|(store, teammate)| {
        let scope = ThreadKeptScope {
            conversation: conversation.to_owned(),
            compare: cmp.compare_id.clone(),
            kept: cmp.kept.as_ref()?.slot,
            profile: KeptSourceKey::for_teammate(store, teammate),
        };
        Some(render_kept_tune_at(s, cmp, &l, Some(&scope)))
    });
    Some(col().w_full().shrink_weight(0.0).child(banner).children(strip))
}

/// App.tsx:2074–2080,10517–10531: both mounted strips use the saved roster,
/// skills, and lesson state sampled in poll, never read in the view.
pub(super) fn poll_kept_sources(s: &mut State) -> bool { poll_kept_sources_impl(s, true) }

fn poll_kept_sources_impl(s: &mut State, request: bool) -> bool {
    let changed = poll_kept_writes(s);
    // A disclosure or dismissal belongs to this mount, not the same tune
    // reached from another conversation or the Compare view.
    let dismiss_mount = s.compare.thread_kept_offer.as_ref().is_some_and(|(shown, _)| {
        shown_kept_tune(s).is_none_or(|(current, _)| shown != current)
    });
    if dismiss_mount { s.compare.thread_kept_offer = None; }
    let active = if crate::pages::is(s, crate::pages::Page::Compare) {
        s.compare.active_id.as_deref()
            .and_then(|id| s.compare.compares.iter().find(|cmp| cmp.compare_id == id))
            .filter(|cmp| locust_core::tune::is_kept_tune(cmp))
    } else {
        shown_kept_tune(s).map(|(_, compare)| compare)
    }.and_then(|cmp| cmp.teammate_id.clone());
    let Some((id, store)) = active.as_deref().zip(s.data.as_ref()) else {
        if s.compare.kept_read_asked.take().is_some() {
            s.compare.kept_read_job.cancel();
            s.compare.kept_read_worker = Default::default();
        }
        return s.compare.kept_sources.take().is_some() || dismiss_mount || changed;
    };
    let key = KeptSourceKey::for_teammate(store, id);
    let needs = s.compare.kept_read_asked.as_ref() != Some(&key);
    if needs {
        s.compare.kept_sources = Some(KeptSources { key: key.clone(), teammate: Default::default(), skills: Default::default(), lessons: Default::default() });
    }
    let mut landed = false;
    if !changed && let Some(answer) = s.compare.kept_read_job.take()
        && answer.key == key
    {
        let cache = s.compare.kept_sources.as_mut().expect("the currently displayed kept tune");
        cache.teammate.land(answer.teammate, answer.reads[0]);
        cache.skills.land(answer.skills, answer.reads[1]);
        cache.lessons.land(answer.lessons, answer.reads[2]);
        landed = true;
    }
    // The write result is newer than an in-flight display read. Supersede
    // it and always bring back the worker's latest checked sources then.
    if needs || changed || (request && !landed && !s.compare.kept_read_job.is_pending()) {
        s.compare.kept_read_asked = Some(key.clone());
        let store = store.clone();
        let worker = s.compare.kept_read_worker.clone();
        #[cfg(test)]
        let gate = s.compare.kept_read_gate.take();
        #[cfg(test)] { s.compare.kept_read_requested += 1; }
        s.compare.kept_read_job.request_opt(key, move |key| {
            let mut worker = worker.lock().unwrap_or_else(|err| err.into_inner());
            let reset = worker.as_ref().is_none_or(|cache| cache.key != key);
            if reset { *worker = Some(KeptSourceWorker { key: key.clone(), teammate: Default::default(), skills: Default::default(), lessons: Default::default() }); }
            let cache = worker.as_mut().expect("scope of this kept read");
            let id = &key.teammate;
            let refreshed = cache.teammate.refresh(&crate::draw_cache::profile_paths(&store, "teammates.json"), || Some(read_kept_teammate(&store, id)))
                | cache.skills.refresh(&crate::draw_cache::profile_paths(&store, "teammate-skills/skills.json"), || Some(locust_core::teammate_skills::list_checked(&store, Some(id))))
                | cache.lessons.refresh(&crate::draw_cache::profile_paths(&store, crate::draw_cache::LESSONS_FILE), || Some(locust_core::tune_lesson_store::list_checked(&store, Some(id))));
            #[cfg(test)]
            if let Some(gate) = gate { gate(); }
            (needs || changed || reset || refreshed).then(|| KeptSourceReceipt {
                key, teammate: cache.teammate.value().clone(), skills: cache.skills.value().clone(), lessons: cache.lessons.value().clone(),
                #[cfg(test)] reads: [cache.teammate.reads, cache.skills.reads, cache.lessons.reads],
                #[cfg(not(test))] reads: [0; 3],
            })
        });
    }
    changed | dismiss_mount | landed | needs
}

#[cfg(test)]
pub(super) fn poll_kept_sources_test(s: &mut State) -> bool {
    let mut changed = poll_kept_sources(s);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        while s.compare.kept_read_job.is_pending() {
            assert!(std::time::Instant::now() < deadline, "kept display reader did not answer");
            std::thread::yield_now();
        }
        // A write may have answered while the display read was held. Its
        // forced replacement must land too, not be mistaken for a stable look.
        let requested = s.compare.kept_read_requested;
        changed |= poll_kept_sources_impl(s, false);
        if requested == s.compare.kept_read_requested && !s.compare.kept_read_job.is_pending() { return changed; }
        assert!(std::time::Instant::now() < deadline, "replacement kept source did not answer");
    }
}

#[cfg(test)]
fn kept_strip_now(s: &State, cmp: &Compare) -> Option<KeptStrip> {
    kept_strip_drawn(s, cmp, None)
}

fn kept_strip_drawn(s: &State, cmp: &Compare, scope: Option<&ThreadKeptScope>) -> Option<KeptStrip> {
    let id = cmp.teammate_id.as_deref()?;
    let sources = s.compare.kept_sources.as_ref()?;
    if !sources.key.matches(s.data.as_ref()?, id) { return None; }
    kept_strip_from(s, cmp, sources.teammate.value.as_ref()?.as_ref()?, sources.skills.value.as_deref()?, sources.lessons.value.as_deref()?, scope)
}

fn kept_strip_from(
    s: &State, cmp: &Compare, (name, own_instructions, runtime): &SavedTuneTeammate,
    skills: &[locust_core::tune::PublicTeammateSkill], lessons: &[locust_core::tune::PublicTuneLesson],
    scope: Option<&ThreadKeptScope>,
) -> Option<KeptStrip> {
    let key = kept_offer_key(cmp)?;
    let teammate_id = cmp.teammate_id.clone()?;
    let combined = (s.compare.tune_combine_compare_id.as_deref() == Some(cmp.compare_id.as_str()))
        .then(|| s.compare.tune_combine_instructions.clone().map(|words| (words, s.compare.tune_combine_note.clone().unwrap_or_default())))
        .flatten();
    let offer = kept_tune_offer(cmp, name, Some(runtime), own_instructions, combined.as_ref().map(|c| c.0.as_str()), skills)?;
    let noted_here = s.compare.tune_note_compare_id.as_deref() == Some(cmp.compare_id.as_str());
    // App.tsx passes the stored lesson of this comparison; until it reads, the one the side turn just kept.
    let lesson = lessons.iter()
        .find(|one| one.compare_id == cmp.compare_id)
        .cloned()
        .or_else(|| noted_here.then(|| s.compare.tune_note_saved.clone()).flatten());
    let combined_here = s.compare.tune_combine_compare_id.as_deref() == Some(cmp.compare_id.as_str());
    let state = if let Some(scope) = scope {
        s.compare.thread_kept_offer.as_ref()
            .filter(|(conversation, _)| *conversation == scope.conversation)
            .map(|(_, state)| state)
    } else {
        Some(&s.compare.kept_offer)
    }.filter(|state| state.for_key == key).cloned().unwrap_or_default();
    let write_busy = kept_write_busy(s, &key, scope);
    Some(KeptStrip {
        key,
        teammate_id,
        name: name.clone(),
        own_instructions: own_instructions.clone(),
        offer,
        setups: tune_combine_names(cmp),
        combined,
        lesson,
        noting: s.compare.tune_note_mission_id.is_some() || s.compare.tune_note_save.is_some() || s.compare.tune_admission.as_ref().is_some_and(|(combine, _)| !*combine),
        combining: s.compare.tune_combine_mission_id.is_some() || s.compare.tune_admission.as_ref().is_some_and(|(combine, _)| *combine),
        note_message: noted_here.then(|| s.compare.tune_note_error.clone().or_else(|| s.compare.tune_note_status.clone())).flatten(),
        combine_message: combined_here.then(|| s.compare.tune_combine_error.clone()).flatten(),
        state,
        write_busy,
    })
}

/// The mounted offer guards stale frame presses; any disk proof for a
/// durable write belongs to that write's worker, not this UI callback.
fn kept_strip_of(s: &State, compare_id: &str, scope: Option<&ThreadKeptScope>) -> Option<KeptStrip> {
    let cmp = s.compare.compares.iter().find(|c| c.compare_id == compare_id)?;
    kept_strip_drawn(s, cmp, scope)
}

/// `.lc-ghostbutton` (shell.css:11272-11289 at 3f8b2e0b2): 32 high, padded 0/15, the strong edge round nothing, 14
/// secondary; under the pointer the strong wash and the hover edge. `disabled` is the `<button disabled>` it is. Its
/// edge is inside its 32 and outside its padding (`box-sizing: border-box`, shell.css:10-14).
fn tune_ghost(l: &crate::look::controls::Look, key: &str, label: &str, disabled: bool) -> El {
    let button = crate::look::controls::ghost_button(l, label)
        .key(key.to_owned())
        .border_layout()
        .hover(l.c("hover-surface-strong"))
        .hover_border(l.c("hover-border"))
        .disabled(disabled);
    if disabled { button.cursor(rune::Cursor::Default).hit() } else { button }
}

/// `.lc-tuneoffer__say` (shell.css:25063): one sentence, `flex: 1 1 320px; min-width: 0`.
fn tune_say(l: &crate::look::controls::Look, key: &str, words: String, status: bool) -> El {
    let say = col()
        .key(key.to_owned())
        .w(320.0)
        .grow(1.0)
        .shrink()
        .child(text(words.clone()).key(format!("{key}-words")).font(l.ty.control).color(l.c("text-secondary")).w_full().wrap());
    if status { say.role("status").label(words) } else { say }
}

/// `.lc-tuneoffer__review` (shell.css:25065-25067): a disclosure on its own line in 13 muted; open, the words in mono
/// primary, padded 6 in a hairline box on the raised fill, 4 below the summary.
fn tune_review(l: &crate::look::controls::Look, key: &str, summary: &str, open: bool, words: String, toggle: impl Fn(&mut State) + 'static) -> El {
    let t = l.t;
    // shell.css:24–29,25065–25067 inherit the unitless prose leading.
    let review_type = type_::BODY;
    let head = row()
        .key(format!("{key}-summary"))
        .self_start()
        .gap(4.0)
        .center_y()
        .role("button")
        .label(summary.to_owned())
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .cursor(rune::Cursor::Pointer)
        .child(text(if open { "▾" } else { "▸" }).font(review_type).color(l.c("text-muted")).a11y_hidden())
        .child(text(summary.to_owned()).font(review_type).color(l.c("text-muted")))
        .on_press(toggle);
    let mut review = col().key(key.to_owned()).w_full().child(head);
    if open {
        review = review.child(
            col()
                .key(format!("{key}-words"))
                .w_full()
                .mt(t.px("space-2"))
                .padding(t.px("space-3"))
                .radius(t.px("radius-control"))
                .border(1.0, l.c("border-hairline"))
                .border_layout()
                .fill(l.c("bg-raised"))
                .child(text(words).font(review_type.mono()).color(l.c("text-primary")).w_full().wrap_anywhere()),
        );
    }
    review
}

/// `.lc-tuneoffer__lesson, .lc-tuneoffer__note-row` (shell.css:25069): a line of its own, wrapping, ends apart.
fn tune_line(l: &crate::look::controls::Look, key: &str) -> El {
    let t = l.t;
    row().key(key.to_owned()).w_full().flex_wrap().center_y().justify_between().gaps(t.px("space-2"), t.px("space-3"))
}

/// `.lc-tuneoffer__note` (shell.css:25072): a status line of its own in 13 muted.
fn tune_note_said(l: &crate::look::controls::Look, key: &str, words: String) -> El {
    text(words.clone()).key(key.to_owned()).font(l.ty.body).color(l.c("text-muted")).w_full().wrap().role("status").label(words)
}

/// KeptInstructions.tsx at 3f8b2e0b2, as `.lc-tuneoffer` (shell.css:25062): one wrapping row under the bar, 4 by 6
/// apart, padded 6/16, a hairline below it, in 14 secondary. Keeping a setup saves nothing: the kept words, the
/// skill, a side turn to note what the tune showed and one to combine both edits are each offered, and each runs
/// only when its own button is pressed.
fn render_kept_tune_strip(s: &State, cmp: &Compare, _p: &Palette, l: &crate::look::controls::Look) -> El {
    render_kept_tune_at(s, cmp, l, None)
}

fn render_kept_tune_at(s: &State, cmp: &Compare, l: &crate::look::controls::Look, scope: Option<&ThreadKeptScope>) -> El {
    let t = l.t;
    let Some(now) = kept_strip_drawn(s, cmp, scope) else { return col() };
    let cid = cmp.compare_id.clone();
    let key = now.key.clone();
    let name = now.name.clone();
    let mut strip = row()
        .key(if scope.is_some() { "thread-kept-instructions" } else { "compare-kept-tune" })
        .w_full()
        .flex_wrap()
        .center_y()
        .gaps(t.px("space-2"), t.px("space-3"))
        .py(t.px("space-3"))
        .px(t.px("space-6"))
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
        .border_layout();

    if now.state.applied {
        strip = strip.child(tune_say(l, "tune-applied", "These instructions take effect from the next turn. You can edit them in Edit teammate.".into(), true).flex_basis(320.0));
    }
    if now.offer_instructions() {
        let words = now.offer.instructions.clone().unwrap_or_default();
        let say = match (&now.combined, &now.setups) {
            (Some((_, note)), Some((kept, other))) => format!("Combined {kept} with {other}: {note}"),
            _ => format!("The setup you kept uses different instructions from {name}’s own."),
        };
        strip = strip.child(tune_say(l, "tune-offer-say", say, false).flex_basis(320.0));
        let use_label = now.offer.use_instructions_label.clone().unwrap_or_default();
        let (drawn_key, drawn_words, drawn_own) = (key.clone(), words.clone(), now.own_instructions.clone());
        let use_cid = cid.clone();
        let use_btn = tune_ghost(l, "tune-use-instructions", &use_label, now.write_busy).on_press(kept_scope_press(scope, move |s: &mut State, scope| {
            // A press acts only on the words still offered, over the teammate's words still as they were drawn: a
            // second press, combined words that came back since, or newer words saved in Edit teammate stop it.
            let Some(now) = kept_strip_of(s, &use_cid, scope) else { return };
            if now.key != drawn_key
                || !now.offer_instructions()
                || now.offer.instructions.as_deref() != Some(drawn_words.as_str())
                || now.own_instructions != drawn_own
            {
                return;
            }
            let (teammate, words, expected) = (now.teammate_id.clone(), drawn_words.clone(), drawn_own.clone());
            start_kept_write(s, &now, &use_cid, scope, KeptWriteKind::Instructions,
                "The instructions could not be saved. The teammate is unchanged.",
                move |store| save_tune_instructions(store, &teammate, &words, Some(&expected)));
        }));
        let (not_key, not_cid) = (key.clone(), cid.clone());
        let not_now = tune_ghost(l, "tune-not-now", "Not now", now.write_busy).on_press(kept_scope_press(scope, move |s: &mut State, scope| {
            if kept_strip_of(s, &not_cid, scope).is_some_and(|now| now.key == not_key && !now.write_busy) {
                kept_offer_mut(s, &not_key, scope).dismissed = true;
            }
        }));
        strip = strip.child(row().key("tune-actions").shrink_weight(0.0).gap(t.px("space-2")).child(use_btn).child(not_now));
        let shown = if words.is_empty() { "No standing instructions.".to_owned() } else { words };
        let review_key = key.clone();
        strip = strip.child(tune_review(l, "tune-review", "Review the instructions", now.state.review_open, shown, kept_scope_press(scope, move |s: &mut State, scope| {
            let state = kept_offer_mut(s, &review_key, scope);
            state.review_open = !state.review_open;
        })));
    }
    if now.state.skill_applied {
        strip = strip.child(tune_say(l, "tune-skill-applied", format!("{name} has this skill from the next turn. You can remove it in Edit teammate."), true).flex_basis(320.0));
    }
    if now.offer_skill()
        && let Some((setup, skill, from_kept)) = now.offer.skill.clone()
    {
        let mut say = if from_kept {
            format!("The setup you kept adds a skill, {}.", skill.name)
        } else {
            format!("{setup} added a skill, {}, which can go beside the setup you kept.", skill.name)
        };
        if now.offer.skill_replaces {
            say.push_str(&format!(" It replaces the skill of that name {name} has."));
        }
        strip = strip.child(tune_say(l, "tune-skill-say", say, false).flex_basis(320.0));
        let (drawn_key, drawn_skill, skill_cid) = (key.clone(), skill.clone(), cid.clone());
        let use_skill = tune_ghost(l, "tune-use-skill", &format!("Use this skill for {name}"), now.write_busy).on_press(kept_scope_press(scope, move |s: &mut State, scope| {
            let Some(now) = kept_strip_of(s, &skill_cid, scope) else { return };
            if now.key != drawn_key || !now.offer_skill() || now.offer.skill.as_ref().map(|o| &o.1) != Some(&drawn_skill) {
                return;
            }
            let (teammate, cid, skill) = (now.teammate_id.clone(), skill_cid.clone(), drawn_skill.clone());
            start_kept_write(s, &now, &skill_cid, scope, KeptWriteKind::Skill,
                "That skill could not be saved. The teammate is unchanged.",
                move |store| {
                    // The offer was for a not-yet-used tune skill, and can
                    // disappear while this request is out. Refuse an unknown list.
                    let skills = locust_core::teammate_skills::list_checked(store, Some(&teammate))
                        .map_err(|_| "That skill could not be saved. The teammate is unchanged.".to_owned())?;
                    if skills.iter().any(|one| one.name == skill.name && one.compare_id.as_deref() == Some(cid.as_str())) { return Ok(false); }
                    use_tune_skill(store, &teammate, &cid, &skill).map(|_| true)
                });
        }));
        let (not_key, not_cid) = (key.clone(), cid.clone());
        let not_now = tune_ghost(l, "tune-skill-not-now", "Not now", now.write_busy).on_press(kept_scope_press(scope, move |s: &mut State, scope| {
            if kept_strip_of(s, &not_cid, scope).is_some_and(|now| now.key == not_key && !now.write_busy) {
                kept_offer_mut(s, &not_key, scope).skill_dismissed = true;
            }
        }));
        strip = strip.child(row().key("tune-skill-actions").shrink_weight(0.0).gap(t.px("space-2")).child(use_skill).child(not_now));
        let review_key = key.clone();
        strip = strip.child(tune_review(
            l,
            "tune-skill-review",
            "Review the skill",
            now.state.skill_review_open,
            locust_core::tune::skill_review(&skill),
            kept_scope_press(scope, move |s: &mut State, scope| {
                let state = kept_offer_mut(s, &review_key, scope);
                state.skill_review_open = !state.skill_review_open;
            }),
        ));
    }

    let busy = now.side_busy();
    let combine_btn = (now.setups.is_some() && now.combined.is_none()).then(|| {
        let combine_cid = cid.clone();
        let label = if now.combining { "Combining the two edits…" } else { "Combine both edits" };
        tune_ghost(l, "tune-combine-edits", label, busy).on_press(kept_scope_press(scope, move |s: &mut State, scope| {
            let Some(cmp) = s.compare.compares.iter().find(|c| c.compare_id == combine_cid).cloned() else { return };
            let Some(now) = kept_strip_drawn(s, &cmp, scope) else { return };
            if now.side_busy() || now.setups.is_none() || now.combined.is_some() {
                return;
            }
            kept_offer_mut(s, &now.key, scope).problem = None;
            s.compare.tune_combine_compare_id = Some(combine_cid.clone());
            s.compare.tune_combine_instructions = None;
            s.compare.tune_combine_note = None;
            s.compare.tune_combine_error = None;
            start_tune_combine(s, &cmp);
        }))
    });
    let cost = || text(now.offer.note_cost.clone()).key("tune-cost").font(l.ty.body).color(l.c("text-muted")).grow(1.0).shrink().flex_basis(280.0).min_w(0.0).wrap();
    let combine_said = now.combine_message.clone().map(|words| tune_note_said(l, "tune-combine-message", words));
    if let Some(lesson) = now.lesson.clone() {
        let (remove_cid, lesson_id) = (cid.clone(), lesson.lesson_id.clone());
        let remove = tune_ghost(l, "tune-lesson-remove", "Remove", busy).on_press(kept_scope_press(scope, move |s: &mut State, scope| {
            let Some(now) = kept_strip_of(s, &remove_cid, scope) else { return };
            if now.side_busy() || now.lesson.as_ref().map(|one| one.lesson_id.as_str()) != Some(lesson_id.as_str()) {
                return;
            }
            let lesson_id = lesson_id.clone();
            let teammate_id = now.teammate_id.clone();
            let compare_id = remove_cid.clone();
            start_kept_write(s, &now, &remove_cid, scope, KeptWriteKind::RemoveLesson(lesson_id.clone()),
                "That tune lesson could not be removed. Your lessons are unchanged.",
                move |store| {
                    let lessons = locust_core::tune_lesson_store::list_checked(store, Some(&teammate_id))
                        .map_err(|_| "That tune lesson could not be removed. Your lessons are unchanged.".to_owned())?;
                    if !lessons.iter().any(|one| one.lesson_id == lesson_id && one.compare_id == compare_id) { return Ok(false); }
                    locust_core::tune_lesson_store::remove(store, &lesson_id)
                      .map_err(|_| "That tune lesson could not be removed. Your lessons are unchanged.".into())
                });
        }));
        let line = locust_core::tune::tune_lesson_line(&lesson.when, &lesson.r#do);
        strip = strip.child(
            tune_line(l, "tune-lesson")
                .role("status")
                .child(text(line).key("tune-saved-lesson").font(l.ty.control).color(l.c("text-primary")).grow(1.0).shrink().flex_basis(280.0).min_w(0.0).wrap_anywhere())
                .child(remove),
        );
        if let Some(combine) = combine_btn {
            let mut row = tune_line(l, "tune-note-row").child(cost()).child(combine);
            if let Some(said) = combine_said {
                row = row.child(said);
            }
            strip = strip.child(row);
        }
    } else {
        let note_cid = cid.clone();
        let label = if now.noting { "Noting what this tune showed…" } else { now.offer.note_label.as_str() };
        let note = tune_ghost(l, "tune-note-lesson", label, busy).on_press(kept_scope_press(scope, move |s: &mut State, scope| {
            let Some(cmp) = s.compare.compares.iter().find(|c| c.compare_id == note_cid).cloned() else { return };
            let Some(now) = kept_strip_drawn(s, &cmp, scope) else { return };
            if now.side_busy() || now.lesson.is_some() {
                return;
            }
            kept_offer_mut(s, &now.key, scope).problem = None;
            s.compare.tune_note_compare_id = Some(note_cid.clone());
            s.compare.tune_note_saved = None;
            s.compare.tune_note_status = None;
            s.compare.tune_note_error = None;
            start_tune_note(s, &cmp);
        }));
        let mut row = tune_line(l, "tune-note-row").child(cost()).child(note);
        if let Some(combine) = combine_btn {
            row = row.child(combine);
        }
        if let Some(words) = now.note_message.clone() {
            row = row.child(tune_note_said(l, "tune-note-message", words));
        }
        if let Some(said) = combine_said {
            row = row.child(said);
        }
        strip = strip.child(row);
    }
    if let Some(problem) = now.state.problem.clone() {
        // `.lc-tone-red` (shell.css:19023): the red text, said at once.
        strip = strip.child(text(problem.clone()).key("tune-problem").font(l.ty.control).color(l.c("red-text")).wrap().role("alert").label(problem));
    }
    strip
}

#[cfg(test)]
#[path = "compare_view_ported_tests.rs"]
mod compare_view_ported_tests;
#[cfg(test)]
#[path = "judge_scorecard_tests.rs"]
mod judge_scorecard_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use locust_core::compare::{CompareKept, CompareSlot};
    use locust_core::tune::TuneSkill;

    #[test]
    fn admitted_compare_ask_keeps_the_draft_sent_and_shows_each_missing_receipt() {
        let root = std::env::temp_dir().join(format!("locust-compare-ask-missing-{}", locust_core::invariants::unique_nanos()));
        std::fs::create_dir_all(&root).unwrap();
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let cmp_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
        let cmp = cmp_store.create(CreateCompareInput {
            teammate_id: None, prompt: "Read this".into(),
            routes: vec![CompareRoute::new("codex", "a"), CompareRoute::new("codex", "b")],
            changes: false, changes_in: None, blind: false, base: None, rerun_of: None,
        }).unwrap();
        let mut s = State::default();
        s.data = Some(store.clone());
        s.compare.active_id = Some(cmp.compare_id.clone());
        s.compare.compares = vec![cmp];
        let file = store.root().join("compares.json");
        let mut calls = 0;
        // Receipt arrives from engine after admission, index.ts:7988–7991.
        // Sacrifice the fake store before add_turn; no real providers or global hooks.
        let answer = ask_compare_with(&mut s, "Follow up", |_, _, _, _, _| {
            calls += 1;
            std::fs::write(&file, b"not JSON").unwrap();
            Ok(locust_core::engine::Started {
                conversation_id: format!("mission_{calls}"), mode: "ask".into(), turn: None,
            })
        });
        assert!(answer.is_ok(), "an admitted ask must not return its words for another send");
        assert_eq!(calls, 2);
        let problem = s.compare.problem.unwrap();
        assert!(problem.contains("mission_1") && problem.contains("mission_2"), "{problem}");
        assert_eq!(std::fs::read(&file).unwrap(), b"not JSON");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A follow-up that no column is known to have taken stands in no record: its words and files wait beside the box.
    /// One that a column took is in that column's own conversation.
    #[test]
    fn a_follow_up_nobody_is_known_to_have_taken_keeps_its_words() {
        for took in [false, true] {
            let root = std::env::temp_dir().join(format!("locust-compare-ask-lost-{}", locust_core::invariants::unique_nanos()));
            std::fs::create_dir_all(&root).unwrap();
            let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
            let cmp = locust_core::compare::CompareStore::from_store(&store).unwrap().create(CreateCompareInput {
                teammate_id: None, prompt: "Read this".into(),
                routes: vec![CompareRoute::new("codex", "a"), CompareRoute::new("codex", "b")],
                changes: false, changes_in: None, blind: false, base: None, rerun_of: None,
            }).unwrap();
            let mut s = State::default();
            s.data = Some(store.clone());
            s.compare.compares = vec![cmp.clone()];
            let teammates = cmp.slots.iter().map(|col| (col.slot, synthetic_teammate(&s, None, &col.route))).collect();
            let mut first = took;
            let receipt = admit_ask(&store, &cmp.compare_id, "Follow up", None, teammates, |_, _, _, _, _| {
                if std::mem::take(&mut first) {
                    return Ok(locust_core::engine::Started { conversation_id: "mission_1".into(), mode: "ask".into(), turn: None });
                }
                Err(locust_core::compare::UNKNOWN_COMPARISON.into())
            }).unwrap();
            let mut draft = empty_packet();
            draft.files = vec!["notes.md".into()];
            s.compare.file_request = Some(FileRequest {
                store: store.clone(), page_visit: s.page_visit, draft_key: None, project: None,
                draft_words: Some("Follow up".into()), compare: Some(cmp.compare_id.clone()), action: FileAction::Ask(draft),
            });
            s.compare.file_work.request((), move |()| Ok(Some(receipt)));
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while !poll_file_work(&mut s) { assert!(std::time::Instant::now() < until); std::thread::sleep(std::time::Duration::from_millis(5)); }
            let held: Vec<_> = s.compare.held_launches.iter().map(|one| (one.words.as_str(), one.files)).collect();
            assert_eq!(held, if took { vec![] } else { vec![("Follow up", 1)] }, "taken by one: {took}");
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn keep_says_what_really_stopped_it() {
        let said = |why: NotBrought| not_brought(&why);
        assert!(said(NotBrought::NoLongerFits("x".into())).starts_with("Its changes no longer fit your folder"));
        let failed = said(NotBrought::Failed("git status: took longer than 900 s and was stopped.".into()));
        assert!(failed.contains("nothing was put in") && !failed.contains("has changed"), "{failed}");
        let aside = "/a/long/place".repeat(30);
        let partly = said(NotBrought::PartlyIn(format!("why. Some of your files could not be put back; they are in {aside}")));
        assert!(!partly.contains("nothing was put in") && partly.contains(&aside), "{partly}");
    }

    // case: one clock for a run: a column adds up each run's own first event to last, never the wait between them
    #[test]
    fn a_columns_time_adds_up_each_runs_own_span_and_never_the_wait_between_turns() {
        let turn = |first: &str, last: &str| locust_core::time_marker::TurnTiming {
            before_item: 0,
            first_at: Some(first.into()),
            last_at: Some(last.into()),
        };
        let snap = ledger::Snapshot {
            timings: vec![
                turn("2026-09-23T12:00:03.000Z", "2026-09-23T12:00:40.000Z"),
                turn("2026-09-23T12:10:00.000Z", "2026-09-23T12:00:00.000Z"),
                turn("2026-09-23T12:30:00.000Z", "2026-09-23T12:30:05.000Z"),
            ],
            ..Default::default()
        };
        // 37s and 5s; the half hour between the turns, and a turn whose clock ran backwards, count nothing.
        assert_eq!(snapshot_span_ms(&snap), Some(42_000));
        assert_eq!(format_span(&snap).as_deref(), Some("42s"));
        assert_eq!(snapshot_span_ms(&ledger::Snapshot::default()), None);
    }

    fn sample_tune_compare(
        kept_slot: CompareSlotId,
        work_skill: Option<TuneSkill>,
        know_skill: Option<TuneSkill>,
    ) -> Compare {
        let mk = |slot, label: &str, inst: &str, why: Option<&str>, skill: Option<TuneSkill>| CompareSlot {
            slot,
            route: CompareRoute {
                runtime: "claude".into(),
                model: "claude-sonnet-4".into(),
                account: None,
                effort: None,
                label: Some(label.into()),
                mode: None,
                instructions: Some(inst.into()),
                why: why.map(str::to_owned),
                skill,
            },
            mission_ids: vec![],
            refused: None,
            retried: vec![],
            folder: None,
        };
        Compare {
            compare_id: "cmp_tune".into(),
            teammate_id: Some("tm_1".into()),
            prompt: "Review this PR".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            slots: vec![
                mk(CompareSlotId::A, "Current", "Be concise.", None, work_skill),
                mk(CompareSlotId::B, "How it works", "Check tests first.", Some("workflow"), None),
                mk(CompareSlotId::C, "What it knows", "Cite edge cases.", Some("coverage"), know_skill),
            ],
            changes: true,
            changes_in: None,
            blind: true,
            kept: Some(CompareKept {
                slot: kept_slot,
                at: "2026-01-01T00:01:00Z".into(),
                brought: None,
            }),
            judge: None,
            base: None,
            rerun_of: None,
            reruns: vec![],
            settled: false,
            point_drafts: vec![],
        }
    }

    fn read_store(label: &str) -> (PathBuf, crate::store::Store) {
        let root = std::env::temp_dir().join(format!("locust-panel-{label}-{}", locust_core::invariants::unique_nanos()));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        std::fs::create_dir_all(store.ledger_dir().unwrap()).unwrap();
        (root, store)
    }
    fn record_answer(store: &crate::store::Store, id: &str, answer: &str) {
        let rows = [
            serde_json::json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":id,"runtime":"codex","model":"account-default","prompt":"Read this","createdAt":"2026-01-01T00:00:00Z"}}),
            serde_json::json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-01-01T00:00:01Z","type":"message.delta","payload":{"itemId":"reply","text":answer,"operation":"replace","final":true}}}),
            serde_json::json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-01-01T00:00:02Z","type":"run.completed","payload":{}}}),
        ];
        std::fs::write(store.ledger_dir().unwrap().join(format!("{id}.jsonl")), rows.iter().map(|row| format!("{row}\n")).collect::<String>()).unwrap();
    }
    fn panel_window(store: &crate::store::Store) -> Box<rune::Runtime<State>> {
        let mut cmp = sample_tune_compare(CompareSlotId::A, None, None);
        cmp.kept = None;
        cmp.changes = false;
        cmp.slots[0].mission_ids = vec!["m_a".into()];
        cmp.slots[1].mission_ids.clear();
        cmp.slots[2].mission_ids.clear();
        let mut s = State::default();
        s.data = Some(store.clone()); s.browser.initialized = true;
        crate::pages::show(&mut s, crate::pages::Page::Compare);
        s.compare.active_id = Some(cmp.compare_id.clone());
        s.compare.compares = vec![cmp]; s.compare.loaded = true;
        let mut rt = Box::new(rune::Runtime::new(s, |s, _| col().w_full().h_full().child(view(s, &Palette::new(true))), (1219.0, 800.0), rune::Env::new(true, 1.0)));
        rt.update(|s,_| { poll(s); });
        rt.state.compare.ledger_reader.wait_for_answer();
        rt.update(|s,_| { poll(s); });
        for _ in 0..6 { rt.frame(0.05); }
        rt
    }
    fn panel_shows(rt: &rune::Runtime<State>, words: &str) -> bool {
        rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
    }
    fn held_ledger(rt: &mut rune::Runtime<State>) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>) {
        let (entered, wait) = std::sync::mpsc::channel();
        let (release, held) = std::sync::mpsc::channel();
        let (wake, woken) = std::sync::mpsc::channel();
        let window = std::thread::current().id();
        rt.state.compare.ledger_reader.gate = Some(Box::new(move || {
            assert_ne!(std::thread::current().id(), window, "ledger poll must not run on the window");
            entered.send(()).unwrap();
            held.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        }));
        rt.state.compare.ledger_reader.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        (wait,release,woken)
    }

    // CompareView.tsx:431–449 renders the known mission's own items; App.tsx
    // loads the ledger asynchronously, not during the renderer's data look.
    #[test]
    fn job217_compare_ledger_keeps_drawn_answer_while_held_then_wakes_once() {
        let (root, store) = read_store("compare");
        record_answer(&store,"m_a","Old answer remains visible");
        let mut rt = panel_window(&store);
        assert!(panel_shows(&rt,"Old answer remains visible"));
        let (wait, release, wake) = held_ledger(&mut rt);
        record_answer(&store,"m_a","New answer arrives later");
        rt.update(|s,_| { poll(s); });
        wait.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        let requested=rt.state.compare.ledger_reader.requested;
        for _ in 0..5 { rt.update(|s,_| { poll(s); }); rt.frame(0.05); }
        assert_eq!(rt.state.compare.ledger_reader.requested,requested,"same panel requests no second read while held");
        assert!(panel_shows(&rt,"Old answer remains visible"));
        assert!(!panel_shows(&rt,"New answer arrives later"));
        release.send(()).unwrap();
        rt.state.compare.ledger_reader.wait_for_answer();
        rt.update(|s,_| { poll(s); });
        for _ in 0..6 { rt.frame(0.05); }
        assert!(panel_shows(&rt,"New answer arrives later"));
        wake.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        assert!(wake.try_recv().is_err(),"held look did not queue another read");
        // A failed real read cannot replace the last answer with an empty card.
        std::fs::remove_file(store.ledger_dir().unwrap().join("m_a.jsonl")).unwrap();
        rt.update(|s,_| { poll(s); });
        rt.state.compare.ledger_reader.wait_for_answer();
        rt.update(|s,_| { poll(s); });
        for _ in 0..6 { rt.frame(0.05); }
        assert!(panel_shows(&rt,"New answer arrives later"));
        assert!(wake.try_recv().is_err(),"unknown is not a new answer or a repeated wake");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn job217_compare_held_ledger_cannot_land_in_another_profiles_same_id() {
        let (old_root,old) = read_store("old"); let (new_root,new) = read_store("new");
        record_answer(&old,"m_a","Previous profile's answer"); record_answer(&new,"m_a","Current profile's answer");
        let mut rt=panel_window(&old);
        let (wait, release, _wake) = held_ledger(&mut rt);
        record_answer(&old,"m_a","Late other profile answer");
        rt.update(|s,_| { poll(s); }); wait.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        rt.update(|s,_| { s.data=Some(new.clone()); poll(s); });
        for _ in 0..4 { rt.frame(0.05); }
        assert!(!panel_shows(&rt,"Previous profile's answer"));
        release.send(()).unwrap(); rt.state.compare.ledger_reader.wait_for_answer();
        rt.update(|s,_| { poll(s); }); for _ in 0..6 { rt.frame(0.05); }
        assert!(panel_shows(&rt,"Current profile's answer"));
        assert!(!panel_shows(&rt,"Late other profile answer"));
        let _=std::fs::remove_dir_all(old_root); let _=std::fs::remove_dir_all(new_root);
    }

    #[test]
    fn job217_closed_compare_does_not_reopen_a_cached_other_profile_answer() {
        let (old_root,old)=read_store("closed-old");let(new_root,new)=read_store("closed-new");
        record_answer(&old,"m_a","Previous profile's answer");record_answer(&new,"m_a","Current profile's answer");
        let mut rt=panel_window(&old); let id=rt.state.compare.active_id.clone();
        assert!(panel_shows(&rt,"Previous profile's answer"));
        rt.update(|s,_|{s.compare.active_id=None;poll(s);});
        let (wait,release,_wake)=held_ledger(&mut rt);
        rt.update(|s,_|{s.data=Some(new.clone());s.compare.active_id=id;poll(s);});wait.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        for _ in 0..5{rt.frame(0.05);}
        assert!(!panel_shows(&rt,"Previous profile's answer"),"closing Compare did not forget which profile owned its snapshot");
        release.send(()).unwrap();rt.state.compare.ledger_reader.wait_for_answer();rt.update(|s,_|{poll(s);});for _ in 0..5{rt.frame(0.05);}
        assert!(panel_shows(&rt,"Current profile's answer"));
        let _=std::fs::remove_dir_all(old_root);let _=std::fs::remove_dir_all(new_root);
    }

    // App.tsx:2073–2078 and 10520–10533 hand in saved sources asynchronously; the strip
    // must keep its rendered offer and let its review disclosure work meanwhile.
    #[test]
    fn job217_kept_sources_hold_the_last_offer_and_fail_without_emptying_it() {
        let (root,s)=job97_kept_fixture(); let store=s.data.clone().unwrap();
        let mut rt=Box::new(kept_window(s,true,rune::FontSmoothing::Off,960.0));
        let (entered,wait)=std::sync::mpsc::channel(); let (release,held)=std::sync::mpsc::channel();
        let (wake,woken)=std::sync::mpsc::channel();
        let window=std::thread::current().id();
        rt.state.compare.kept_read_gate=Some(Box::new(move || { assert_ne!(std::thread::current().id(),window); entered.send(()).unwrap(); held.recv_timeout(std::time::Duration::from_secs(30)).unwrap(); }));
        rt.state.compare.kept_read_job.set_waker(Arc::new(move || { let _=wake.send(()); }));
        let mut team=locust_core::people::team(&store).unwrap(); team["teammates"][0]["name"]=serde_json::json!("Reed"); store.save_json("teammates.json",&team).unwrap();
        rt.update(|s,_| { poll_kept_sources(s); }); wait.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        assert_eq!(kept_node(&rt,"tune-use-instructions").label.as_deref(),Some("Use these instructions for Wren"));
        kept_press(&mut rt,"tune-review-summary");
        assert!(rt.find("tune-review-words").is_some());
        let requested=rt.state.compare.kept_read_requested;
        for _ in 0..4 { rt.update(|s,_| { poll_kept_sources(s); }); }
        assert_eq!(rt.state.compare.kept_read_requested,requested,"one kept-source request while held");
        release.send(()).unwrap(); woken.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        rt.update(|s,_| { poll_kept_sources(s); }); for _ in 0..4 { rt.frame(0.05); }
        assert_eq!(kept_node(&rt,"tune-use-instructions").label.as_deref(),Some("Use these instructions for Reed"));
        std::fs::write(store.root().join("teammates.json"),b"bad JSON").unwrap();
        rt.update(|s,_| { poll_kept_sources_test(s); }); for _ in 0..4 { rt.frame(0.05); }
        assert_eq!(kept_node(&rt,"tune-use-instructions").label.as_deref(),Some("Use these instructions for Reed"));
        let _=std::fs::remove_dir_all(root);
    }

    #[test]
    fn job217_kept_source_answer_cannot_land_after_changing_profiles() {
        let (old_root,s)=job97_kept_fixture(); let old=s.data.clone().unwrap();
        let (new_root,other)=job97_kept_fixture(); let new=other.data.clone().unwrap(); drop(other);
        let mut rt=Box::new(kept_window(s,true,rune::FontSmoothing::Off,960.0));
        let mut old_team=locust_core::people::team(&old).unwrap(); old_team["teammates"][0]["name"]=serde_json::json!("Late old teammate");old.save_json("teammates.json",&old_team).unwrap();
        let mut new_team=locust_core::people::team(&new).unwrap(); new_team["teammates"][0]["name"]=serde_json::json!("New teammate");new.save_json("teammates.json",&new_team).unwrap();
        let (entered,wait)=std::sync::mpsc::channel();let(release,held)=std::sync::mpsc::channel();
        rt.state.compare.kept_read_gate=Some(Box::new(move||{entered.send(()).unwrap();held.recv_timeout(std::time::Duration::from_secs(30)).unwrap();}));
        rt.update(|s,_|{poll_kept_sources(s);});wait.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        rt.update(|s,_|{s.data=Some(new.clone());poll_kept_sources(s);});for _ in 0..4{rt.frame(0.05);}
        assert!(rt.find("tune-use-instructions").is_none());
        release.send(()).unwrap();let end=std::time::Instant::now()+std::time::Duration::from_secs(30);
        while rt.state.compare.kept_read_job.is_pending(){assert!(std::time::Instant::now()<end);std::thread::yield_now();}
        rt.update(|s,_|{poll_kept_sources(s);});for _ in 0..4{rt.frame(0.05);}
        assert_eq!(kept_node(&rt,"tune-use-instructions").label.as_deref(),Some("Use these instructions for New teammate"));
        let _=std::fs::remove_dir_all(old_root);let _=std::fs::remove_dir_all(new_root);
    }

    // Review 13 Dec (W2): keep a reader per column, not a new reader on every poll.
    // Job 204 B deliberately makes a changed file agree with a cold reader, as Electron's
    // packages/mission-store/src/index.ts:2492–2497 reads the actual ledger file in getMission.
    // A same-size rewrite must change the visible prompt, while the retained Session stays the same.
    #[test]
    fn the_compare_poll_keeps_each_columns_reader_but_rechecks_changed_ledger_bytes() {
        let root = std::env::temp_dir().join(format!("locust-compare-kept-{}", std::process::id()));
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let dir = store.ledger_dir().unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let line = |prompt: &str| {
            format!(
                r#"{{"schemaVersion":27,"recordType":"mission.created","ledgerSequence":1,"occurredAt":"2026-12-13T10:00:00.000Z","metadata":{{"missionId":"m_a","prompt":"{prompt}","runId":"run_a","runtime":"codex","model":"account-default","createdAt":"2026-12-13T10:00:00.000Z","pad":"{}"}}}}"#,
                "x".repeat(120)
            ) + "\n"
        };
        let path = dir.join("m_a.jsonl");
        std::fs::write(&path, line("Check alpha.")).unwrap();
        let mut cmp = sample_tune_compare(CompareSlotId::A, None, None);
        cmp.slots[0].mission_ids = vec!["m_a".into()];
        let mut s = State::default();
        s.data = Some(store);
        s.compare.loaded = true;
        s.compare.active_id = Some(cmp.compare_id.clone());
        s.compare.compares = vec![cmp];
        let asked = |s: &State| {
            s.compare.snapshots.get("m_a").and_then(|snap| {
                snap.items.iter().find_map(|item| match item {
                    ledger::Item::User(text) => Some(text.clone()),
                    _ => None,
                })
            })
        };
        poll(&mut s);
        s.compare.ledger_reader.wait_for_answer();
        poll(&mut s);
        assert_eq!(asked(&s).as_deref(), Some("Check alpha."), "the column's ledger was read");
        let retained_interval = std::time::Duration::from_secs(1234);
        s.compare.ledger_reader.sessions.lock().unwrap().1.get_mut("m_a").unwrap().set_rescan(retained_interval);
        std::fs::write(&path, line("Check bravo.")).unwrap();
        std::fs::File::options().append(true).open(&path).unwrap()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(1)).unwrap();
        poll(&mut s);
        s.compare.ledger_reader.wait_for_answer();
        poll(&mut s);
        assert_eq!(asked(&s).as_deref(), Some("Check bravo."), "a changed file agrees with a cold reader");
        assert_eq!(s.compare.ledger_reader.sessions.lock().unwrap().1["m_a"].rescan(), retained_interval, "poll retained the same reader");
        s.compare.active_id = None;
        poll(&mut s);
        assert!(s.compare.ledger_reader.sessions.lock().unwrap().1.is_empty(), "a comparison closed keeps no readers");
        let _ = std::fs::remove_dir_all(root);
    }

    // case: shared/tune.ts:218–222, KeptInstructions.tsx:78–80. The actual offer compares the
    // recorded and saved instructions verbatim, not a cleaned-up version of both strings.
    #[test]
    fn the_kept_offer_compares_saved_instructions_verbatim() {
        let cmp = sample_tune_compare(CompareSlotId::B, None, None);
        let same = kept_tune_offer(&cmp, "Wren", Some("claude"), "Check tests first.", None, &[]).unwrap();
        assert!(same.instructions.is_none(), "exactly matching words do not solicit another write");
        let different = kept_tune_offer(&cmp, "Wren", Some("claude"), "Check tests first. ", None, &[]).unwrap();
        assert_eq!(different.instructions.as_deref(), Some("Check tests first."), "a difference in the saved words still offers the kept text");
    }

    pub(super) fn job97_kept_fixture() -> (std::path::PathBuf, State) {
        let root = std::env::temp_dir().join(format!("kept-instructions-proof-{}", locust_core::invariants::unique_nanos()));
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("teammates.json", &serde_json::json!({
            "schemaVersion": 1,
            "teammates": [{"teammateId": "tm_1", "name": "Wren", "role": "Code", "instructions": "Be concise.",
                "route": {"runtime": "claude", "model": "claude-sonnet-4", "mode": "ask"}}],
            "missionOwners": {}, "settings": {}
        })).unwrap();
        let cmp = sample_tune_compare(CompareSlotId::B, None, None);
        let mut s = State::default();
        s.data = Some(store);
        crate::pages::show(&mut s, crate::pages::Page::Compare);
        s.compare.active_id = Some(cmp.compare_id.clone());
        s.compare.compares.push(cmp);
        poll_kept_sources_test(&mut s);
        (root, s)
    }

    fn kept_window(s: State, dark: bool, smoothing: rune::FontSmoothing, width: f32) -> rune::Runtime<State> {
        let _families = rune::text::with_families("Figtree", "Geist Mono");
        let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(smoothing);
        let mut rt = rune::Runtime::with_text(s, |s, cx| {
            let p = Palette::new(cx.system_dark());
            col().w_full().child(render_kept_tune_strip(s, &s.compare.compares[0], &p,
                &crate::look::controls::Look::of(&p)))
        }, (width, 480.0), rune::Env::new(dark, 1.0), fonts);
        rt.frame(0.0);
        rt
    }

    fn kept_node(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("the kept strip draws {key}"))
    }

    fn kept_press(rt: &mut rune::Runtime<State>, key: &str) {
        let [x, y, w, h] = kept_node(rt, key).rect;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.016);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(30);
        while !rt.state.compare.kept_writes.is_empty() {
            rt.update_if(|s,_|poll_kept_sources_test(s));
            assert!(std::time::Instant::now()<deadline,"kept press did not answer");
            std::thread::yield_now();
        }
        rt.frame(0.016);
    }

    // apps/desktop/src/renderer/src/tuning-never-applies-instructions-by-itself.test.tsx:93
    // case: offers the kept draft, never an unkept column, Current or another teammate’s words
    #[test]
    fn the_mounted_kept_offer_follows_only_the_saved_teammate_and_kept_draft() {
        let (root, s) = job97_kept_fixture();
        let has_offer = |rt: &rune::Runtime<State>| {
            rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("tune-use-instructions"))
        };
        let cmp = s.compare.compares[0].clone();
        let saved = kept_strip_now(&s, &cmp).unwrap();
        assert_eq!(saved.offer.instructions.as_deref(), Some("Check tests first."));
        let mut none = cmp.clone();
        none.kept = None;
        assert!(kept_strip_now(&s, &none).is_none());
        let mut current = cmp.clone();
        current.kept.as_mut().unwrap().slot = CompareSlotId::A;
        assert!(kept_strip_now(&s, &current).unwrap().offer.instructions.is_none());
        let mut emptied = cmp.clone();
        emptied.slots[1].route.instructions = Some(String::new());
        assert_eq!(kept_strip_now(&s, &emptied).unwrap().offer.instructions.as_deref(), Some(""));
        let mut other = cmp;
        other.teammate_id = Some("tm_other".into());
        assert!(kept_strip_now(&s, &other).is_none());
        let mut rt = kept_window(s, true, rune::FontSmoothing::Off, 960.0);
        assert!(has_offer(&rt));
        assert_eq!(kept_node(&rt, "tune-use-instructions").label.as_deref(), Some("Use these instructions for Wren"));
        rt.update(|s, _| s.compare.compares[0] = other);
        rt.frame(0.016);
        assert!(!has_offer(&rt));
        let _ = std::fs::remove_dir_all(root);
    }

    // case: App.tsx:10584–10595 and KeptInstructions.tsx:77–100 pass saved inputs, not disk reads.
    #[test]
    fn job131_compare_draws_from_the_loaded_kept_tune_inputs() {
        let (root, s) = job97_kept_fixture();
        let store = s.data.clone().unwrap();
        let mut rt = kept_window(s, true, rune::FontSmoothing::Off, 960.0);
        let reads = |s: &State| {
            let cache = s.compare.kept_sources.as_ref().unwrap();
            [cache.teammate.reads, cache.skills.reads, cache.lessons.reads]
        };
        assert_eq!(reads(&rt.state), [1, 1, 1]);
        assert_eq!(kept_node(&rt, "tune-use-instructions").label.as_deref(), Some("Use these instructions for Wren"));
        let mut team = locust_core::people::team(&store).unwrap();
        team["teammates"][0]["name"] = serde_json::json!("Reed");
        store.save_json("teammates.json", &team).unwrap();
        for _ in 0..3 {
            rt.update(|_, _| {});
            rt.frame(0.05);
            assert_eq!(kept_node(&rt, "tune-use-instructions").label.as_deref(), Some("Use these instructions for Wren"),
                "drawing must not reread saved tune inputs before refresh");
            assert_eq!(reads(&rt.state), [1, 1, 1]);
        }
        rt.update(|s, _| { assert!(poll_kept_sources_test(s)); });
        rt.frame(0.05);
        assert_eq!(kept_node(&rt, "tune-use-instructions").label.as_deref(), Some("Use these instructions for Reed"));
        assert_eq!(reads(&rt.state), [2, 1, 1]);
        rt.update(|s, _| { assert!(!poll_kept_sources_test(s)); });
        rt.frame(0.05);
        assert_eq!(reads(&rt.state), [2, 1, 1], "a stable poll reads no body");

        let skill = TuneSkill {
            name: "verify-callers".into(), description: "When reviewing patches".into(), body: "Check the callers.".into(),
        };
        locust_core::teammate_skills::add(&store, "tm_1", &skill, Some("cmp_tune")).unwrap();
        rt.update(|s, _| { assert!(poll_kept_sources_test(s)); });
        rt.frame(0.05);
        assert_eq!(reads(&rt.state), [2, 2, 1], "saving a skill refreshes only the affected input");
        let lesson = locust_core::tune::TuneLessonDraft {
            when: "reviewing patches".into(), r#do: "check the callers".into(), because: "the tune found an omitted caller".into(),
            confidence: locust_core::tune::TuneLessonConfidence::Low,
        };
        locust_core::tune_lesson_store::add(&store, locust_core::tune_lesson_store::NewTuneLesson {
            teammate_id: "tm_1", compare_id: "cmp_tune", lesson: &lesson,
        }).unwrap();
        rt.update(|s, _| { assert!(poll_kept_sources_test(s)); });
        rt.frame(0.05);
        assert_eq!(reads(&rt.state), [2, 2, 2], "saving a lesson refreshes only the affected input");
        assert_eq!(kept_node(&rt, "tune-saved-lesson").text.as_deref(), Some("When reviewing patches, check the callers."));
        let _ = std::fs::remove_dir_all(root);
    }

    // Electron combining-a-tunes-two-edits.test.tsx:77–84 and main/index.ts's Tune Combine receipt handler.
    #[test]
    fn the_live_compare_poll_offers_valid_combined_text_without_saving_it() {
        use serde_json::json;
        let (root, mut s) = job97_kept_fixture();
        let store = s.data.clone().unwrap();
        let ledger = store.ledger_dir().unwrap();
        std::fs::create_dir_all(&ledger).unwrap();
        let mission_id = "m_tune_combine_parity";
        let words = "Check tests first and cite edge cases.";
        let note = "Both edits kept.";
        let answer = format!("<think>ignore this</think>\n```json\n{}\n```", json!({"instructions":words,"note":note}));
        let rows = [
            json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":mission_id,"runtime":"claude","model":"sonnet","prompt":"Combine","createdAt":"2026-10-21T12:00:00Z"}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-10-21T12:00:01Z","type":"message.delta","payload":{"itemId":"both","text":answer,"operation":"replace","final":true}}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-10-21T12:00:02Z","type":"run.completed","payload":{}}}),
        ];
        std::fs::write(ledger.join(format!("{mission_id}.jsonl")), rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
        s.compare.loaded = true;
        s.compare.active_id = None;
        s.compare.tune_combine_compare_id = Some(s.compare.compares[0].compare_id.clone());
        s.compare.tune_combine_mission_id = Some(mission_id.into());
        poll(&mut s);
        s.compare.ledger_reader.wait_for_answer();
        assert!(poll(&mut s));
        assert_eq!(s.compare.tune_combine_error, None);
        assert_eq!(s.compare.tune_combine_instructions.as_deref(), Some(words), "the real Compare poll offers the parsed receipt");
        assert_eq!(s.compare.tune_combine_note.as_deref(), Some(note));
        assert_eq!(crate::tune_teammate::read_teammate_saved(&store, "tm_1").unwrap().1, "Be concise.");
        let _ = std::fs::remove_dir_all(root);
    }

    // case: shell.css:25062–25064,25069–25070. Buttons remain a pair and their
    // labelled cost text wraps as needed without overflowing the strip.
    #[test]
    fn the_offer_pair_and_its_cost_wrap_inside_a_narrow_strip() {
        for smooth in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let (wide_root, wide_state) = job97_kept_fixture();
            let wide = kept_window(wide_state, true, smooth, 960.0);
            let wide_say = kept_node(&wide, "tune-offer-say");
            let wide_use = kept_node(&wide, "tune-use-instructions");
            let wide_not_now = kept_node(&wide, "tune-not-now");
            assert_eq!(wide_use.rect[1], wide_not_now.rect[1], "the two choices sit on one line");
            assert!(wide_use.rect[1] < wide_say.rect[1] + wide_say.rect[3],
                "at 960pt the offer does not reserve the entire line and push both actions below it");
            assert!(wide_say.rect[2] >= 320.0, "at 960pt the lead gets at least its CSS flex basis");
            let _ = std::fs::remove_dir_all(wide_root);

            let (root, s) = job97_kept_fixture();
            let rt = kept_window(s, true, smooth, 460.0);
            let strip = kept_node(&rt, "compare-kept-tune");
            let say = kept_node(&rt, "tune-offer-say");
            let use_it = kept_node(&rt, "tune-use-instructions");
            let not_now = kept_node(&rt, "tune-not-now");
            let cost = kept_node(&rt, "tune-cost");
            let note = kept_node(&rt, "tune-note-lesson");
            assert_eq!(use_it.rect[1], not_now.rect[1], "the two choices sit on one line");
            assert!(use_it.rect[1] > say.rect[1], "a full sentence comes before the wrapped action row");
            let right = strip.rect[0] + strip.rect[2];
            for item in [use_it, not_now, cost, note] {
                assert!(item.rect[0] + item.rect[2] <= right, "{:?} fits the strip", item.key);
            }
            let _ = std::fs::remove_dir_all(root);
        }
    }

    // case: shell.css:25155–25157 — the offer's words start at 320px (`flex: 1 1 320px`), so in a 460pt strip the
    // two choices cannot fit beside them and wrap onto a line of their own, below the words.
    #[test]
    fn in_a_460_strip_the_choices_wrap_below_the_offers_320px_start() {
        let (root, s) = job97_kept_fixture();
        let rt = kept_window(s, true, rune::FontSmoothing::Off, 460.0);
        let say = kept_node(&rt, "tune-offer-say");
        let use_it = kept_node(&rt, "tune-use-instructions");
        let _ = std::fs::remove_dir_all(root);
        assert!(use_it.rect[1] >= say.rect[1] + say.rect[3] - 0.01,
            "the choices sit below the words, not beside them: words {:?}, Use {:?}", say.rect, use_it.rect);
    }

    // case: KeptInstructions.tsx:174–183,314–318. Use hits a real validation refusal
    // after the offer is drawn; the error is announced, nothing is written, and Use stays.
    #[test]
    fn pressing_use_on_a_refused_save_keeps_the_draft_and_says_why() {
        let (root, s) = job97_kept_fixture();
        let store = s.data.clone().unwrap();
        let mut rt = kept_window(s, true, rune::FontSmoothing::Off, 960.0);
        assert_eq!(kept_node(&rt, "tune-use-instructions").label.as_deref(), Some("Use these instructions for Wren"));
        // The saved owner still exists with the same instructions, but its proposed edit
        // would now collide with another teammate's name, so save_teammate_id refuses it.
        let mut team = locust_core::people::team(&store).unwrap();
        team["teammates"].as_array_mut().unwrap().push(serde_json::json!({
            "teammateId": "tm_2", "name": "Wren", "role": "Other"
        }));
        store.save_json("teammates.json", &team).unwrap();
        kept_press(&mut rt, "tune-use-instructions");
        // The save runs off the window; its refusal is drawn when it lands.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !rt.state.compare.kept_writes.is_empty() {
            assert!(std::time::Instant::now() < until, "the save never answered");
            std::thread::sleep(std::time::Duration::from_millis(2));
            rt.update(|s, _| { poll_kept_sources(s); });
        }
        rt.frame(0.016);
        let error = kept_node(&rt, "tune-problem");
        assert_eq!(error.role, "alert");
        assert_eq!(error.text.as_deref(), Some("The instructions could not be saved. The teammate is unchanged."));
        assert_eq!(error.text_color, Some(crate::look::tokens(true).color("red-text")));
        assert_eq!(locust_core::people::team(&store).unwrap(), team, "the failed press changes no saved instructions");
        assert!(rt.find("tune-applied").is_none(), "no success receipt followed the refusal");
        assert!(rt.find("tune-use-instructions").is_some(), "its offer is still available");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_tune_names_its_setups() {
        let recorded = |kept| {
            let mut cmp = sample_tune_compare(kept, None, None);
            for column in &mut cmp.slots {
                let setup = column.route.label.as_deref().unwrap();
                column.route.label = Some(format!("Sonnet · {setup}"));
            }
            cmp
        };
        let cmp = recorded(CompareSlotId::B);
        assert_eq!(blind_name(CompareSlotId::A, true), "Setup A");
        assert_eq!(blind_name(CompareSlotId::B, false), "Model B");
        assert_eq!(kept_tune_banner(&cmp).as_deref(),
            Some("You tried 3 sets of instructions on Sonnet and kept How it works."));
        let kept_cur = recorded(CompareSlotId::A);
        assert_eq!(kept_tune_banner(&kept_cur).as_deref(),
            Some("You tried 3 sets of instructions on Sonnet and kept Current."));
    }

    #[test]
    fn noting_what_a_tune_showed_is_explicit_and_combines_edits_only_when_offered() {
        let cmp = sample_tune_compare(CompareSlotId::B, None, None);
        let offer = kept_tune_offer(&cmp, "Codec", Some("claude"), "Be concise.", None, &[]).unwrap();
        assert_eq!(offer.use_instructions_label.as_deref(), Some("Use these instructions for Codec"));
        assert_eq!(offer.combine_label.as_deref(), Some("Combine both edits"));
        assert_eq!(offer.note_label, "Note what this tune showed");
        // shared/tune.ts:75-76 at 3f8b2e0b2: `TUNE_LESSON_COST(model, free)` names the model and what the turn costs
        // (noting-what-a-tune-showed-is-explicit.test.tsx:76-82).
        let model = locust_core::teammate_tooltip::route_model_name("claude", "claude-sonnet-4");
        assert_eq!(offer.note_cost, format!("One side turn on {model} — counts against your plan."));

        let combined_offer = kept_tune_offer(&cmp, "Codec", Some("claude"), "Be concise.", Some("Check tests. Cite edge cases."), &[]).unwrap();
        assert_eq!(combined_offer.use_instructions_label.as_deref(), Some("Use the combined instructions for Codec"));
        assert_eq!(combined_offer.combine_label, None);

        // When Current was kept, Use instructions is not shown.
        let cur_cmp = sample_tune_compare(CompareSlotId::A, None, None);
        let cur_offer = kept_tune_offer(&cur_cmp, "Codec", Some("claude"), "Be concise.", None, &[]).unwrap();
        assert_eq!(cur_offer.use_instructions_label, None);
        assert_eq!(cur_offer.combine_label, None);
    }

    #[test]
    fn kept_tune_offers_skill_for_claude_or_codex_and_notes_replacement() {
        let sk = TuneSkill {
            name: "concise-review".into(),
            description: "When reviewing".into(),
            body: "Use three bullets.".into(),
        };
        let cmp = sample_tune_compare(CompareSlotId::C, None, Some(sk.clone()));
        let offer_codex = kept_tune_offer(&cmp, "Codec", Some("codex"), "Be concise.", None, &[]).unwrap();
        assert!(offer_codex.skill.is_some());
        assert!(!offer_codex.skill_replaces);

        // KeptInstructions.tsx:105-107 at 3f8b2e0b2: a skill is known as used by the tune it came from
        // (a-tune-can-give-a-claude-teammate-a-skill.test.tsx:157-166).
        let own = |compare_id: &str| locust_core::tune::PublicTeammateSkill {
            skill_id: "sk_1".into(),
            teammate_id: "tm_1".into(),
            name: sk.name.clone(),
            description: sk.description.clone(),
            body: Some(locust_core::tune::skill_markdown(&sk)),
            added_at: "2026-01-01T00:02:00Z".into(),
            compare_id: Some(compare_id.into()),
            file: None,
        };
        let offer_same = kept_tune_offer(&cmp, "Codec", Some("claude"), "Be concise.", None, &[own("cmp_tune")]).unwrap();
        assert!(offer_same.skill.is_none(), "already saved identical skill should not be offered again");

        let offer_replaces = kept_tune_offer(&cmp, "Codec", Some("claude"), "Be concise.", None, &[own("cmp_earlier")]).unwrap();
        assert!(offer_replaces.skill_replaces);

        let offer_unsupported = kept_tune_offer(&cmp, "Codec", Some("kilo"), "Be concise.", None, &[]).unwrap();
        assert!(offer_unsupported.skill.is_none());
    }

    // ---- Electron main/a-big-folder-compares-in-place.test.ts ------------------------------------------------------

    // case: is never refused for its size: it works in the folder itself
    #[test]
    fn is_never_refused_for_its_size_it_works_in_the_folder_itself() {
        let dir = std::env::temp_dir().join(format!(
            "locust-big-compare-{}",
            locust_core::invariants::unique_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("big.bin"), vec![b'x'; 64]).unwrap();
        let tiny = locust_core::routine_copy::Limits { files: 1, bytes: 10 };
        assert!(copy_refusal(&dir, Some(tiny)).is_some());
        let (changes_in, base) = resolve_changes_in(Some(&dir), true, Some(tiny));
        assert_eq!(changes_in, Some(ChangesIn::Folder));
        assert_eq!(base, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // case: the menu never greys Auto out for it
    #[test]
    fn the_menu_never_greys_auto_out_for_it() {
        let dir = std::env::temp_dir().join(format!(
            "locust-big-compare-auto-{}",
            locust_core::invariants::unique_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "hello").unwrap();
        let tiny = locust_core::routine_copy::Limits { files: 1, bytes: 1 };
        assert!(copy_refusal(&dir, Some(tiny)).is_some());
        let (changes_in, _) = resolve_changes_in(Some(&dir), true, Some(tiny));
        assert_eq!(changes_in, Some(ChangesIn::Folder));
        let mut s = State::default();
        s.compare.changes = false;
        s.compare.changes = true;
        assert!(s.compare.changes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // case: keeping one brings nothing in: its changes are already there
    #[test]
    fn keeping_one_brings_nothing_in_its_changes_are_already_there() {
        let root = std::env::temp_dir().join(format!(
            "locust-big-compare-keep-{}",
            locust_core::invariants::unique_nanos()
        ));
        std::fs::create_dir_all(root.join("work")).unwrap();
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let cmp_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
        let cmp = cmp_store
            .create(CreateCompareInput {
                teammate_id: None,
                prompt: "Edit in place".into(),
                routes: vec![
                    CompareRoute { runtime: "codex".into(), model: "gpt".into(), account: None, effort: None, label: Some("A".into()), instructions: None, mode: None, skill: None, why: None },
                    CompareRoute { runtime: "codex".into(), model: "gpt".into(), account: None, effort: None, label: Some("B".into()), instructions: None, mode: None, skill: None, why: None },
                ],
                changes: true,
                changes_in: Some(ChangesIn::Folder),
                blind: false,
                base: None,
                rerun_of: None,
            })
            .unwrap();
        let cmp = cmp_store.add_turn(&cmp.compare_id, CompareSlotId::A, "m-a").unwrap();
        assert!(!keep_needs_bring_in(&cmp));
        let mut copy_cmp = cmp.clone();
        copy_cmp.changes_in = Some(ChangesIn::Copy);
        assert!(keep_needs_bring_in(&copy_cmp));

        let mut s = State::default();
        s.data = Some(store.clone());
        crate::pages::show(&mut s, crate::pages::Page::Compare);
        s.compare.active_id = Some(cmp.compare_id.clone());
        keep_column(&mut s, &cmp.compare_id, CompareSlotId::A);
        // Electron main/index.ts:8117–8145: Keep is a request and a reply.
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while file_work_busy(&s) {
            assert!(std::time::Instant::now() < deadline, "timed out waiting for Keep");
            poll_file_work(&mut s);
            std::thread::sleep(Duration::from_millis(5));
        }
        let saved = cmp_store.get(&cmp.compare_id).unwrap().unwrap();
        assert_eq!(saved.kept.as_ref().map(|k| k.slot), Some(CompareSlotId::A));
        assert!(s.compare.problem.is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
#[path = "compared_effort_tests.rs"]
mod compared_effort_tests;

#[cfg(test)]
#[path = "compare_start_rules_tests.rs"]
mod compare_start_rules_tests;

#[cfg(test)]
#[path = "keep_carries_tests.rs"]
mod keep_carries_tests;

#[cfg(test)]
#[path = "judges_see_the_check_tests.rs"]
mod judges_see_the_check_tests;

#[cfg(test)]
#[path = "edit_check_judge_tests.rs"]
mod edit_check_judge_tests;

#[cfg(test)]
mod column_layout_tests {
    //! Electron's column head is CSS `position: sticky`, which never leaves its column; Rust places it by hand, so the
    //! stop above the column's foot is tested here (no Electron case of its own: it is the browser's part there).
    use super::*;

    #[test]
    fn a_sticky_head_stops_above_its_columns_foot() {
        let layout = ColumnLayout { cell_y: 0.0, body: [0.0, 44.0, 300.0, 200.0], foot_y: 300.0, ..Default::default() };
        // Scrolled far past the column: head and body stop a gap above the foot, never past it.
        let (head, body) = layout.offsets([0.0, 1000.0, 600.0, 513.0]);
        assert_eq!(head, 300.0 - COLUMN_GAP - COLUMN_HEAD_HEIGHT - COLUMN_PADDING);
        assert_eq!(44.0 + body + 200.0, 300.0 - COLUMN_GAP);
        // Not scrolled: both stay where they are.
        assert_eq!(layout.offsets([0.0, 0.0, 600.0, 513.0]), (0.0, 0.0));
        // Scrolled a little: the head follows the view's top.
        assert_eq!(layout.offsets([0.0, 40.0, 600.0, 513.0]).0, 40.0 - COLUMN_PADDING);
    }
}

#[cfg(test)]
#[path = "comparison_edits_tests.rs"]
mod comparison_edits_tests;

#[cfg(test)]
#[path = "tune_benchmark_parity_tests.rs"]
mod tune_benchmark_parity_tests;

#[cfg(test)]
#[path = "compare_judge_prompt_tests.rs"]
mod compare_judge_prompt_tests;

#[cfg(test)]
#[path = "compare_criteria_cap_tests.rs"]
mod compare_criteria_cap_tests;

#[cfg(test)]
#[path = "compare_draft_keeps_typed_criteria_tests.rs"]
mod compare_draft_keeps_typed_criteria_tests;

#[cfg(test)]
#[path = "compare_criteria_display_isolation_tests.rs"]
mod compare_criteria_display_isolation_tests;

#[cfg(test)]
#[path = "compare_judge_criteria_isolation_tests.rs"]
mod compare_judge_criteria_isolation_tests;
#[cfg(test)]
#[path = "kept_instructions_port_tests.rs"]
mod kept_instructions_port_tests;

#[cfg(test)]
#[path = "compare_judge_readiness_tests.rs"]
mod compare_judge_readiness_tests;

#[cfg(test)]
#[path = "compare_judge_note_tests.rs"]
mod compare_judge_note_tests;

#[cfg(test)]
#[path = "compare_column_files_tests.rs"]
mod compare_column_files_tests;

#[cfg(test)]
#[path = "compare_list_job216_tests.rs"]
mod compare_list_job216_tests;

#[cfg(test)]
mod compare_startup_recovery_job217_tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    /// The team's worker answers, as `read_team` does once it has joined the engine.
    fn land_team(s: &mut State, kind: crate::Kind) {
        s.team.request((), move |()| Ok((kind, Vec::new(), None)));
        let until = Instant::now() + Duration::from_secs(30);
        while !crate::poll_team(s) {
            assert!(Instant::now() < until, "the team never landed");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn only_a_joined_engine_or_a_window_with_no_separate_one_says_nothing_is_running() {
        assert!(!knows_what_runs(true, false), "an engine left from before may still run them");
        assert!(knows_what_runs(true, true));
        assert!(knows_what_runs(false, false), "Windows keeps its turns in the window");
        // This test process never joins one.
        assert_eq!(running_at_startup().is_err(), cfg!(unix));
    }

    #[test]
    fn the_startup_clean_up_runs_once_and_gives_way_to_a_rerun_pressed_first() {
        let root = std::env::temp_dir().join(format!("comparison-recovery-once-{}", locust_core::invariants::unique_nanos()));
        let mut s = State::default();
        s.data = Some(crate::store::Store::new(root.join("native"), root.join("electron")).unwrap());
        recover_once_joined(&mut s);
        start_benchmark_rerun(&mut s, 1);
        recover_after_join(&mut s);
        assert!(!s.compare.startup_recovery, "a rerun just started must not be read as a leftover");

        recover_once_joined(&mut s);
        recover_after_join(&mut s);
        assert!(s.compare.startup_recovery);
        wait_for_compares(&mut s);
        recover_after_join(&mut s);
        assert!(!s.compare.startup_recovery, "a later team read is not another start");
        let _ = std::fs::remove_dir_all(root);
    }

    // A held page in a prior window may have kept an ordinary comparison
    // directory from being removed. The startup owner must remove only
    // the checked, already-kept, non-running copy, never land it again.
    #[test]
    fn job254_startup_retires_only_proven_kept_copy_directories_after_owner_check() {
        let root=std::env::temp_dir().join(format!("kept-copy-recovery-{}",locust_core::invariants::unique_nanos()));
        let store=crate::store::Store::new(root.join("native"),root.join("electron")).unwrap();
        let rows=locust_core::compare::CompareStore::from_store(&store).unwrap();
        let project=root.join("project");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("notes.txt"),"person kept these bytes").unwrap();
        let fixture=|mission:&str,kept:bool,proved:bool|{
            let cmp=rows.create(CreateCompareInput{
                teammate_id:None,prompt:"Compare fixture".into(),
                routes:vec![CompareRoute::new("codex","a"),CompareRoute::new("codex","b")],
                changes:true,changes_in:Some(ChangesIn::Copy),blind:false,base:None,rerun_of:None,
            }).unwrap();
            let copy=compare_root(&store).join(locust_core::compare::compare_tree_id(&cmp.compare_id,CompareSlotId::A));
            std::fs::create_dir_all(&copy).unwrap();
            std::fs::write(copy.join("notes.txt"),"left-over copy, not the project bytes").unwrap();
            let cwd=if proved{copy.as_path()}else{project.as_path()};
            let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,mission,"Question","a","fixture","codex",&[],None,
                &serde_json::json!({"cwd":cwd,"workspaceId":locust_core::people::workspace_id(&project)})).unwrap();
            writer.append("run.completed",serde_json::json!({"process":{"exitCode":0}}),None).unwrap();
            drop(writer);
            rows.add_turn(&cmp.compare_id,CompareSlotId::A,mission).unwrap();
            if kept {rows.keep(&cmp.compare_id,CompareSlotId::A,Some(vec!["notes.txt".into()])).unwrap();}
            (cmp.compare_id,copy)
        };
        let good=fixture("m_kept_cleanup",true,true);
        let live=fixture("m_kept_live",true,true);
        let wrong=fixture("m_kept_wrong_copy",true,false);
        let open=fixture("m_unkept_copy",false,true);
        let unrelated=compare_root(&store).join(format!("{}-unrelated",good.0));
        std::fs::create_dir_all(&unrelated).unwrap();
        std::fs::write(unrelated.join("notes.txt"),"not a column copy").unwrap();
        let build=||{let mut s=Box::new(State::default());s.data=Some(store.clone());s};
        // Even when the initial read answered, a failed fresh ownership
        // query on this worker cannot become permission to remove copies.
        let calls=std::sync::atomic::AtomicUsize::new(0);
        let mut s=build();
        s.compare.startup_live_read=Some(Box::new(move||{
            if calls.fetch_add(1,Ordering::SeqCst)==0{Ok(vec![])}else{Err("Engine unavailable".into())}
        }));
        recover_once_joined(&mut s);
        recover_after_join(&mut s);
        wait_for_compares(&mut s);
        assert!(good.1.is_dir(),"fresh owner was unknown");
        drop(s);
        let mut s=build();
        s.compare.startup_live_read=Some(Box::new(||Ok(vec!["m_kept_live".into()])));
        recover_once_joined(&mut s);
        recover_after_join(&mut s);
        wait_for_compares(&mut s);
        assert!(!good.1.exists(),"the ordinary kept comparison's exact leftover was removed at start");
        assert!(live.1.is_dir()&&wrong.1.is_dir()&&open.1.is_dir());
        assert_eq!(std::fs::read_to_string(unrelated.join("notes.txt")).unwrap(),"not a column copy");
        assert_eq!(std::fs::read_to_string(project.join("notes.txt")).unwrap(),"person kept these bytes");
        assert!(rows.get(&good.0).unwrap().unwrap().kept.is_some(),"the original successful Keep remains true");
        drop(s);
        let _=std::fs::remove_dir_all(root);
    }

    #[test]
    fn job223_startup_repairs_linked_receipt_then_checks_fresh_owner_and_terminal_before_tidying(){
        use serde_json::json;
        let root=std::env::temp_dir().join(format!("rerun-repair-{}",locust_core::invariants::unique_nanos()));
        let store=crate::store::Store::new(root.join("native"),root.join("electron")).unwrap();
        let rows=locust_core::compare::CompareStore::from_store(&store).unwrap();
        let create=|rerun_of|CreateCompareInput{
            teammate_id:None,prompt:"Read fixture".into(),routes:vec![CompareRoute::new("codex","a"),CompareRoute::new("codex","b")],
            changes:true,changes_in:Some(ChangesIn::Copy),blind:false,base:None,rerun_of,
        };
        let origin=rows.create(create(None)).unwrap();
        let fixture=|mission:&str,terminal:bool,own_copy:bool|{
            let (child,mut operation)=rows.create_guarded(create(Some(origin.compare_id.clone()))).unwrap();
            rows.add_rerun(&origin.compare_id,&child.compare_id).unwrap();
            let copy=compare_root(&store).join(locust_core::compare::compare_tree_id(&child.compare_id,CompareSlotId::A));
            std::fs::create_dir_all(&copy).unwrap();
            std::fs::write(copy.join("retained.txt"),"fixture").unwrap();
            let marker=operation.begin_send("start-a").unwrap();
            locust_core::compare::test_marked_admission(&store,&marker,||{
                let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,mission,"Question","a","fixture","codex",&[],None,
                    &json!({"windowSendId":marker,"cwd":if own_copy{copy.to_string_lossy()}else{root.to_string_lossy()}})).unwrap();
                if terminal{writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();}
                Ok(locust_core::engine::Started{conversation_id:mission.into(),mode:"ask".into(),turn:Some(mission.into())})
            }).unwrap();
            drop(operation); // the request answer or index write was lost
            (child.compare_id,copy)
        };
        let (live,live_copy)=fixture("m_repair_live",true,true);
        let (missing,missing_copy)=fixture("m_repair_missing",false,true);
        let (ended,ended_copy)=fixture("m_repair_ended",true,true);
        let (wrong,wrong_copy)=fixture("m_repair_wrong",true,false);
        let build=||{
            let mut s=State::default();
            s.data=Some(store.clone());s.browser.initialized=true;s.home.folder_path=Some(root.to_string_lossy().into_owned());
            Box::new(rune::Runtime::new(s,crate::view,(1219.0,800.0),rune::Env::new(true,1.0)))
        };
        // A lost fresh answer does not authorize deletion, even after
        // the operation repaired a receipt. A later launch may check.
        let mut rt=build();let mut first=true;
        rt.state.compare.startup_live_read=Some(Box::new(move ||{
            if std::mem::take(&mut first){Ok(vec![])}else{Err("Fixture owner disappeared".into())}
        }));
        rt.update(|s,_|{recover_once_joined(s);recover_after_join(s);});
        rt.update(|s,_|wait_for_compares(s));
        for (id,copy,mission) in [(&live,&live_copy,"m_repair_live"),(&missing,&missing_copy,"m_repair_missing"),
            (&ended,&ended_copy,"m_repair_ended"),(&wrong,&wrong_copy,"m_repair_wrong")]{
            let row=rows.get(id).unwrap().unwrap();
            assert_eq!(row.slots[0].mission_ids,[mission],"startup repairs the exact lost receipt");
            assert!(!row.settled&&copy.is_dir(),"unknown fresh owner keeps the copy");
        }
        drop(rt);
        // Lose the end's index write again on a distinct child to prove
        // that one successful recovery does not require a second launch.
        let (later,later_copy)=fixture("m_repair_later",true,true);
        let mut rt=build();
        let reads=Arc::new(std::sync::atomic::AtomicUsize::new(0));let seen=reads.clone();
        rt.state.compare.startup_live_read=Some(Box::new(move ||{
            // The initial read missed the new child; only a fresh read
            // after reconciliation knows its exact admitted mission.
            Ok(if seen.fetch_add(1,Ordering::AcqRel)==0{vec![]}else{vec!["m_repair_live".into()]})
        }));
        rt.update(|s,_| {recover_once_joined(s);recover_after_join(s);});
        rt.update(|s,_|wait_for_compares(s));
        assert!(reads.load(Ordering::Acquire)>=6);
        for (id,mission) in [(&live,"m_repair_live"),(&missing,"m_repair_missing"),(&ended,"m_repair_ended"),(&wrong,"m_repair_wrong"),(&later,"m_repair_later")]{
            assert_eq!(rows.get(id).unwrap().unwrap().slots[0].mission_ids,[mission],"startup repairs the exact lost receipt");
        }
        assert!(!rows.get(&live).unwrap().unwrap().settled && live_copy.is_dir(),"fresh live answer keeps the copy");
        assert!(!rows.get(&missing).unwrap().unwrap().settled && missing_copy.is_dir(),"an absent owner is not an end receipt");
        assert!(!rows.get(&wrong).unwrap().unwrap().settled && wrong_copy.is_dir(),"a changed copy receipt is not authority");
        assert!(rows.get(&ended).unwrap().unwrap().settled && !ended_copy.exists(),"known completed copy settles");
        assert!(rows.get(&later).unwrap().unwrap().settled && !later_copy.exists(),"newly repaired completed copy settles in this same startup");
        drop(rt);let _=std::fs::remove_dir_all(root);
    }

    // main/index.ts:8388; compare-reruns.ts:183–196. At launch
    // interrupted reruns settle and their copies disappear; a live
    // engine-owned run or unknown engine ownership keeps its copy.
    #[test]
    fn job217_interrupted_comparison_reruns_are_recovered_by_real_startup_even_from_home() {
        let root = std::env::temp_dir().join(format!("comparison-recovery-{}", locust_core::invariants::unique_nanos()));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let cmp_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
        let route = || CompareRoute {
            runtime: "codex".into(), model: "account-default".into(), account: None,
            effort: None, label: None, mode: None, instructions: None, why: None, skill: None,
        };
        let create = |rerun_of| cmp_store.create(CreateCompareInput {
            teammate_id: None, prompt: "Read the fixture".into(), routes: vec![route(), route()],
            changes: true, changes_in: Some(ChangesIn::Copy), blind: false, base: None, rerun_of,
        }).unwrap();
        let origin = create(None);
        let ended = create(Some(origin.compare_id.clone()));
        let alive = create(Some(origin.compare_id.clone()));
        cmp_store.add_turn(&ended.compare_id, CompareSlotId::A, "m_recovery_interrupted").unwrap();
        cmp_store.add_turn(&alive.compare_id, CompareSlotId::A, "m_recovery_alive").unwrap();
        // The interrupted ledger has no terminal event (a kill), so ledger
        // state alone cannot decide whether its process still exists.
        std::fs::create_dir_all(store.ledger_dir().unwrap()).unwrap();
        let made = serde_json::json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
            "missionId":"m_recovery_interrupted","runtime":"codex","model":"account-default",
            "prompt":"Read the fixture","createdAt":"2026-01-01T00:00:00Z"}});
        std::fs::write(store.ledger_dir().unwrap().join("m_recovery_interrupted.jsonl"), format!("{made}\n")).unwrap();
        let copy = |cmp: &Compare| compare_root(&store).join(locust_core::compare::compare_tree_id(&cmp.compare_id, CompareSlotId::A));
        for cmp in [&origin,&ended,&alive] {
            std::fs::create_dir_all(copy(cmp)).unwrap();
            std::fs::write(copy(cmp).join("retained.txt"), "fixture").unwrap();
        }
        let build = || {
            let mut s = State::default();
            s.data = Some(store.clone());
            s.browser.initialized = true;
            s.home.folder_path = Some(root.to_string_lossy().into_owned());
            s.settings_panel.agents = Some(Vec::new());
            Box::new(rune::Runtime::new(s, crate::view, (1219.0,800.0), rune::Env::new(true,1.0)))
        };
        // The very first startup cannot mistake a failed owner read for
        // an authoritative empty running set.
        let mut rt = build();
        rt.state.compare.startup_live_read = Some(Box::new(|| Err("Engine owner unavailable".into())));
        let (wake,woke) = mpsc::channel();
        rt.update(|s,_| crate::setup_presentation(s, Arc::new(move || {let _=wake.send(());}), true));
        assert!(rt.state.compare.list_asked.is_none() && rt.state.compare.recover_when_joined,
            "before the engine is joined nobody can say what runs, so nothing is asked");
        rt.update(|s,_| land_team(s, crate::Kind::Door));
        assert!(rt.state.compare.list_asked.is_none(), "another app's roster joined no engine");
        rt.update(|s,_| land_team(s, crate::Kind::Native));
        assert_eq!(rt.state.compare.list_asked, compare_list_scope(&rt.state),
            "the joined engine's team asks for the first list and recovery");
        rt.update(|s,_| wait_for_compares(s));
        assert!(copy(&ended).is_dir());
        assert!(!cmp_store.get(&ended.compare_id).unwrap().unwrap().settled);
        drop(rt);
        drop(woke);

        let mut rt = build();
        // Keep this worker occupied to force startup recovery to be queued.
        // A refresh while it is queued must not erase the cleanup request.
        let (list_entered,list_started) = mpsc::channel();
        let (list_release,list_held)=mpsc::channel();
        rt.state.compare.list_test_gate=Some(Box::new(move || {
            list_entered.send(()).unwrap();
            list_held.recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        rt.update(|s,_| reload_compares(s));
        list_started.recv_timeout(Duration::from_secs(30)).unwrap();
        let (entered,started) = mpsc::channel();
        let (release,held) = mpsc::channel();
        let caller = std::thread::current().id();
        rt.state.compare.startup_live_read = Some(Box::new(move || {
            assert_ne!(caller,std::thread::current().id());
            entered.send(()).unwrap();
            held.recv_timeout(Duration::from_secs(30)).unwrap();
            Ok(vec!["m_recovery_alive".to_string()])
        }));
        let (wake,woke) = mpsc::channel();
        rt.update(|s,_| crate::setup_presentation(s, Arc::new(move || {let _=wake.send(());}), true));
        rt.update(|s,_| land_team(s, crate::Kind::Native));
        rt.update(|s,_| reload_compares(s));
        list_release.send(()).unwrap();
        started.recv_timeout(Duration::from_secs(30)).expect("a queued startup recovery survives the explicit refresh");
        rt.frame(0.05);
        assert!(rt.find("app-body").is_some(),"the window still draws while the owner is held");
        assert!(copy(&ended).is_dir());
        assert!(!cmp_store.get(&ended.compare_id).unwrap().unwrap().settled);
        while woke.try_recv().is_ok() {}
        release.send(()).unwrap();
        let until=Instant::now()+Duration::from_secs(30);
        loop {
            rt.update(|s,_| { poll_compare_list(s); });
            if rt.state.compare.loaded { break; }
            woke.recv_timeout(until.saturating_duration_since(Instant::now())).expect("the complete startup receipt must wake the window");
        }
        assert!(cmp_store.get(&ended.compare_id).unwrap().unwrap().settled);
        assert!(!copy(&ended).exists(),"interrupted rerun's own copy is removed");
        assert!(!cmp_store.get(&alive.compare_id).unwrap().unwrap().settled);
        assert!(copy(&alive).is_dir(),"a surviving owner is not tidied");
        assert!(copy(&origin).is_dir(),"the scored origin is not a rerun");
        assert!(rt.state.compare.compares.iter().any(|c| c.compare_id == ended.compare_id && c.settled),"first true window list contains the saved settlement");
        drop(rt);
        for cmp in [&origin,&ended,&alive] {
            let _=remove_compare_copies(&cmp.compare_id,&compare_root(&store));
        }
        let _=std::fs::remove_dir_all(root);
    }
}

#[path="desk_compare_write.rs"]
mod desk_compare_write;
pub(super) use desk_compare_write::{CHANNELS as DESK_WRITE_CHANNELS,write as desk_write};
