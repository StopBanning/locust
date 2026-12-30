use super::*;
use serde_json::{Value, json};
use std::path::PathBuf;
#[path = "team_voice_preview.rs"]
pub(crate) mod voice_preview;
type RosterOwners = std::collections::HashMap<String, String>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadKind { Month, Spend, Memory, Full }

#[derive(Clone, PartialEq, Eq)]
struct ReadScope {
    root: PathBuf,
    electron: PathBuf,
    folder: Option<String>,
}
impl ReadScope {
    fn current(s: &State) -> Option<Self> {
        let store = s.data.as_ref()?;
        Some(Self { root: store.root().to_owned(), electron: store.electron().to_owned(), folder: s.home.folder_path.clone() })
    }
}
struct ProfileRead {
    team: Value,
    memories: Value,
    changed_since: std::collections::HashMap<String, Vec<String>>,
    routines: crate::routines_panel::TeamRoutineRead,
    rules: Result<Vec<crate::approval_rules::ApprovalRule>, String>,
}
struct ReadAnswer {
    month: Option<Result<Vec<locust_core::usage::UsageTurn>, String>>,
    roster: Option<(RosterOwners, RosterOwners)>,
    profile: Option<Result<ProfileRead, String>>,
    memories: Option<Result<Value, String>>,
}
pub(super) struct TeamActivity {
    scope: ReadScope,
    kind: ReadKind,
    routine_revision: u64,
    rule_revision: u64,
    team_revision: u64,
    note_at_press: String,
    answer: Result<ReadAnswer, String>,
}

#[derive(Clone, PartialEq, Eq)]
struct LessonScope {
    root: PathBuf,
    electron: PathBuf,
    teammate: String,
}
type Lessons = Vec<locust_core::tune::PublicTuneLesson>;
#[derive(Default)]
struct ShownLessons {
    value: Lessons,
    #[cfg(test)]
    reads: usize,
}
impl ShownLessons {
    fn value(&self) -> &Lessons { &self.value }
}
#[derive(Default)]
struct LessonWorker {
    scope: Option<LessonScope>,
    cache: crate::draw_cache::DiskValue<Option<Lessons>>,
}
pub(super) struct LessonRead {
    scope: LessonScope,
    value: Option<Lessons>,
    #[cfg(test)]
    reads: usize,
}

type SkillResult = Result<Vec<locust_core::tune::PublicTeammateSkill>, String>;
#[derive(Default)]
struct ShownSkills {
    value: Option<SkillResult>,
    #[cfg(test)]
    body_reads: usize,
}
impl ShownSkills {
    fn value(&self) -> &Option<SkillResult> { &self.value }
}
#[derive(Default)]
struct SkillWorker {
    index: crate::draw_cache::DiskValue<Option<Result<locust_core::teammate_skills::EditIndex, String>>>,
    skills: crate::draw_cache::DiskValue<Option<SkillResult>>,
}
pub(super) struct SkillRead {
    scope: LessonScope,
    value: SkillResult,
    #[cfg(test)]
    body_reads: usize,
}

#[derive(Default)]
pub(super) struct Panel {
    remove_action: Option<RemoveAction>,
    #[cfg(test)]
    remove_hold: Option<Box<dyn FnOnce()+Send>>,
    pub model_open: bool,
    pub route_changed: bool,
    pub(super) month_job: Latest<TeamActivity>,
    read_kind: Option<ReadKind>,
    #[cfg(test)]
    read_gate: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    pub month_turns: Vec<locust_core::usage::UsageTurn>,
    pub month_error: Option<String>,
    pub month_read: Option<std::time::Instant>,
    pub limit: TextEdit,
    pub memory_tab: bool,
    /// Where "Tidy up…" was last laid out, in window points after scrolling: its menu hangs from it.
    tidy_at: [f32; 4],
    /// 0 teammates, 1 memory, 2 saved approvals
    pub tab: u8,
    pub entry: Value,
    /// The record the form opened on, as it was saved: Save writes only what differs from it.
    opened: Value,
    pub fields: Vec<TextEdit>,
    pub note: TextEdit,
    /// The saved About you the box was last filled with: anything else in it is a draft.
    note_shown: String,
    pub memory: TextEdit,
    pub editing: Option<String>,
    lesson_teammate: Option<String>,
    lessons: ShownLessons,
    lesson_scope: Option<LessonScope>,
    pub(super) lesson_job: Latest<LessonRead>,
    lesson_worker: std::sync::Arc<std::sync::Mutex<LessonWorker>>,
    #[cfg(test)]
    lesson_gate: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    skill_teammate: Option<String>,
    skill_problem: Option<String>,
    skill_scope: Option<LessonScope>,
    pub(super) skill_job: Latest<SkillRead>,
    skill_worker: std::sync::Arc<std::sync::Mutex<SkillWorker>>,
    skills: ShownSkills,
    #[cfg(test)]
    skill_gate: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    pub team: Value,
    pub(super) team_revision: u64,
    pub memories: Value,
    pub rules: Vec<crate::approval_rules::ApprovalRule>,
    rules_problem: Option<String>,
    rule_removals: RuleRemovals,
    tried_rule: RuleTrial,
    pub confirming_remove_all: bool,
    /// Forget everything, pressed once: `Some("workspace")` for this folder, `Some("all")` for every memory (MemoryScreen
    /// confirmClear), asking before it forgets.
    pub confirming_clear: Option<&'static str>,
    pub error: String,
    memory_error: Option<String>,
    /// The edit form is open (a teammate's pencil, or New teammate); closed, the Team screen is the cards alone.
    pub form_open: bool,
    voice_preview: voice_preview::Preview,
    home_form_visit: Option<u64>,
    pending_form: Option<FormRead>,
    form_generation: u64,
    form_origin: Option<(ReadScope, u64)>,
    form_write: Option<FormWrite>,
    form_write_close_result: Option<Result<(), String>>,
    form_write_blocked: bool,
    /// What the open form itself said in `error`: it goes away with the form.
    form_said: Option<String>,
    #[cfg(test)]
    form_write_hold: Option<Box<dyn FnOnce() + Send>>,
    #[cfg(test)]
    form_saved_hold: Option<Box<dyn FnOnce() + Send>>,
    #[cfg(test)]
    form_read_gate: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    /// The teammate whose remove button was pressed once, asking before it removes (Electron's armed confirm).
    pub removing: Option<String>,
    removing_at: Option<RosterPress>,
    #[cfg(test)]
    roster_press_ms: u32,
    /// How memory is kept (`memoryMode`: auto, ask, off), read with the team.
    pub memory_mode: String,
    /// The saved account id for Claude Code / Codex teammates (`None` = this computer's sign-in).
    pub account: Option<String>,
    /// Whether the Share your team card modal is open.
    pub share_card_open: bool,
    /// Frozen public card: neither the frame nor the worker reads the roster after Share.
    share_card_payload: Value,
    share_card_generation: u64,
    share_card_busy: bool,
    share_card_said: Option<String>,
    pub share_card_job: Latest<(u64, String)>,
    share_card_exports: Vec<Latest<(u64, String)>>,
    #[cfg(test)]
    share_card_draw: Option<ShareCardDraw>,
    /// A1.3: for each memory id, the files it names that changed since it was written, checked in the open folder
    /// when the screen loads (never per frame).
    pub changed_since: std::collections::HashMap<String, Vec<String>>,
    /// What a teammate's last reply did to memory (memory_card::memory_changed_notice), shown at the top until
    /// dismissed; and whether it points at something waiting, so it goes once nothing waits (0.372).
    pub memory_notice: Option<String>,
    pub memory_notice_waits: bool,
    /// In-memory read-only merge of the two profiles' owner maps.
    roster_owners: std::collections::HashMap<String, String>,
    roster_width: Option<f32>,
    #[cfg(test)]
    pub(super) roster_now: Option<chrono::DateTime<chrono::Utc>>,
    /// When each teammate last ran, read from the records the team's `missionOwners` names when the screen loads
    /// (`teammate_work::recorded_last_runs`), listed as a conversation or not: a card's Runs counts them all.
    pub last_runs: std::collections::HashMap<String, String>,
    /// The memory being edited in its own row, and its words so far (MemoryScreen.tsx `editing`).
    pub memory_editing: Option<String>,
    pub memory_edit: TextEdit,
    /// Remember something's place: Everywhere when true, this folder otherwise (MemoryScreen.tsx `draftScope`).
    pub memory_everywhere: bool,
    /// What About you's last save said, and whether it was a refusal (AboutYouCard `said`, `refused`).
    pub about_said: Option<(String, bool)>,
    /// What a Custom teammate does, in its own words (NewTeammateDialog.tsx `roleTitle`).
    pub role_title: TextEdit,
    /// The teammate whose waiting button is under the pointer: its Answer is underlined (shell.css:16737-16739).
    answer_hover: Option<String>,
    /// What adding a team from an image did, said on the Team screen under its header (App.tsx:8024-8054 `teamNotice`).
    pub team_notice: Option<String>,
    team_import_picking: bool,
    team_import: Option<TeamImport>,
    #[cfg(test)]
    import_hold: Option<Box<dyn FnOnce() + Send>>,
    #[cfg(test)]
    import_read_hold: Option<Box<dyn FnOnce() + Send>>,
    #[cfg(test)]
    import_after_read_hold: Option<Box<dyn FnOnce() + Send>>,
}
// Electron SavedApprovalRules.tsx:164–172 limits user edits on this field, not submitted commands elsewhere.
struct RuleTrial(TextEdit);

impl Default for RuleTrial {
    fn default() -> Self {
        Self(TextEdit::default().html_input_max_length(500))
    }
}

fn field(value: &str) -> TextEdit {
    let mut edit = TextEdit::default();
    edit.replace_text(value);
    edit
}
pub(super) fn open(s: &mut State) {
    s.people_panel.tried_rule = RuleTrial::default();
    crate::pages::show(s, crate::pages::Page::Team);
    request_profile(s);
    edit(s, None);
    s.people_panel.form_open = false;
    s.people_panel.removing = None;
}
/// The rail selects Team, rather than reopening the last section (for instance after a Memory tidy turn).
pub(super) fn open_team(s: &mut State) {
    open(s);
    s.people_panel.tab = 0;
    s.people_panel.memory_tab = false;
}

/// Settings → Memory → Open memory (Screens.tsx onOpenMemory). Ctrl+5 remains a separate entry.
pub(super) fn open_memory(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Conversation);
    open(s);
    s.people_panel.tab = 1;
    s.people_panel.memory_tab = true;
    s.people_panel.memory_error = None;
}

/// New/Edit only read the roster on the worker, with the exact press's
/// store, page visit and teammate held until its answer returns.
struct FormRead {
    scope: ReadScope,
    visit: u64,
    home: bool,
    teammate: Option<String>,
    revision: u64,
    job: Latest<Result<Value, String>>,
}

const STILL_SAVING: &str = "A teammate is still being saved. Try again in a moment.";
const SAVED_WITHOUT_INTERVIEW: &str = "The teammate was saved. The interview was not started.";

fn request_form(s: &mut State, home: bool, teammate: Option<String>) {
    if s.people_panel.form_write.is_some() {
        if home { s.status = STILL_SAVING.into(); s.status_tone = StatusTone::Amber; }
        else { s.people_panel.error = STILL_SAVING.into(); }
        return;
    }
    close_form(s);
    s.people_panel.team_notice = None;
    s.people_panel.pending_form = None;
    let Some(scope) = ReadScope::current(s) else {
        s.people_panel.error = "Native data folder could not be determined.".into();
        return;
    };
    let store = s.data.as_ref().unwrap().clone();
    // An older general profile read cannot supply the roster of this press.
    s.people_panel.month_job.cancel();
    s.people_panel.read_kind = None;
    let job = s.people_panel.month_job.sibling();
    #[cfg(test)]
    let gate = s.people_panel.form_read_gate.clone();
    job.request((), move |()| {
        #[cfg(test)]
        if let Some(gate) = gate { gate(); }
        people::team(&store)
    });
    s.people_panel.pending_form = Some(FormRead {
        scope, visit: s.page_visit, home, teammate, revision: s.people_panel.team_revision, job,
    });
}

fn poll_form(s: &mut State) -> bool {
    let Some(asked) = s.people_panel.pending_form.as_ref() else { return false; };
    let same_page = if asked.home {
        crate::pages::is(s, crate::pages::Page::Home) || crate::pages::is(s, crate::pages::Page::Conversation)
    } else {
        crate::pages::is(s, crate::pages::Page::Team) && !s.people_panel.memory_tab && s.people_panel.tab != 2
    };
    if !same_page || s.page_visit != asked.visit || ReadScope::current(s).as_ref() != Some(&asked.scope) {
        s.people_panel.pending_form = None;
        return false;
    }
    if asked.job.is_pending() { return false; }
    let asked = s.people_panel.pending_form.take().unwrap();
    if s.people_panel.team_revision != asked.revision {
        // A newer explicit local roster change wins; ask once more for the
        // still-current press rather than filling a form from its old read.
        request_form(s, asked.home, asked.teammate);
        return false;
    }
    match asked.job.take().unwrap_or_else(|| Err("Your team could not be read.".into())) {
        Ok(team) => {
            show_saved_note(&mut s.people_panel, &saved_note(&team));
            s.people_panel.team = team;
            s.people_panel.team_revision = s.people_panel.team_revision.wrapping_add(1);
            s.people_panel.error.clear();
            // Removed meanwhile: never open a blank creation form for Edit.
            if asked.teammate.as_ref().is_some_and(|id| !s.people_panel.team["teammates"].as_array()
                .is_some_and(|rows| rows.iter().any(|row| row["teammateId"].as_str() == Some(id.as_str())))) {
                return true;
            }
            edit(s, asked.teammate.as_deref());
            crate::connectors_section::request_first(s);
            s.people_panel.removing = None;
            if asked.home { s.people_panel.home_form_visit = Some(asked.visit); }
            request_profile(s);
        }
        Err(why) => s.people_panel.error = why,
    }
    true
}

#[cfg(test)]
pub(super) fn wait_for_form_test(s: &mut State) {
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while s.people_panel.pending_form.is_some() {
        poll_form(s);
        assert!(std::time::Instant::now() < until, "the form roster read did not land");
        std::thread::yield_now();
    }
}

pub(super) fn open_new(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Team);
    s.people_panel.tab = 0;
    s.people_panel.memory_tab = false;
    // What went wrong before this form opened is not about it. A team that cannot be read still says so.
    s.people_panel.error.clear();
    request_form(s, false, None);
}

/// App.tsx:10090–10093: the first Home teammate opens the create dialog without leaving Home.
pub(super) fn open_home_new(s: &mut State) {
    s.people_panel.error.clear();
    request_form(s, true, None);
}

/// App.tsx:11610–11624 (3f8b2e0b2): New/Edit teammate is mounted in the
/// shell, not inside the Team or Home workroom that opened it.
pub(super) fn teammate_dialog(s: &State, p: &Palette) -> Option<El> {
    teammate_dialog_open(s).then(|| teammate_dialog_layer(s, p))
}

pub(super) fn teammate_dialog_open(s: &State) -> bool {
    let panel = &s.people_panel;
    let from_home = (crate::pages::is(s, crate::pages::Page::Home) || crate::pages::is(s, crate::pages::Page::Conversation))
        && panel.home_form_visit == Some(s.page_visit);
    let from_team = crate::pages::is(s, crate::pages::Page::Team)
        && !panel.memory_tab && panel.tab != 2 && panel.home_form_visit.is_none();
    panel.form_open && (from_home || from_team)
}

pub(super) fn set_voice_preview_waker(s: &State, waker: rune::Waker) {
    s.people_panel.voice_preview.set_waker(waker.clone());
    s.settings_panel.voice.talk_preview.set_waker(waker);
}

pub(super) fn poll_voice_preview(s: &mut State, tx: &mut Tx) -> bool {
    voice_preview::poll(voice_preview::Picker::Teammate, s, tx)
        | voice_preview::poll(voice_preview::Picker::Talk, s, tx)
}

pub(super) fn open_edit(s: &mut State, id: &str) {
    crate::pages::show(s, crate::pages::Page::Team);
    s.people_panel.tab = 0;
    s.people_panel.memory_tab = false;
    s.people_panel.error.clear();
    request_form(s, false, Some(id.to_owned()));
}
pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = poll_rule_removals(s) | poll_rule_read(s) | poll_share_card(s) | poll_remove(s);
    changed |= refresh_edit_lessons(s);
    changed |= refresh_edit_skills(s);
    // What a finished reply did to memory (memory-reader.ts `memory-changed`): the newest says the Memory screen's notice.
    for update in locust_core::engine_api::api().memory_changes() {
        heard_memory_changed(s, &update);
        changed = true;
    }
    changed |= poll_form(s);
    changed |= poll_profile(s);
    if s.people_panel.pending_form.is_none() && crate::pages::is(s, crate::pages::Page::Team) && s.people_panel.month_read.is_none_or(|at| at.elapsed() >= Duration::from_secs(30)) {
        request_month(s);
    }
    changed
}
/// The Memory screen's notice for one memory-changed update, and whether it points at something waiting.
pub(super) fn heard_memory_changed(s: &mut State, changed: &locust_core::people::MemoryChanged) {
    fn strs(list: &[String]) -> Vec<&str> {
        list.iter().map(String::as_str).collect()
    }
    let (kept, proposed, forgotten, rewritten) = (strs(&changed.kept), strs(&changed.proposed), strs(&changed.forgotten), strs(&changed.rewritten));
    let (changes, forgets, refused, about) =
        (strs(&changed.proposed_changes), strs(&changed.proposed_forgets), strs(&changed.tidy_refused), strs(&changed.about_you_suggested));
    let update = crate::memory_card::MemoryChangedUpdate {
        by: &changed.by,
        kept: &kept,
        proposed: &proposed,
        forgotten: &forgotten,
        rewritten: &rewritten,
        proposed_changes: &changes,
        proposed_forgets: &forgets,
        proposed_tidy: changed.proposed_tidy,
        tidy_refused: &refused,
        about_you_suggested: &about,
    };
    s.people_panel.memory_notice = crate::memory_card::memory_changed_notice(&update);
    s.people_panel.memory_notice_waits = crate::memory_card::notice_waits(&update);
    // The screen reads memory again, so what changed is drawn with the notice.
    if crate::pages::is(s, crate::pages::Page::Team) {
        request_profile(s);
    } else {
        refresh_memories(s);
    }
}
/// The thread reads saved memories even when the Memory screen has never been opened.
pub(super) fn refresh_memories(s: &mut State) {
    request_read(s, ReadKind::Memory);
}

fn request_profile(s: &mut State) {
    // App.tsx:3915–3941,3958–3968,4656–4695: refreshes only
    // adopt a successful answer, without blocking the renderer or losing its last list.
    if s.data.is_none() {
        s.people_panel.error = "Native data folder could not be determined.".into();
        return;
    }
    request_read(s, ReadKind::Full);
}
fn request_month(s: &mut State) {
    if s.people_panel.read_kind.is_none() { request_read(s, ReadKind::Month); }
}
fn request_read(s: &mut State, kind: ReadKind) {
    // The write worker carries a full receipt. No older periodic read may
    // overwrite it or advance the revision while this operation is in flight.
    if s.people_panel.form_write.is_some() { return; }
    let (Some(store), Some(scope)) = (s.data.clone(), ReadScope::current(s)) else { return };
    let panel = &mut s.people_panel;
    // One Latest drives all the reads serially. A newer memory change
    // while the Team read is pending must refresh that whole profile, not
    // replace it with a memory-only response and strand the open page.
    let kind = match (panel.read_kind, kind) {
        (Some(ReadKind::Full), _) | (_, ReadKind::Full) => ReadKind::Full,
        (Some(ReadKind::Month | ReadKind::Spend), ReadKind::Memory) => ReadKind::Full,
        (_, next) => next,
    };
    panel.read_kind = Some(kind);
    if kind != ReadKind::Memory { panel.month_read = Some(std::time::Instant::now()); }
    let routine_revision = s.routines.read_revision;
    let rule_revision = panel.rule_removals.revision;
    let team_revision = panel.team_revision;
    let note_at_press = panel.note.text.clone();
    #[cfg(test)]
    let gate = panel.read_gate.clone();
    panel.month_job.request((store, scope), move |(store, scope)| {
        let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let answer = read_profile(&store, kind, scope.folder.as_deref());
            #[cfg(test)]
            if let Some(gate) = gate { gate(); }
            answer
        })).map_err(|_| "The saved team and memory could not be read.".to_owned());
        TeamActivity { scope, kind, routine_revision, rule_revision, team_revision, note_at_press, answer }
    });
}
/// What the month is added up from, each turn on whoever ran it.
fn month_turns(store: &crate::store::Store) -> Result<Vec<locust_core::usage::UsageTurn>, String> {
    let owners = people::team(store).map_or(Value::Null, |team| team["missionOwners"].clone());
    locust_core::usage_ledger::usage_turns_owned(store, &owners, false)
}
fn read_profile(store: &crate::store::Store, kind: ReadKind, folder: Option<&str>) -> ReadAnswer {
    read_profile_with_team(store, kind, folder, None)
}
fn read_profile_with_team(store: &crate::store::Store, kind: ReadKind, folder: Option<&str>, team: Option<Result<Value,String>>) -> ReadAnswer {
    let mut answer = ReadAnswer { month: None, roster: None, profile: None, memories: None };
    match kind {
        ReadKind::Memory => answer.memories = Some(people::memories(store)),
        ReadKind::Spend => answer.month = Some(month_turns(store)),
        ReadKind::Month => {
            answer.roster = people::team(store).ok().map(|team| roster_activity(store, &team));
            answer.month = Some(month_turns(store));
        }
        ReadKind::Full => {
            answer.profile = Some((|| {
                // Use the same team read for profile and activity; no
                // second ledger scan on the UI or in another month job.
                let team = team.unwrap_or_else(|| people::team(store))?;
                let memories = people::memories(store)?;
                let changed_since = changed_in_folder(&memories, folder);
                answer.roster = Some(roster_activity(store, &team));
                Ok(ProfileRead { team, memories, changed_since,
                    routines: crate::routines_panel::read_for_team(store),
                    rules: crate::approval_rule_store::list(store),
                })
            })());
            answer.month = Some(month_turns(store));
        }
    }
    answer
}
fn poll_profile(s: &mut State) -> bool {
    let Some(receipt) = s.people_panel.month_job.take() else { return false };
    s.people_panel.read_kind = None;
    land_profile(s,receipt)
}
fn land_profile(s:&mut State,receipt:TeamActivity)->bool {
    if ReadScope::current(s).as_ref() != Some(&receipt.scope) {
        // Never land folder-derived facts after the project/profile changed.
        // The newly shown team/thread gets its own answer through this same reader.
        if crate::pages::is(s, crate::pages::Page::Team) { request_profile(s); }
        else if s.ledger.is_some() { refresh_memories(s); }
        return false;
    }
    let answer = match receipt.answer {
        Ok(answer) => answer,
        Err(why) => {
            if receipt.kind == ReadKind::Memory { return false; }
            if !s.people_panel.form_write_blocked { s.people_panel.error = why; }
            return true;
        }
    };
    let panel = &mut s.people_panel;
    let same_team = panel.team_revision == receipt.team_revision;
    if same_team && let Some((owners, last_runs)) = answer.roster {
        panel.roster_owners = owners;
        panel.last_runs = last_runs;
    }
    if let Some(month) = answer.month {
        match month {
            Ok(turns) => { panel.month_turns = turns; panel.month_error = None; }
            Err(e) => { panel.month_error = Some(e); } // keep the last reading, never an empty spend list for a failed read
        }
    }
    if let Some(Ok(memories)) = answer.memories { panel.memories = memories; }
    if let Some(profile) = answer.profile {
        match profile {
            Ok(profile) => {
                // Never erase the note the person has started typing, before the read or while it was held.
                if panel.note.text == receipt.note_at_press {
                    let saved = if same_team { saved_note(&profile.team) } else { saved_note(&panel.team) };
                    show_saved_note(panel, &saved);
                }
                if same_team {
                    panel.team_revision = panel.team_revision.wrapping_add(1);
                    panel.team = profile.team;
                }
                panel.memory_mode = panel.team["settings"]["memoryMode"].as_str().unwrap_or(crate::workspace_settings::DEFAULT_MEMORY_MODE).to_owned();
                panel.changed_since = profile.changed_since;
                panel.memories = profile.memories;
                if !panel.form_write_blocked { panel.error.clear(); }
                if panel.rule_removals.revision == receipt.rule_revision {
                    panel.rule_removals.revision = panel.rule_removals.revision.wrapping_add(1);
                    match profile.rules {
                        Ok(rules) => { panel.rules = rules; panel.rules_problem = None; panel.rule_removals.held_scope=Some((receipt.scope.root.clone(),receipt.scope.electron.clone())); }
                        Err(_) => panel.rules_problem = Some("The saved rules could not be read. Every card asks until they can.".into()),
                    }
                }
                crate::routines_panel::land_team_read(s, receipt.routine_revision, profile.routines);
                // Account service is a separate, already owned settings service.
                agent_accounts_card::reload(s);
                if !same_team && crate::pages::is(s, crate::pages::Page::Team) { request_month(s); }
            }
            Err(e) if !panel.form_write_blocked => panel.error = e,
            Err(_) => {},
        }
    }
    true
}

#[cfg(test)]
pub(super) fn wait_for_profile_test(s: &mut State) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while s.people_panel.read_kind.is_some() {
        poll_profile(s);
        assert!(std::time::Instant::now() < deadline, "team/memory read did not answer");
        std::thread::yield_now();
    }
}

fn month_spend(s: &State, id: &str) -> Option<locust_core::spend::Spend> {
    if s.people_panel.month_error.is_some() { return None; }
    let month = locust_core::spend::month_of(&chrono::Local::now().to_rfc3339())?;
    locust_core::teammate_month::spend_for_month(&s.people_panel.month_turns, &month, |conversation| s.people_panel.team["missionOwners"][conversation] == id)
}
fn saved_note(team: &Value) -> String {
    team["settings"]["aboutYou"].as_str().unwrap_or("").to_owned()
}
/// Words in the About you box that are not saved yet: neither what the box was filled with nor what the known team holds.
/// (The team can be known before the box is ever filled, so an empty box is not taken for a note being cleared.)
fn note_is_a_draft(panel: &Panel) -> bool {
    let words = panel.note.text.trim();
    words != panel.note_shown.trim() && words != saved_note(&panel.team).trim()
}
/// The About you box follows the saved note, and a draft stays as it is typed. Asked before the known team is replaced.
fn show_saved_note(panel: &mut Panel, saved: &str) {
    if !note_is_a_draft(panel) || panel.note.text.trim() == saved.trim() {
        panel.note = field(saved);
    }
    panel.note_shown = saved.to_owned();
}
fn reload(s: &mut State) {
    s.people_panel.month_job.cancel();
    s.people_panel.read_kind = None;
    if s.data.is_some() { crate::routines_panel::reload_file(s); }
    let result = s
        .data
        .as_ref()
        .ok_or("Native data folder could not be determined.".into())
        .and_then(|store| {
            Ok((
                people::team(store)?,
                people::memories(store)?,
            ))
        });
    reload_rules(s);
    match result {
        Ok((team, memories)) => {
            s.people_panel.memory_mode = team["settings"]["memoryMode"].as_str().unwrap_or(crate::workspace_settings::DEFAULT_MEMORY_MODE).to_owned();
            show_saved_note(&mut s.people_panel, &saved_note(&team));
            (s.people_panel.roster_owners, s.people_panel.last_runs) =
                s.data.as_ref().map_or_else(Default::default, |store| roster_activity(store, &team));
            s.people_panel.team_revision = s.people_panel.team_revision.wrapping_add(1);
            s.people_panel.team = team;
            s.people_panel.changed_since = changed_in_folder(&memories, s.home.folder_path.as_deref());
            s.people_panel.memories = memories;
            agent_accounts_card::reload(s);
        }
        Err(e) => s.people_panel.error = e,
    }
    #[cfg(not(test))]
    request_read(s, ReadKind::Spend);
    #[cfg(test)]
    if s.people_panel.roster_now.is_none() { request_read(s, ReadKind::Spend); }
}
/// Keep activity for unlisted runs current alongside the ordinary mission summaries.
fn roster_activity(store: &locust_core::store::Store, team: &Value) -> (RosterOwners, RosterOwners) {
    let owners = people::roster_owners(store, team);
    let dirs: Vec<_> = [store.ledger_dir().ok(), Some(store.electron().join("mission-ledger"))].into_iter().flatten().collect();
    let last_runs = locust_core::teammate_work::recorded_last_runs(&owners, &dirs);
    (owners, last_runs)
}
/// Which kept memories name a file in `folder` that changed after they were written (memory_file::changed_since).
fn changed_in_folder(memories: &Value, folder: Option<&str>) -> std::collections::HashMap<String, Vec<String>> {
    let Some(folder) = folder else { return Default::default() };
    memories["memories"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["status"] == "kept")
        .filter_map(|m| {
            let at = locust_core::memory_file::last_written(m)?;
            let files = locust_core::memory_file::changed_since(std::path::Path::new(folder), m["text"].as_str()?, at);
            (!files.is_empty()).then(|| (m["memoryId"].as_str().unwrap_or("").to_owned(), files))
        })
        .collect()
}
pub(super) fn edit(s: &mut State, id: Option<&str>) {
    s.people_panel.form_generation = s.people_panel.form_generation.wrapping_add(1);
    s.people_panel.form_write_blocked = false;
    s.people_panel.form_origin = ReadScope::current(s).map(|scope| (scope, s.page_visit));
    crate::pet_picks::editor_opened(s);
    s.people_panel.voice_preview.reset();
    s.people_panel.skill_problem = None;
    let mut entry = id.and_then(|id|s.people_panel.team["teammates"].as_array()?.iter().find(|t|t["teammateId"] == id)).cloned().unwrap_or_else(||json!({"teammateId":"","role":"Research & Briefs"}));
    if id.is_none() {
        let taken: Vec<&str> = s.people_panel.team["teammates"].as_array().into_iter().flatten().filter_map(|t| t["hue"].as_str()).collect();
        entry["hue"] = json!(people::fresh_hue(&taken));
    }
    // The keys field is drawn for the teammate being edited; a new one has no id to keep keys under yet.
    s.people_panel.editing = entry["teammateId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned);
    s.people_panel.opened = entry.clone();
    // teammate-store.ts:448: an agent that does not read is none picked, so the form shows the chat box's.
    if !entry["route"].is_null() && !native::route_reads(&entry["route"]) && let Some(fields) = entry.as_object_mut() {
        fields.remove("route");
    }
    // The look is generated, then owned: whatever the preview shows at Create or Save is what is saved.
    entry["avatar"] = crate::look_picker::opening_avatar(&entry, id.is_none());
    s.people_panel.fields = [
        entry["name"].as_str().unwrap_or(""),
        entry["role"].as_str().unwrap_or("Custom"),
        entry["instructions"].as_str().unwrap_or(""),
        entry["route"]["runtime"].as_str().unwrap_or("codex"),
        entry["route"]["model"]
            .as_str()
            .unwrap_or("account-default"),
        entry["route"]["effort"].as_str().unwrap_or(""),
        entry["route"]["mode"].as_str().unwrap_or("ask"),
        entry["folder"].as_str().unwrap_or(""),
    ]
    .into_iter()
    .map(field)
    .collect();
    // NewTeammateDialog.tsx:407–409 focuses Name each time the form mounts.
    s.people_panel.fields[0].focused = true;
    s.people_panel.account = entry["route"]["account"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    s.people_panel.role_title = field(entry["roleTitle"].as_str().unwrap_or(""));
    // NewTeammateDialog.tsx:330–332 initializes the editable value, not just the placeholder.
    s.people_panel.limit = field(&locust_core::org_policy::monthly_limit(
        Some(&locust_core::org_policy::current()), entry["monthlyLimitUsd"].as_f64(),
    ).map(|n| format!("{n:.2}")).unwrap_or_default());
    s.people_panel.model_open = false;
    s.people_panel.route_changed = false;
    s.people_panel.entry = entry;
    s.people_panel.form_open = true;
    s.people_panel.home_form_visit = None;
    refresh_edit_lessons(s);
    refresh_edit_skills(s);
    if s.engine.is_some() && !s.models.contains_key(LEDGER_TARGET) {
        crate::open_models(s, LEDGER_TARGET.into());
        s.model_menu = None;
    }
}
fn done(s: &mut State, result: Result<(), String>) {
    match result {
        Ok(()) => {
            s.people_panel.error.clear();
            reload(s);
            if let Some(store) = &s.data {
                match people::team(store).and_then(|v| native::parse_roster(&v.to_string())) {
                    Ok(team) => {
                        s.engine = Some(Kind::Native);
                        apply_team(s, team);
                    }
                    Err(e) => s.people_panel.error = e,
                }
            }
        }
        Err(e) => s.people_panel.error = e,
    }
}
/// Own copy on or off. Only "on" is written, as Electron writes it.
fn toggle_own_copy(s: &mut State) {
    if s.people_panel.entry["worktree"] == true {
        if let Some(entry) = s.people_panel.entry.as_object_mut() {
            entry.remove("worktree");
        }
    } else {
        s.people_panel.entry["worktree"] = json!(true);
    }
}

// NewTeammateDialog.tsx:331–332,415: a managed limit is required and cannot exceed the cap.
fn dialog_limit(words: &str, cap: Option<f64>) -> Result<Option<f64>, &'static str> {
    if cap == Some(0.0) {
        return Ok(Some(0.0));
    }
    let limit = locust_core::teammate_month::parsed_limit(words)?;
    if cap.is_some_and(|cap| !limit.is_some_and(|amount| amount <= cap)) {
        return Err("Choose an amount at or below your organization's maximum.");
    }
    Ok(limit)
}

fn build_entry_from_form(s: &State) -> Option<Value> {
    let mut entry = s.people_panel.entry.clone();
    let fields = &s.people_panel.fields;
    if fields.len() != 8 {
        return None;
    }
    for (i, key) in [(0, "name"), (1, "role"), (2, "instructions"), (7, "folder")] {
        entry[key] = json!(fields[i].text.trim());
    }
    // NewTeammateDialog.tsx:390: a Custom teammate's own words for what it does, when it has some.
    let title = s.people_panel.role_title.text.trim();
    if fields[1].text.trim() == "Custom" && !title.is_empty() {
        entry["roleTitle"] = json!(title);
    } else if let Some(obj) = entry.as_object_mut() {
        obj.remove("roleTitle");
    }
    if fields[7].text.trim().is_empty()
        && let Some(obj) = entry.as_object_mut()
    {
        obj.remove("folder");
    }
    if !entry["route"].is_object() {
        entry["route"] = json!({});
    }
    for (i, key) in [(3, "runtime"), (4, "model"), (6, "mode")] {
        entry["route"][key] = json!(fields[i].text.trim());
    }
    entry["route"].as_object_mut()?.remove("effort");
    if !fields[5].text.trim().is_empty() {
        entry["route"]["effort"] = json!(fields[5].text.trim());
    }
    if matches!(fields[3].text.trim(), "claude" | "codex") {
        entry["route"]["account"] = match &s.people_panel.account {
            Some(acc) => json!(acc),
            None => Value::Null,
        };
    } else {
        entry["route"]["account"] = Value::Null;
    }
    if !s.people_panel.route_changed && s.people_panel.entry.get("route").is_none() {
        entry.as_object_mut()?.remove("route");
    }
    let policy = locust_core::org_policy::current();
    let cap = locust_core::org_policy::monthly_limit(Some(&policy), None);
    let limit = dialog_limit(&s.people_panel.limit.text, cap).ok()?;
    let editing = !entry["teammateId"].as_str().unwrap_or("").is_empty();
    let before = locust_core::org_policy::monthly_limit(Some(&policy), entry["monthlyLimitUsd"].as_f64());
    let said = if cap == Some(0.0) { json!({}) } else { locust_core::teammate_month::limit_said(limit, editing, before) };
    if let Some(value) = said.get("monthlyLimitUsd") {
        if value.is_null() { entry.as_object_mut()?.remove("monthlyLimitUsd"); }
        else { entry["monthlyLimitUsd"] = value.clone(); }
    }
    Some(entry)
}

/// The dialog shares the composer's catalog and picker; a pick edits only this form.
fn shown_route(s: &State) -> Option<locust_core::groups::GroupRoute> {
    let f = &s.people_panel.fields;
    if s.people_panel.route_changed || s.people_panel.entry["route"].is_object() {
        Some(locust_core::groups::GroupRoute {
            runtime: f.get(3)?.text.clone(), model: f.get(4)?.text.clone(),
            effort: f.get(5).map(|f| f.text.clone()).filter(|v| !v.is_empty()),
            mode: f.get(6)?.text.clone(), account: s.people_panel.account.clone(),
        })
    } else { crate::group_settings_dialog::current_composer_route(s) }
}
pub(super) fn pick_model(s: &mut State, pick: TurnPick) {
    let was = shown_route(s).unwrap_or(locust_core::groups::GroupRoute {
        runtime: "codex".into(), model: "account-default".into(), mode: "ask".into(), effort: None, account: None,
    });
    let runtime = pick.runtime.unwrap_or_else(|| was.runtime.clone());
    let same = runtime == was.runtime && pick.model == was.model;
    s.people_panel.fields[3] = field(&runtime);
    s.people_panel.fields[4] = field(&pick.model);
    s.people_panel.fields[5] = field(if same { was.effort.as_deref().unwrap_or("") } else { "" });
    // NewTeammateDialog: a mode the new route cannot run falls back to the first it offers (modesFor), else Ask.
    let offered = locust_core::mode_facts::modes_for(&runtime, None);
    s.people_panel.fields[6] = field(if locust_core::mode_facts::runs_on(&was.mode, &runtime) { &was.mode } else { offered.first().copied().unwrap_or("ask") });
    s.people_panel.account = pick.account.unwrap_or(was.account);
    s.people_panel.route_changed = true;
    s.people_panel.model_open = false;
}
fn set_form_account(s: &mut State, account: Option<String>) {
    let Some(route) = shown_route(s) else { return };
    pick_model(s, TurnPick { model: route.model, runtime: Some(route.runtime), effort: route.effort, account: Some(account) });
}
/// GPT IDs remain readable before discovery has supplied the model's own name.
fn model_fallback_name(id: &str) -> String {
    let Some(rest) = id.strip_prefix("gpt-") else { return id.to_owned() };
    let mut parts = rest.split('-');
    let mut name = format!("GPT-{}", parts.next().unwrap_or_default());
    for part in parts {
        name.push(' ');
        let mut chars = part.chars();
        if let Some(c) = chars.next() { name.extend(c.to_uppercase()); }
        name.extend(chars);
    }
    name
}
/// Fill the folder field without changing the open workspace.
fn set_form_folder(s: &mut State, folder: Option<&std::path::Path>) {
    if let Some(edit) = s.people_panel.fields.get_mut(7) {
        *edit = field(&folder.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    }
}

/// Returning to the project folder is a saved action of its own. Leave the other form edits alone.
fn reset_saved_folder(s: &mut State, id: &str) {
    let result = s.data.as_ref().ok_or("Native data folder could not be determined.".into())
        .and_then(|store| people::set_folder(store, id, None)).map(|_| ());
    if result.is_ok() {
        set_form_folder(s, None);
        for record in [&mut s.people_panel.entry, &mut s.people_panel.opened] {
            if let Some(fields) = record.as_object_mut() { fields.remove("folder"); }
        }
    }
    done(s, result);
}

fn teammate_folder_row(s: &State, p: &Palette) -> Option<El> {
    let panel = &s.people_panel;
    let id = panel.entry["teammateId"].as_str().filter(|id| !id.is_empty())?;
    s.engine.as_ref()?;
    let folder = panel.fields.get(7)?.text.trim();
    let l = crate::look::controls::Look::of(p);
    // NewTeammateDialog.tsx:847–852 and shell.css:16204–16231.
    let shown = if folder.is_empty() { "The project folder" } else { folder };
    let face = type_::BODY.mono();
    let face = if folder.is_empty() { face.italic() } else { face };
    let path = text(shown.to_owned()).key("team-folder-path").font(face)
        .color(l.c(if folder.is_empty() { "text-muted" } else { "text-primary" }))
        .grow(1.0).flex_basis(12.0 * 16.0).min_w(0.0)
        .wrap_anywhere().max_lines(2).help(shown.to_owned())
        .px(l.t.px("space-4")).py(l.t.px("space-3")).radius(l.t.px("radius-control"))
        .fill(l.c("bg-field")).border(1.0, l.c("border-control")).border_layout();
    let mut choices = row().w_full().gap(l.t.px("space-3")).center_y().flex_wrap().child(path)
        .child(crate::look::controls::button(&l, if folder.is_empty() { "Choose folder" } else { "Change" }, crate::look::controls::Tone::Neutral, false)
            .key("team-folder-choose").on_press_tx({
                let id = id.to_owned();
                move |s: &mut State, tx: &mut Tx| {
                    let id = id.clone();
                    let options = rune::FileDialogOptions { title: "Choose this teammate's folder".into(),
                        directory: s.people_panel.fields.get(7).map(|f| f.text.trim()).filter(|f| !f.is_empty()).map(std::path::PathBuf::from),
                        ..Default::default() };
                    tx.open_folder(options, move |s: &mut State, answer, _tx| {
                        if !s.people_panel.form_open || s.people_panel.entry["teammateId"].as_str() != Some(&id) { return; }
                        if let Ok(Some(path)) = answer { set_form_folder(s, Some(&path)); }
                    });
                }
            }));
    if !folder.is_empty() {
        let id = id.to_owned();
        choices = choices.child(crate::look::controls::button(&l, "Use the project folder", crate::look::controls::Tone::Neutral, false).key("team-folder-reset")
            .on_press(move |s: &mut State| reset_saved_folder(s, &id)));
    }
    // `.lc-field--folder` (shell.css:16153-16158).
    Some(col().key("team-folder-row").w_full().gap(l.t.px("space-3")).mt(l.t.px("space-5"))
        .child(field_label(&l, "Works in"))
        .child(choices)
        .child(field_hint(&l, "Its conversations run here instead of the project folder, which is also how it reaches a connector (an MCP server) set up for that folder. History and memory stay with the project either way.".to_owned())))
}

/// The teammate's own model (NewTeammateDialog.tsx:575-622, `.lc-teammatemodel`, shell.css:11178-11216): the name on one
/// line with Change (Cancel while the picker is open) at its right, the chat box's picker opening under it, the effort,
/// and what the model is used for.
fn model_row(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let route = shown_route(s);
    let catalog = s.models.get(LEDGER_TARGET);
    let mut row_ = col().key("team-model").w_full().gap(l.t.px("space-2")).child(field_label(&l, "Model"));
    let label = route.as_ref().map(|r| {
        let name = catalog.into_iter().flatten().filter(|a| a.runtime == r.runtime)
            .flat_map(|a| &a.models).find(|m| m.id == r.model).map(|m|m.name.clone())
            .unwrap_or_else(|| if r.model == "account-default" { "Account default".to_owned() } else { model_fallback_name(&r.model) });
        // routeName.ts:216–226 spells the account-default sentinel as the runtime alone.
        if r.model == "account-default" {
            locust_core::teammate_tooltip::route_chrome(&r.runtime, &r.model, "Account default", " / ")
        } else {
            format!("{} / {}", engine::runtime_name(&r.runtime), name)
        }
    }).unwrap_or_else(|| "The chat box’s, when they start".into());
    // The account first, when the route names one (`accountName(shownRoute.account) · `).
    let account = route.as_ref().and_then(|r| r.account.as_deref()).map(|id| {
        s.agent_accounts.accounts.iter().find(|a| a.id == id).map(|a| a.name.clone()).unwrap_or_else(|| "Removed account".to_owned())
    });
    // shell.css:11191–11198: no font override on these spans; both inherit the body's 13.5px and leading.
    let route_type = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
    let mut name = row().key("team-model-line").grow(1.0).shrink().min_w(0.0).flex_wrap();
    if let Some(account) = account {
        name = name.child(text(format!("{account} \u{b7} ")).key("team-model-account").font(route_type).color(l.c("text-primary")).shrink().min_w(0.0).wrap_anywhere());
    }
    name = name.child(text(label).key("team-model-name").font(route_type).color(l.c("text-primary")).shrink().min_w(0.0).wrap_anywhere());
    if !s.people_panel.route_changed && !s.people_panel.entry["route"].is_object() && route.is_some() {
        name = name.child(text(" · the chat box's, until you pick one".to_owned()).key("team-model-whose").font(route_type).color(l.c("text-muted")).shrink().min_w(0.0).wrap());
    }
    let mut line = row().key("team-model-row").w_full().center_y().gap(l.t.px("space-3")).child(name);
    // Native always has a model provider when its engine is connected.
    if s.engine.is_some() {
        let open = s.people_panel.model_open;
        line = line.child(
            crate::look::controls::button(&l, if open { "Cancel" } else { "Change" }, crate::look::controls::Tone::Neutral, false)
                .key("team-model-change")
                .expanded(open)
                .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                    // NewTeammateDialog.tsx:586–589: Cancel closes without loading the picker again.
                    if !s.people_panel.form_open || s.people_panel.model_open != open || s.engine.is_none() {
                        return;
                    }
                    if !open {
                        crate::open_models(s, LEDGER_TARGET.into());
                        s.model_menu = None;
                        tx.focus_key_within("team-form", "model-search");
                    }
                    s.people_panel.model_open = !open;
                }),
        );
    }
    row_ = row_.child(line);
    if route.is_some() || s.people_panel.model_open {
        // A new team can have no composer route yet. The picker still offers every
        // discovered model; this display fallback is never saved unless picked.
        let route = route.unwrap_or(locust_core::groups::GroupRoute {
            runtime: "claude".into(), model: "account-default".into(), mode: "ask".into(), effort: None, account: None,
        });
        let model = catalog.into_iter().flatten().filter(|a| a.runtime == route.runtime)
            .flat_map(|a| &a.models).find(|m| m.id == route.model);
        if s.people_panel.model_open {
            let mate = Teammate { id: LEDGER_TARGET.into(), name: "".into(), role: "".into(), runtime: Some(route.runtime.clone()),
                model: Some(route.model.clone()), account: route.account.clone(), busy: false, runs_in: route.mode.clone(), folder: None };
            row_ = row_.child(crate::thread_view::model_picker(s, &l, LEDGER_TARGET, &mate, None, &route.model, route.effort.as_deref(), true));
        } else if let Some(model) = model.filter(|m| !m.efforts.is_empty()) {
            let levels = &model.efforts;
            let shown = locust_core::effort_levels::effort_after_route_change(route.effort.as_deref(), levels, None);
            let pick: crate::effort_slider::PickLevel = std::rc::Rc::new({
                let own_route = (route.runtime.clone(), route.model.clone(), route.account.clone());
                let editing = s.people_panel.editing.clone();
                move |s, level| {
                    if !s.people_panel.form_open || s.people_panel.model_open || s.people_panel.editing != editing { return; }
                    let Some(r) = shown_route(s) else { return };
                    if (r.runtime.clone(), r.model.clone(), r.account.clone()) != own_route { return; }
                    pick_model(s, TurnPick { model: r.model, runtime: Some(r.runtime), effort: None, account: Some(r.account) });
                    s.people_panel.fields[5] = field(&level);
                }
            });
            // NewTeammateDialog.tsx:606–617 mounts the very same EffortSlider as the composer.
            // .lc-teammatemodel__effort, shell.css:11208–11211, gives it the control frame.
            row_ = row_.child(col().key("team-effort").role("group").label("Reasoning effort")
                .border(1.0, l.c("border-control")).border_layout().radius(l.t.px("radius-control"))
                .child(crate::effort_slider::effort_panel(s, &l, levels, shown.as_deref(), &route.runtime, pick)));
        }
    }
    row_.child(
        text("Their messages, rooms and routines run on it. Picking another model in a chat with them changes it too.".to_owned())
            .key("team-model-hint")
            .font(type_::BODY)
            .color(l.c("text-muted"))
            .w_full()
            .wrap(),
    )
}

fn form_name_clash(s: &State) -> Option<String> {
    let panel = &s.people_panel;
    let taken: Vec<&str> = panel.team["teammates"].as_array().into_iter().flatten()
        .filter(|t| t["teammateId"] != panel.entry["teammateId"])
        .filter_map(|t| t["name"].as_str()).collect();
    people::taken_name(panel.fields.first()?.text.as_str(), &taken).map(str::to_owned)
}

/// Create, or Save: an edit writes what was changed in the form, not the record as the form found it.
fn save_entry(opened: &Value, route_changed: bool, store: &locust_core::store::Store, mut entry: Value)
    -> Result<people::TeammateSaved, people::TeammateSaveError> {
    if entry["teammateId"].as_str().unwrap_or("").is_empty() {
        return people::save_teammate_receipt(store, entry);
    }
    let route = &opened["route"];
    if !route_changed && (route.is_null() || locust_core::native::route_reads(route)) {
        entry["route"] = route.clone();
    }
    people::save_teammate_edit_receipt(store, opened, &entry)
}

struct FormWrite {
    scope: ReadScope,
    visit: u64,
    generation: u64,
    entry: Value,
    interview: bool,
    revision: u64,
    job: Latest<FormWriteAnswer>,
    // The disk receipt is separate from the subsequent presentation read.
    // Closing waits for the mutation only, never for that optional read.
    disk: std::sync::mpsc::Receiver<FormWriteDisk>,
}
enum FormWriteDisk {
    Refused(String),
    Unknown,
    Accepted,
}
enum FormWriteAnswer {
    Refused(String),
    Unknown,
    Accepted { id: String, profile: Option<(TeamActivity, Vec<Teammate>, Value, bool)> },
}

fn save(s: &mut State) { begin_form_write(s, false); }
fn save_and_interview(s: &mut State, _: &mut Tx) { begin_form_write(s, true); }

fn begin_form_write(s: &mut State, interview: bool) {
    if s.quit_guard.quit_requested || rune::quitting() || s.people_panel.form_write_close_result.is_some()
        || s.people_panel.form_write.is_some() || s.people_panel.form_write_blocked || form_name_clash(s).is_some() { return; }
    let Some(entry) = build_entry_from_form(s) else { return; };
    let (Some(store), Some(scope)) = (s.data.clone(), ReadScope::current(s)) else {
        s.people_panel.error = "Native data folder could not be determined.".into();
        return;
    };
    if !s.people_panel.form_origin.as_ref().is_some_and(|(opened, visit)| opened == &scope && *visit == s.page_visit) {
        form_says(s, "Not saved: the page or the open folder changed after you opened this form. Copy what you need, close it and open it again.".into());
        return;
    }
    let panel = &mut s.people_panel;
    panel.month_job.cancel();
    panel.read_kind = None;
    let job = panel.month_job.sibling().own_workers();
    let (disk_told, disk) = std::sync::mpsc::channel();
    let opened = panel.opened.clone();
    let route_changed = panel.route_changed;
    let revision = panel.team_revision;
    let routine_revision = s.routines.read_revision;
    let rule_revision = panel.rule_removals.revision;
    let note_at_press = panel.note.text.clone();
    let asked = scope.clone();
    let writing = entry.clone();
    #[cfg(test)]
    let hold = panel.form_write_hold.take();
    #[cfg(test)]
    let saved_hold = panel.form_saved_hold.take();
    #[cfg(test)]
    let policy = locust_core::org_policy::current();
    job.request((), move |()| {
        #[cfg(test)]
        let _guard = {
            struct PolicyGuard;
            impl Drop for PolicyGuard {
                fn drop(&mut self) { locust_core::org_policy::use_policy_on_this_thread(None); }
            }
            locust_core::org_policy::use_policy_on_this_thread(Some(policy));
            PolicyGuard
        };
        let written = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            if let Some(hold) = hold { hold(); }
            save_entry(&opened, route_changed, &store, writing)
        }));
        let disk_receipt = match &written {
            Ok(Ok(_)) => FormWriteDisk::Accepted,
            Ok(Err(people::TeammateSaveError::Refused(words))) => FormWriteDisk::Refused(words.clone()),
            Ok(Err(people::TeammateSaveError::Unknown(_))) | Err(_) => FormWriteDisk::Unknown,
        };
        // No receiver is a window which has already finished closing, not permission
        // to retry. Publish once, before any reading done for the UI.
        let _ = disk_told.send(disk_receipt);
        match written {
            Ok(Ok(saved)) => {
                let id = saved.id;
                // The save is already confirmed. A damaged read or panic after it
                // cannot turn that receipt into permission to repeat Create.
                let profile = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    #[cfg(test)]
                    if let Some(hold) = saved_hold { hold(); }
                    let team = people::team(&store).ok()?;
                    let mates = native::parse_roster(&team.to_string()).ok()?;
                    let exact = team["teammates"].as_array()?.iter()
                        .any(|row| row["teammateId"].as_str() == Some(id.as_str()) && row == &saved.row);
                    if !mates.iter().any(|mate| mate.id == id) { return None; }
                    let answer = read_profile_with_team(&store, ReadKind::Full, asked.folder.as_deref(), Some(Ok(team.clone())));
                    // Match the existing post-save path: do not close the editor or
                    // start the interview until the profile read itself is known.
                    if !matches!(&answer.profile, Some(Ok(_))) { return None; }
                    Some((TeamActivity { scope: asked, kind: ReadKind::Full,
                        routine_revision, rule_revision, team_revision: revision, note_at_press,
                        answer: Ok(answer) }, mates, team, exact))
                })).ok().flatten();
                FormWriteAnswer::Accepted { id, profile }
            }
            Ok(Err(people::TeammateSaveError::Refused(words))) => FormWriteAnswer::Refused(words),
            Ok(Err(people::TeammateSaveError::Unknown(_))) | Err(_) => FormWriteAnswer::Unknown,
        }
    });
    panel.error.clear();
    panel.team_notice = None;
    panel.form_write = Some(FormWrite { scope, visit: s.page_visit, generation: panel.form_generation,
        entry, interview, revision, job, disk });
}

/// Said inside the open form, and taken away with it.
fn form_says(s: &mut State, words: String) {
    s.people_panel.form_said = Some(words.clone());
    s.people_panel.error = words;
}

/// A save whose form was closed before it answered. On Team it is said on Team, which draws no status line; a refusal
/// stands where a refused removal does, and the rest in the line the read that follows does not clear.
fn say_without_form(s: &mut State, words: String, refused: bool) {
    if !crate::pages::is(s, crate::pages::Page::Team) { s.status = words; s.status_tone = StatusTone::Amber; }
    else if refused { s.people_panel.error = words; }
    else { s.people_panel.team_notice = Some(words); }
}

pub(super) fn poll_form_write(s: &mut State, tx: &mut Tx) -> bool {
    // A quit begins before on_close/on_quit drains local receipts; do not
    // consume a completed reply as permission to send during that gap.
    if s.quit_guard.quit_requested || rune::quitting() || s.people_panel.form_write_close_result.is_some() { return false; }
    let Some(pending) = s.people_panel.form_write.as_ref() else { return false; };
    if pending.job.is_pending() { return false; }
    let pending = s.people_panel.form_write.take().unwrap();
    if s.people_panel.error == STILL_SAVING { s.people_panel.error.clear(); }
    if s.status == STILL_SAVING { s.status = "Ready".into(); s.status_tone = StatusTone::Muted; }
    let Some(current) = ReadScope::current(s) else { return false; };
    if current.root != pending.scope.root || current.electron != pending.scope.electron { return false; }
    let current_form = s.people_panel.form_open && s.page_visit == pending.visit
        && s.people_panel.form_generation == pending.generation && current == pending.scope;
    match pending.job.take().unwrap_or(FormWriteAnswer::Unknown) {
        FormWriteAnswer::Refused(words) => {
            if current_form { form_says(s, words); } else { say_without_form(s, words, true); }
        }
        FormWriteAnswer::Unknown => {
            if current_form {
                s.people_panel.form_write_blocked = true;
                form_says(s, "The teammate save could not be confirmed. Copy what you need, close this form and check Team before trying again.".into());
            } else {
                say_without_form(s, "The teammate save could not be confirmed. Check Team before trying again.".into(), false);
            }
            request_profile(s);
        }
        FormWriteAnswer::Accepted { id, profile } => {
            let fresh = current == pending.scope && s.people_panel.team_revision == pending.revision;
            let ready = if fresh {
                if let Some((receipt, mates, team, exact)) = profile {
                    land_profile(s, receipt);
                    s.engine = Some(Kind::Native);
                    apply_team_loaded(s, mates, team);
                    exact
                } else { false }
            } else { false };
            // A later edit belongs to this person, not to the frozen write;
            // never close that newer draft, nor start a new conversation for it.
            // With nothing typed since the press the form holds nothing new, whatever became of the team meanwhile.
            if current_form && build_entry_from_form(s).as_ref() == Some(&pending.entry) {
                close_form(s);
                if pending.interview {
                    if ready { start_interview(s, tx, id); }
                    else { say_without_form(s, SAVED_WITHOUT_INTERVIEW.into(), false); }
                }
            } else if current_form {
                s.people_panel.form_write_blocked = true;
                let mut words = "The teammate was saved, but not what you changed after that. Copy what you need, close this form and edit the teammate again.".to_owned();
                if pending.interview { words.push_str(" The interview was not started."); }
                form_says(s, words);
            } else if pending.interview {
                say_without_form(s, SAVED_WITHOUT_INTERVIEW.into(), false);
            }
            if !ready { request_profile(s); }
        }
    }
    true
}

/// Use the same bounded shutdown deadline as the other local receipts.
/// This is not an interview admission and it never invokes the ordinary poll.
pub(super) fn flush_form_write_for_quit(s: &mut State, deadline: std::time::Instant) -> Result<(), String> {
    if let Some(answer) = &s.people_panel.form_write_close_result { return answer.clone(); }
    let answer = if let Some(pending) = s.people_panel.form_write.take() {
        match pending.disk.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
            Ok(FormWriteDisk::Accepted) => Ok(()),
            Ok(FormWriteDisk::Refused(words)) => Err(words),
            Ok(FormWriteDisk::Unknown) | Err(_) =>
                Err("The teammate save could not be confirmed before Locust closed. Check Team before trying again.".into()),
        }
    } else { Ok(()) };
    s.people_panel.form_write_close_result = Some(answer.clone());
    answer
}

#[cfg(test)]
pub(super) fn hold_form_saved_test(s: &mut State, hold: impl FnOnce() + Send + 'static) {
    s.people_panel.form_saved_hold = Some(Box::new(hold));
}
#[cfg(test)]
pub(super) fn hold_form_write_test(s: &mut State, hold: impl FnOnce() + Send + 'static) {
    s.people_panel.form_write_hold = Some(Box::new(hold));
}
#[cfg(test)]
pub(super) fn form_write_pending_test(s: &State) -> bool { s.people_panel.form_write.is_some() }
#[cfg(test)]
pub(super) fn form_write_ready_test(s: &State) -> bool {
    s.people_panel.form_write.as_ref().is_some_and(|pending| !pending.job.is_pending())
}
#[cfg(test)]
pub(super) fn wait_form_write_test(rt: &mut rune::Runtime<State>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while form_write_pending_test(&rt.state) {
        rt.update(|s, tx| { poll_form_write(s, tx); });
        assert!(std::time::Instant::now() < deadline, "the teammate save did not answer");
        std::thread::yield_now();
    }
    rt.frame(0.016);
}

fn start_interview(s: &mut State, tx: &mut Tx, teammate_id: String) {
    if crate::pages::is(s, crate::pages::Page::Team) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
    s.conversations.remove(&teammate_id);
    select_teammate(s, &teammate_id, tx);
    let Some(mate) = s.teammates.iter().find(|t| t.id == teammate_id).cloned() else {
        return;
    };
    let prompt = locust_core::interview::interview_prompt(&mate.name, &mate.role);
    let native_job = flight_teammate(s, &teammate_id);
    s.own_turn = None;
    s.flight = Some(Flight {
        teammate_id: teammate_id.clone(),
        conversation_id: None,
        header: Some(mate),
        after_tip: None,
        message: Some(prompt.clone()),
    });
    set_status(s, &teammate_id, "Sending…", StatusTone::Muted);
    s.sending
        .request((teammate_id, prompt, native_job), move |(_id, message, native_job)| {
            let teammate = native_job
                .ok_or_else(|| "That teammate is no longer in the team.".to_string())?;
            locust_core::engine_api::api().send(
                native::Send {
                    teammate,
                    conversation: None,
                    prompt: message,
                    model: None,
                    effort: None,
                },
                interview_origin(),
            )
        });
}
fn action(s: &mut State, id: &str, action: &str) {
    let result = s
        .data
        .as_ref()
        .ok_or("Native data folder could not be determined.".into())
        .and_then(|store| {
            people::change_memory(store, id, action, Some(&s.people_panel.memory.text))
        });
    memory_done(s, result);
}
/// MemoryScreen.tsx:124–129: the last declined memory operation belongs to Memory, not Team's dialog.
fn memory_done(s: &mut State, result: Result<(), String>) {
    s.people_panel.memory_error = result.as_ref().err().cloned();
    if result.is_ok() {
        done(s, result);
    } else {
        // A refusal may still have changed the list: a suggestion gone stale is dropped as it is refused.
        refresh_memories(s);
    }
}
/// The same verdict a card gets, with one hypothetical context per command-rule scope.
fn tried_rule_lines(
    command: &str,
    rules: &[crate::approval_rules::ApprovalRule],
) -> Vec<(crate::approval_rules::RuleContext, crate::approval_rules::RuleVerdict)> {
    use crate::approval_rules::{RuleContext, RuleKind, RuledAction, decide_by_rules};
    let command = command.trim();
    if command.is_empty() { return vec![]; }

    let mut places = vec![RuleContext::default()];
    let mut seen = std::collections::HashSet::new();
    seen.insert((None, None));
    for rule in rules {
        if rule.kind == RuleKind::Command
            && seen.insert((rule.teammate_id.as_deref(), rule.folder.as_deref()))
        {
            places.push(RuleContext { teammate_id: rule.teammate_id.clone(), folder: rule.folder.clone() });
        }
    }
    let action = RuledAction::Command { command: command.to_owned() };
    places.into_iter().map(|place| {
        let verdict = decide_by_rules(&action, rules, &place);
        (place, verdict)
    }).collect()
}

fn tried_rule_sentence(
    place: &crate::approval_rules::RuleContext,
    verdict: &crate::approval_rules::RuleVerdict,
    name: Option<&str>,
) -> String {
    use crate::approval_rules::{RuleVerdict, rule_sentence};
    let who = if place.teammate_id.is_none() { "Any teammate" } else { name.unwrap_or("This teammate") };
    let where_ = match place.folder.as_deref() {
        Some(folder) => format!(" in {}", folder.rsplit(['/', '\\']).next().unwrap_or(folder)),
        None if place.teammate_id.is_none() => ", anywhere".to_owned(),
        None => String::new(),
    };
    match verdict {
        RuleVerdict::Allow { rule } => format!(
            "{who}{where_}: it runs without asking, because of the rule “{}”", rule_sentence(rule, name),
        ),
        RuleVerdict::Deny { rule } => format!(
            "{who}{where_}: it is refused, because of the rule “{}”", rule_sentence(rule, name),
        ),
        RuleVerdict::Ask { why } => format!(
            "{who}{where_}: it asks you first. {}", why.as_deref().unwrap_or("No saved rule speaks to it."),
        ),
    }
}

fn try_saved_rule(panel: &Panel, p: &Palette) -> El {
    const LABEL: &str = "What would happen if a teammate asked to run:";
    let command = &panel.tried_rule.0.text;
    let l = crate::look::controls::Look::of(p);
    // .lc-ruletry inherits the pane's transparent settingcard and the input's own border (shell.css:10821,25775).
    let mut body = col().key("try-saved-rule").w_full().mt(4.0).gap(l.t.px("space-3"))
        .child(saved_rule_note(&l, LABEL))
        .child(text_input(&panel.tried_rule.0, l.ty.control.mono())
            .key("try-saved-rule-command").label(LABEL).w_full().h(34.0).px(11.0)
            .radius(l.t.px("radius-button")).border(1.0, l.c("border-card")).border_layout()
            .fill(l.c("bg-raised")).color(l.c("text-primary"))
            .single_line().placeholder("npm run test -- --watch", p.muted)
            .on_edit(|s: &mut State| &mut s.people_panel.tried_rule.0));
    let lines = tried_rule_lines(command, &panel.rules);
    if !lines.is_empty() {
        let mut answers = col().key("try-saved-rule-answers").role("list").live_region(rune::LiveRegion::Polite).w_full().gap(4.0);
        for (place, verdict) in lines {
            let name = place.teammate_id.as_deref().and_then(|id| {
                panel.team["teammates"].as_array()?.iter()
                    .find(|teammate| teammate["teammateId"].as_str() == Some(id))?["name"].as_str()
            });
            let colour = if matches!(verdict, crate::approval_rules::RuleVerdict::Deny { .. }) { p.red } else { p.muted };
            answers = answers.child(text(tried_rule_sentence(&place, &verdict, name))
                .font(type_::LABEL).color(colour).w_full().wrap());
        }
        body = body.child(answers);
    }
    body.child(saved_rule_note(&l, "Nothing runs here. It asks the saved rules the same question a card would.")
        .my(12.0))
        .children(panel.rules.iter().any(|rule| rule.effect == crate::approval_rules::RuleEffect::Deny).then(|| saved_rule_note(&l,
            "A never rule reads the command line. It can\u{2019}t see inside a script file.").key("never-rule-reads").mb(12.0)))
}

type RuleList = Vec<crate::approval_rules::ApprovalRule>;
type RuleMutation = Result<RuleList, String>;
type RuleScope = (std::path::PathBuf, std::path::PathBuf);
type RuleStore = crate::store::Store;
#[cfg(test)]
type FakeRuleRemove = std::sync::Arc<dyn Fn(&RuleStore, &str) -> RuleMutation + Send + Sync>;

#[derive(Default)]
struct RuleRemovals {
    queue: std::collections::VecDeque<RuleRemoval>,
    running: Option<(RuleRemoval, Latest<RuleMutation>)>,
    reading: Option<(RuleScope, u64, Latest<RuleMutation>)>,
    held_scope: Option<RuleScope>,
    #[cfg(test)]
    read_gate: Option<std::sync::Arc<dyn Fn()+Send+Sync>>,
    // Reloading (including Remove all) invalidates a previously read snapshot.
    revision: u64,
    #[cfg(test)]
    fake: Option<FakeRuleRemove>,
}

struct RuleRemoval {
    store: RuleStore,
    id: String,
    revision: u64,
}

fn rule_scope(store: &RuleStore) -> (&std::path::Path, &std::path::Path) {
    (store.root(), store.electron())
}

impl RuleRemovals {
    fn pending(&self, (root, profile): (&std::path::Path, &std::path::Path), id: &str) -> bool {
        self.running.iter().map(|(request, _)| request).chain(&self.queue)
            .any(|request| request.id == id && rule_scope(&request.store) == (root, profile))
    }
}

const REMOVE_RULE_FAILED: &str = "That rule could not be removed. It still answers cards; try again.";

fn begin_rule_removal(s: &mut State, rendered: Option<&RuleScope>, id: &str) {
    let settings = crate::pages::is(s, crate::pages::Page::Settings)
        && crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::Teammates);
    let people = crate::pages::is(s, crate::pages::Page::Team) && s.people_panel.tab == 2;
    if !(settings || people) || !s.people_panel.rules.iter().any(|rule| rule.rule_id == id) {
        return;
    }
    let (Some(store), Some((root, profile))) = (s.data.as_ref(), rendered) else { return };
    let scope = rule_scope(store);
    let panel = &mut s.people_panel;
    if scope != (root.as_path(), profile.as_path()) || panel.rule_removals.pending(scope, id) {
        return;
    }
    panel.rule_removals.queue.push_back(RuleRemoval {
        store: store.clone(), id: id.to_owned(), revision: panel.rule_removals.revision,
    });
    start_rule_removal(panel);
}

fn start_rule_removal(panel: &mut Panel) {
    let removals = &mut panel.rule_removals;
    if removals.running.is_some() { return; }
    let Some(request) = removals.queue.pop_front() else { return };
    let work = panel.month_job.sibling();
    #[cfg(test)]
    let fake = removals.fake.clone();
    work.request((request.store.clone(), request.id.clone()), move |(store, id)| {
        #[cfg(test)]
        if let Some(fake) = fake { return fake(&store, &id); }
        crate::approval_rule_store::remove(&store, &id)?;
        crate::approval_rule_store::list(&store)
    });
    removals.running = Some((request, work));
}

fn poll_rule_removals(s: &mut State) -> bool {
    let panel = &mut s.people_panel;
    if !panel.rule_removals.running.as_ref().is_some_and(|(_, work)| !work.is_pending()) { return false; }
    let (finished, work) = panel.rule_removals.running.take().unwrap();
    if s.data.as_ref().map(rule_scope) == Some(rule_scope(&finished.store)) {
        match work.take() {
            Some(Ok(rules)) if finished.revision == panel.rule_removals.revision => {
                panel.rules = rules;
                panel.rule_removals.held_scope=Some((finished.store.root().to_path_buf(),finished.store.electron().to_path_buf()));
                panel.rule_removals.revision = panel.rule_removals.revision.wrapping_add(1);
            }
            // An authoritative synchronous reload overtook this snapshot. A successful deletion
            // can still remove its own row, but cannot bring back other deleted rules.
            Some(Ok(_)) => {
                panel.rules.retain(|rule| rule.rule_id != finished.id);
                panel.rule_removals.revision = panel.rule_removals.revision.wrapping_add(1);
            },
            Some(Err(problem)) => panel.rules_problem = Some(problem),
            None => panel.rules_problem = Some(REMOVE_RULE_FAILED.into()),
        }
    }
    start_rule_removal(panel);
    true
}

// SavedApprovalRules.tsx mounts in Settings > Teammates, not behind a second Open button.
pub(super) fn reload_rules(s: &mut State) {
    let panel=&mut s.people_panel;
    panel.rule_removals.revision=panel.rule_removals.revision.wrapping_add(1);
    let Some(store)=s.data.clone() else{
        panel.rule_removals.reading=None;
        panel.rule_removals.held_scope=None;
        panel.rules.clear();
        panel.rules_problem=Some("The saved rules could not be read. Every card asks until they can.".into());
        return;
    };
    let (root,profile)=rule_scope(&store);
    let scope=(root.to_path_buf(),profile.to_path_buf());
    if panel.rule_removals.held_scope.as_ref().is_some_and(|old|old!=&scope){panel.rule_removals.held_scope=None;panel.rules.clear();}
    // Reuse the same presentation-worker pool as the Team receipt and
    // single-rule removals. The revision fences older reads and writes.
    let work=panel.rule_removals.reading.take().map(|(_,_,work)|work).unwrap_or_else(||panel.month_job.sibling());
    #[cfg(test)]
    let gate=panel.rule_removals.read_gate.clone();
    work.request(store,move|store|{
        let answer=crate::approval_rule_store::list(&store);
        #[cfg(test)]
        if let Some(gate)=gate{gate();}
        answer
    });
    panel.rule_removals.reading=Some((scope,panel.rule_removals.revision,work));
}

fn poll_rule_read(s:&mut State)->bool{
    let panel=&mut s.people_panel;
    if !panel.rule_removals.reading.as_ref().is_some_and(|(_,_,work)|!work.is_pending()){return false;}
    let (scope,revision,work)=panel.rule_removals.reading.take().unwrap();
    if s.data.as_ref().map(rule_scope)!=Some((scope.0.as_path(),scope.1.as_path())) || panel.rule_removals.revision!=revision{return false;}
    match work.take(){
        Some(Ok(rules))=>{panel.rules=rules;panel.rules_problem=None;panel.rule_removals.held_scope=Some(scope);}
        _=>{panel.rules_problem=Some("The saved rules could not be read. Every card asks until they can.".into());}
    }
    true
}

#[cfg(test)]
fn finish_rule_read_test(s:&mut State){
    let until=std::time::Instant::now()+Duration::from_secs(30);
    while s.people_panel.rule_removals.reading.is_some(){
        poll_rule_read(s);
        assert!(std::time::Instant::now()<until,"saved rules read did not answer");
        std::thread::yield_now();
    }
}

fn remove_all_rules(s: &mut State) {
    let result = s.data.as_ref().ok_or(()).and_then(|store| crate::approval_rule_store::remove_all(store).map_err(|_| ()));
    s.people_panel.confirming_remove_all = false;
    match result {
        Ok(_) => {s.people_panel.rules.clear();s.people_panel.rule_removals.held_scope=s.data.as_ref().map(|store|(store.root().to_path_buf(),store.electron().to_path_buf()));reload_rules(s);},
        Err(()) => s.people_panel.rules_problem = Some("The rules could not be removed. They still answer cards; try again.".into()),
    }
}

// shell.css .lc-policyrow (12333), with the Settings pane's overrides (25777–25791).
fn saved_rule_row(l: &crate::look::controls::Look, first: bool) -> El {
    let row = row().w_full().gap(l.t.px("space-5")).py(11.0).center_y();
    if first {
        row
    } else {
        row.child(el().key("separator").w_full().h(1.0).fill(l.c("text-primary").alpha(0.08)).absolute(0.0, 0.0))
    }
}

fn saved_rule_note(l: &crate::look::controls::Look, words: impl Into<String>) -> El {
    crate::settings_panel::components::note(l, words)
}

pub(super) fn saved_approvals(s: &State, p: &Palette) -> El {
    use crate::approval_rule_store as rules;
    use crate::look::controls::{Look, deny_button, ghost_button};
    let panel = &s.people_panel;
    let l = Look::of(p);
    let mut body = col().key("saved-approvals").w_full().max_w(680.0).mb(20.0).px(16.0).py(14.0)
        .radius(crate::look::shape::PEOPLE_PANEL_SAVED_APPROVALS).fill(l.c("text-primary").alpha(0.035))
        .box_shadow(rune::Shadow { inset: true, spread: 0.5, color: l.c("text-primary").alpha(0.07), ..Default::default() })
        .child(text(rules::SAVED_APPROVALS_HEADING).role("heading").level(2).key("saved-approvals-heading")
            .font(rune::TextStyle { weight: 600.0, ..type_::BODY }).color(l.c("text-primary")).mb(4.0))
        .child(saved_rule_note(&l, rules::SAVED_APPROVALS_LEDE).mb(12.0))
        .child(saved_rule_note(&l, rules::SAVED_APPROVALS_NOTE).mb(8.0));
    if let Some(problem) = &panel.rules_problem {
        body = body.child(saved_rule_note(&l, problem.clone()).role("status"));
    }
    if panel.rules.is_empty() {
        return if panel.rules_problem.is_some() || (panel.rule_removals.reading.is_some() && panel.rule_removals.held_scope.is_none()) {
            body
        } else {
            body.child(saved_rule_note(&l, rules::SAVED_APPROVALS_EMPTY))
        };
    }
    // The pane removes the inner card's fill and outline (shell.css:12945–12952,25775–25792).
    let mut card = col().key("saved-approval-list").w_full().mt(4.0);
    for (idx, rule) in panel.rules.iter().enumerate() {
        let allow = rule.effect == crate::approval_rules::RuleEffect::Allow;
        let class_ink = l.c(if allow { "lime-text" } else { "red-text" });
        let class_words = if allow { "Allow" } else { "Never" };
        let id = rule.rule_id.clone();
        let scope = s.data.as_ref().map(rule_scope);
        let removing = scope.is_some_and(|scope| panel.rule_removals.pending(scope, &id));
        let target = scope.map(|(root, profile)| (root.to_owned(), profile.to_owned()));
        let name = rule.teammate_id.as_deref().and_then(|id| {
            panel.team["teammates"].as_array()?.iter()
                .find(|teammate| teammate["teammateId"].as_str() == Some(id))?["name"].as_str()
        }).or_else(|| rule.teammate_id.as_deref().and_then(|id| {
            s.teammates.iter().find(|mate| mate.id == id).map(|mate| mate.name.as_str())
        }));
        let sentence = crate::approval_rules::rule_sentence(rule, name);
        let uses = rule.uses.filter(|&n| n > 0)
            .map(|n| format!(" Answered {n} {}.", if n == 1 { "card" } else { "cards" }))
            .unwrap_or_default();
        // .lc-tag draws the dot three points in from the left, then leaves six points to the type.
        let tag = row().key(format!("rule-tag-{id}")).gap(6.0).center_y()
            .child(el().key("dot").size(6.0, 6.0).radius(crate::look::shape::PEOPLE_PANEL_SAVED_APPROVALS_DOT).fill(class_ink).a11y_hidden())
            .child(text(class_words).font(rune::TextStyle { weight: 500.0, ..type_::LABEL }).color(class_ink));
        card = card.child(saved_rule_row(&l, idx == 0)
            .child(tag)
            .child(col().grow(1.0).shrink().min_w(0.0).child(
                saved_rule_note(&l, format!("{sentence}{uses}"))
                    .spans(vec![rune::Span::new(sentence.len(), sentence.len() + uses.len()).color(l.c("text-muted"))]),
            ))
            .child(if removing {
                ghost_button(&l, "Removing…").key(format!("rule-remove-{id}"))
                    .focusable(false).disabled(true)
            } else {
                ghost_button(&l, rules::SAVED_APPROVALS_REMOVE).key(format!("rule-remove-{id}"))
                    .hover(l.c("hover-surface-strong")).hover_border(l.c("hover-border"))
                    .on_press(move |s: &mut State| begin_rule_removal(s, target.as_ref(), &id))
            }));
    }
    let controls = saved_rule_row(&l, false).key("saved-approval-remove-all").mt(l.t.px("space-4"));
    let controls = if panel.confirming_remove_all {
        let count = panel.rules.len();
        let confirm = if count == 1 {
            "Remove the 1 saved rule? Every card asks again afterwards.".to_owned()
        } else {
            format!("Remove all {count} saved rules? Every card asks again afterwards.")
        };
        controls
            .child(col().grow(1.0).shrink().min_w(0.0).child(saved_rule_note(&l, confirm)))
            .child(deny_button(&l, rules::SAVED_APPROVALS_REMOVE_ALL).key("confirm-remove-all-rules")
                .on_press(remove_all_rules))
            .child(ghost_button(&l, rules::SAVED_APPROVALS_KEEP_THEM).key("keep-saved-rules")
                .on_press(|s: &mut State| s.people_panel.confirming_remove_all = false))
    } else {
        controls
            .child(col().grow(1.0).shrink().min_w(0.0).child(saved_rule_note(&l, rules::SAVED_APPROVALS_START_OVER)))
            .child(ghost_button(&l, rules::SAVED_APPROVALS_REMOVE_ALL_RULES).key("ask-remove-all-rules")
                .on_press(|s: &mut State| s.people_panel.confirming_remove_all = true))
    };
    body.child(card.child(controls)).child(try_saved_rule(panel, p))
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let panel = &s.people_panel;
    let l = crate::look::controls::Look::of(p);
    if panel.memory_tab && panel.tab != 2 {
        // `.lc-screen` (shell.css:11521-11527) holds `.lc-screen__header` (`flex: none`, 11529-11538) above
        // `.lc-screen__scroll` (`flex: 1; overflow-y: auto`, 11666-11671): the band stays put, the sections scroll under it.
        let (header, sections) = memory_screen_parts(s, p);
        return col().key("people-screen").grow(1.0).h_full().min_w(0.0)
            .child(header)
            .child(col().key("people-scroll").grow(1.0).min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false }).child(sections));
    }
    if panel.tab == 2 {
        return col().key("people-screen").grow(1.0).h_full().min_w(0.0)
            .child(col().key("people-scroll").grow(1.0).min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false }).child(saved_approvals(s, p)));
    }

    // Screens.tsx:155–163,910–929; shell.css:11538–11547,22355–22362,26062–26067,26225–26230.
    let known_team = panel.team["teammates"].is_array() || s.data.is_none();
    let count = panel.team["teammates"].as_array().map_or(0, Vec::len);
    let mut header = row().key("team-header").w_full().h(60.0).center_y().px(l.t.px("space-7")).gap(l.t.px("space-5"))
        .fill(l.c("bg-chrome")).border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(text("Team").key("team-heading").role("heading").level(1)
            .font(crate::conversation_board::SCREEN_TITLE).color(l.c("text-primary")))
        .children(known_team.then(|| text(format!("{count} {}", if count == 1 { "teammate" } else { "teammates" }))
            .font(type_::BODY).color(l.c("text-muted"))))
        .child(rune::spacer());
    let add = crate::look::controls::ghost_button(&l, "Add team from image").border_layout().help("Add the teammates on a Locust team card").key("team-import-image");
    let add = if team_import_busy(s) { add.disabled(true).hit() } else {
        add.on_press_tx(|s: &mut State, tx: &mut Tx| {
            if team_is_shown(s) { import_team_from_image(s,tx); }
        })
    };
    let mut header_actions = row().gap(l.t.px("space-3")).center_y().child(add);
    if count > 0 {
        header_actions = header_actions.child(crate::look::controls::ghost_button(&l, "Share team").border_layout().help("Save your team as an image anyone with Locust can add").key("team-share").on_press(|s: &mut State| {
            if !team_is_shown(s) || s.people_panel.share_card_open
                || s.people_panel.team["teammates"].as_array().is_none_or(Vec::is_empty) { return; }
            open_share_card(s);
        }));
    }
    header = header.child(header_actions);
    // `<p class="lc-claim lc-claim--hint lc-teamnotice" role="status">` between the header and the scroll
    // (Screens.tsx:928): mono 11px on a 1.7 line, centred (shell.css:5767-5774), 6px above it and secondary
    // (12430-12433, 22364-22366).
    let notice = panel.team_notice.as_ref().map(|words| text(words.clone()).key("team-notice").role("status")
        .font(type_::TEAM_NOTICE).color(l.c("text-secondary")).w_full().mt(l.t.px("space-3")).wrap().align(rune::Align::Center));
    let mut body = col().w_full().pt(14.0).px(l.t.px("space-7")).pb(22.0);
    if !panel.error.is_empty() {
        body = body.child(text(panel.error.clone()).role("status").color(p.red).wrap());
    }
    if known_team { body = body.child(team_grid(s, p)); }
    let scroll = col().key("people-scroll").grow(1.0).min_h(0.0).min_w(0.0)
        .scroll(ScrollSpec { stick_bottom: false }).child(body);
    col().key("people-screen").grow(1.0).h_full().min_w(0.0)
        .child(header).children(notice).child(scroll)
}

fn team_is_shown(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Team) && !s.people_panel.memory_tab && s.people_panel.tab != 2
        && !s.people_panel.form_open && !s.people_panel.share_card_open
}

/// Electron's agoLabel: "just now", "5 minutes ago", "1 week ago".
pub(super) fn ago_label(iso: &str) -> Option<String> {
    ago_label_at(iso, chrono::Utc::now())
}

fn ago_label_at(iso: &str, now: chrono::DateTime<chrono::Utc>) -> Option<String> {
    let at = chrono::DateTime::parse_from_rfc3339(iso).ok()?;
    let seconds = (now - at.with_timezone(&chrono::Utc)).num_seconds();
    if seconds < 60 {
        return Some("just now".into());
    }
    for (size, name) in [(604_800, "week"), (86_400, "day"), (3_600, "hour"), (60, "minute")] {
        let count = seconds / size;
        if count >= 1 {
            return Some(format!("{count} {name}{} ago", if count == 1 { "" } else { "s" }));
        }
    }
    None
}

/// The teammate's edit form (create or change), as a card above the grid while it is open.
/// NewTeammateDialog.tsx's ROLES (160-162), each with its ROLE_DESCRIPTIONS line (shared/ipc.ts:4354-4362).
pub(super) const ROLE_CARDS: [(&str, &str); 7] = [
    ("Code & Migrations", "Repo work, refactors, test runs"),
    ("Research & Briefs", "Reading, comparing, summarising"),
    ("Ops & Scheduling", "Routine jobs and reminders"),
    ("Docs & QA", "Written output and checking"),
    ("Data & Reporting", "Spreadsheets, figures, digests"),
    ("Chief of Staff", "Routes work to the team, reports back"),
    ("Custom", "Describe the work yourself"),
];

/// `.lc-fieldlabel` (shell.css:10815-10819): a field's name in the reading face, the description size at 600, secondary.
pub(crate) fn field_label(l: &crate::look::controls::Look, words: &str) -> El {
    text(words.to_owned()).font(field_label_style(l)).color(l.c("text-secondary"))
}

pub(super) fn field_label_style(l: &crate::look::controls::Look) -> rune::TextStyle {
    rune::TextStyle { weight: 600.0, ..l.ty.body }
}

/// `.lc-dialog__title` (shell.css:10729-10735): 15 at 600.
pub(super) fn dialog_title_style(l: &crate::look::controls::Look) -> rune::TextStyle {
    rune::TextStyle { size: crate::look::type_::PEOPLE_DIALOG_TITLE_PX, weight: 600.0, tracking: -0.15, line_height: 0.0, ..l.ty.body }
}

/// `.lc-summarycard__label` (shell.css:11241-11245): the mono label size.
pub(super) fn summary_label_style(l: &crate::look::controls::Look) -> rune::TextStyle {
    rune::TextStyle { size: l.t.px("text-mono-label"), weight: 400.0, line_height: 0.0, ..l.ty.mono }
}

/// `.lc-field__hint` (shell.css:16079-16082): the description size, muted.
fn field_hint(l: &crate::look::controls::Look, words: String) -> El {
    text(words).font(l.ty.body).color(l.c("text-muted")).w_full().wrap()
}

/// NewTeammateDialog.tsx `connectorLabel` (189-198): a plugin's connector by the words a person reads.
fn connector_label(name: &str) -> String {
    let bare = name.strip_prefix("claude.ai ").unwrap_or(name);
    let Some(rest) = bare.strip_prefix("plugin:") else { return bare.to_owned() };
    let Some((_, tail)) = rest.split_once(':').filter(|(head, tail)| !head.is_empty() && !tail.is_empty()) else { return bare.to_owned() };
    tail.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A tick on one connector turns it on for this teammate at once; the last untick turns them off (NewTeammateDialog.tsx
/// 905-908, the host's `setConnectors`).
fn set_teammate_connectors(s: &mut State, id: &str, names: Vec<String>) {
    let result = s.data.as_ref().ok_or("Native data folder could not be determined.".into())
        .and_then(|store| people::set_connectors(store, id, &json!(names)));
    if result.is_ok() {
        for record in [&mut s.people_panel.entry, &mut s.people_panel.opened] {
            if names.is_empty() {
                if let Some(fields) = record.as_object_mut() { fields.remove("connectors"); }
            } else {
                record["connectors"] = json!(names);
            }
        }
    }
    done(s, result.map(|_| ()));
}

/// Own browser sign-ins, written onto the record at once as Electron's `onSetOwnBrowser` does (NewTeammateDialog.tsx
/// 941); the form keeps the same answer so Save does not put the old one back.
fn set_own_browser(s: &mut State, id: &str, on: bool) {
    let result = s.data.as_ref().ok_or("Native data folder could not be determined.".into()).and_then(|store| people::change_teammate(store, id, "Unknown teammate", |record| {
        if on { record["ownBrowser"] = json!(true); } else if let Some(obj) = record.as_object_mut() { obj.remove("ownBrowser"); }
    }));
    if result.is_ok() {
        if !on { crate::browser_panel::forget_sign_ins(s, id); }
        for record in [&mut s.people_panel.entry, &mut s.people_panel.opened] {
            if on { record["ownBrowser"] = json!(true); } else if let Some(fields) = record.as_object_mut() { fields.remove("ownBrowser"); }
        }
    }
    done(s, result);
}

fn close_form(s: &mut State) {
    if let Some(said) = s.people_panel.form_said.take()
        && s.people_panel.error == said { s.people_panel.error.clear(); }
    s.people_panel.form_generation = s.people_panel.form_generation.wrapping_add(1);
    s.people_panel.form_write_blocked = false;
    s.people_panel.form_origin = None;
    s.people_panel.pending_form = None;
    s.people_panel.voice_preview.reset();
    s.people_panel.form_open = false;
    s.people_panel.model_open = false;
    s.people_panel.editing = None;
}

/// The dialog over the app shell: the screen's own dim (`--lc-overlay-scrim` and its blur, `.lc-scrim`,
/// shell.css:10661-10671), the dialog centred in it. The dialog holds the keyboard as `useModal` does; pressing the dim
/// does nothing, as in Electron (its scrim has no handler).
fn teammate_dialog_layer(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let still = s.reduced_motion.get();
    crate::look::motion::dims_in(col().key("team-dialog-scrim"), still)
        .pin(Some(0.0), Some(crate::window_glass::titlebar_height(s)), Some(0.0), Some(0.0))
        .fill(l.c("overlay-scrim"))
        .backdrop_blur(l.t.px("scrim-blur"))
        // `max-width` and `max-height: calc(100% - var(--lc-space-8))` (shell.css:10707-10708): half of it on each side.
        .padding(l.t.px("space-8") / 2.0)
        .center()
        .child(crate::look::motion::rises_in(edit_form(s, p), still).modal(false, close_form))
        // The Voice select's list (Select.tsx's portal), over the dialog.
        .children(crate::settings_panel::components::select_menu(&l, s, voice_select(s)))
}

/// ChatGPT's nine voices (voice-call.ts:44-54 CHATGPT_VOICES), each said as `voiceName — about` (voice-call.ts:57).
const VOICES: [(&str, &str); 9] = [
    ("juniper", "Open and upbeat"),
    ("maple", "Cheerful and candid"),
    ("spruce", "Calm and affirming"),
    ("ember", "Confident and optimistic"),
    ("vale", "Bright and inquisitive"),
    ("breeze", "Animated and earnest"),
    ("arbor", "Easygoing and versatile"),
    ("sol", "Savvy and relaxed"),
    ("cove", "Composed and direct"),
];

fn voice_options() -> &'static [crate::settings_panel::components::SelectOption] {
    static OPTIONS: std::sync::OnceLock<Vec<crate::settings_panel::components::SelectOption>> = std::sync::OnceLock::new();
    OPTIONS.get_or_init(|| {
        // NewTeammateDialog.tsx:1074-1077: Talk's own first, then each voice.
        std::iter::once(("".to_owned(), "Talk\u{2019}s own voice, from Settings".to_owned()))
            .chain(VOICES.iter().map(|(id, about)| {
                let mut name = id.to_string();
                name[..1].make_ascii_uppercase();
                (id.to_string(), format!("{name} \u{2014} {about}"))
            }))
            .map(|(id, words)| crate::settings_panel::components::SelectOption { key: format!("team-voice-{}", if id.is_empty() { "talk" } else { &id }), words, disabled: false })
            .collect()
    })
}

/// NewTeammateDialog.tsx:398: a voice is kept; going back to Talk's own drops it, so the saved record holds none.
fn choose_voice(s: &mut State, i: usize) {
    match VOICES.get(i.wrapping_sub(1)).filter(|_| i > 0) {
        Some((id, _)) => s.people_panel.entry["voice"] = json!(id),
        None => { if let Some(obj) = s.people_panel.entry.as_object_mut() { obj.remove("voice"); } }
    }
}

fn voice_select(s: &State) -> crate::settings_panel::components::Select<'static> {
    let chosen = s.people_panel.entry["voice"].as_str().and_then(|v| VOICES.iter().position(|(id, _)| *id == v)).map_or(0, |i| i + 1);
    crate::settings_panel::components::Select {
        key: "team-voice", label: "Voice for this teammate", current: Some(chosen), options: voice_options(),
        disabled: false, width: 0.0, choose: choose_voice,
    }
}

/// Voice (NewTeammateDialog.tsx:1071-1084): `.lc-voicepick`'s select wears `.lc-input` (shell.css:10829-10838, 13542),
/// letting the Select grow beside VoicePlay. The kept greeting belongs to the dialog, not the eventual save.
fn voice_field(s: &State, l: &crate::look::controls::Look, name: &str) -> El {
    let spec = voice_select(s);
    let open = s.settings_panel.select.is_open(spec.key);
    let words = spec.current.and_then(|i| spec.options.get(i)).map(|o| o.words.clone()).unwrap_or_default();
    static CHEVRON: rune::Icon = rune::Icon {
        name: "team-voice-chevron", view: 16.0,
        body: r#"<path d="M5 7L8 10L11 7" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
    };
    let face = row().key(spec.key).role("combobox").label(spec.label).a11y_value(words.clone()).expanded(open)
        .focusable(true).focus_ring(3.0, 0.0, l.c("focus-glow"))
        .w_full().h(34.0).px(11.0).gap(8.0).center_y().justify_between()
        .radius(l.t.px("radius-button")).border(1.0, l.c("border-card")).fill(l.c("bg-raised"))
        .child(text(words).font(rune::TextStyle { size: l.t.px("text-control"), weight: 400.0, line_height: 0.0, ..l.ty.body })
            .color(l.c("text-primary")).grow(1.0).shrink().min_w(0.0).truncate())
        .child(rune::icon(&CHEVRON, 16.0).color(l.c("chip-chevron")).a11y_hidden());
    let (who, whose) = if name.is_empty() { ("this teammate".to_owned(), "its".to_owned()) } else { (name.to_owned(), format!("{name}\u{2019}s")) };
    col().key("team-voice-field").w_full().gap(l.t.px("space-3"))
        .child(field_label(l, "Voice"))
        .child(
            row().w_full().min_w(0.0).center_y().gap(l.t.px("space-3"))
                .child(crate::settings_panel::components::select_with_face(s, spec, face).grow(1.0).shrink().min_w(0.0))
                .children(voice_preview::control(voice_preview::Picker::Teammate, s, l))
        )
        .child(field_hint(l, format!("How {who} sounds when you press Talk in {whose} conversation. ChatGPT\u{2019}s voices, on your ChatGPT plan; the work stays on its own AI agent.")))
}

fn teammate_dialog_close(l: &crate::look::controls::Look) -> El {
    // shell.css:10753–10783 and tokens.css:599–602: ease the wash and ink; active is the lime wash.
    let hover = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
    let close = row()
        .key("team-dialog-close")
        .w(28.0)
        .h(28.0)
        .center()
        .radius(l.t.px("radius-button"))
        .hover(l.c("hover-surface-strong"))
        .hover_group()
        .hover_motion(hover, hover)
        .role("button")
        .label("Close")
        .focusable(true)
        .child(crate::look::controls::glyph(l, &crate::look::icons::CLOSE, 14.0, Some(l.c("text-muted"))).group_color(l.c("text-primary")))
        .on_press(close_form);
    crate::look::press::pressed_wash(l, close, l.c("hover-surface-strong"))
}

pub(super) fn edit_form(s: &State, p: &Palette) -> El {
    let panel = &s.people_panel;
    let l = crate::window_glass::dialog_look(s, p.dark);
    let creating = panel.entry["teammateId"].as_str().unwrap_or("").is_empty();
    // NewTeammateDialog.tsx:497-506: the dialog's name, "lives on this machine" beside it, and the × at the right.
    let title = if creating { "New teammate" } else { "Edit teammate" };
    let close = teammate_dialog_close(&l);
    let head = row()
        .key("team-dialog-head")
        .w_full()
        .center_y()
        .gap(10.0)
        .min_h(56.0)
        .pt(12.0)
        .pr(12.0)
        .pb(12.0)
        .pl(20.0)
        .child(text(title.to_owned()).key("team-dialog-title").font(dialog_title_style(&l)).color(l.c("text-name")))
        .child(text("lives on this machine".to_owned()).key("team-dialog-sub").font(l.ty.body).color(l.c("text-muted")).grow(1.0).shrink().min_w(0.0).single_line().truncate())
        .child(close);
    let taken_names: Vec<&str> = panel.team["teammates"].as_array().into_iter().flatten()
        .filter(|t| t["teammateId"] != panel.entry["teammateId"])
        .filter_map(|t| t["name"].as_str()).collect();
    let clash = people::taken_name(panel.fields.first().map(|f| f.text.as_str()).unwrap_or(""), &taken_names);
    let name_now = panel.fields.first().map(|f| f.text.trim().to_owned()).unwrap_or_default();
    let who = if name_now.is_empty() { "this teammate".to_owned() } else { name_now.clone() };
    let cap = locust_core::org_policy::monthly_limit(Some(&locust_core::org_policy::current()), None);
    let limit_error = dialog_limit(&panel.limit.text, cap).err();
    // NewTeammateDialog.tsx:415 `canCreate`: a name, not taken, and a limit that reads.
    let can_create = !name_now.is_empty() && clash.is_none() && limit_error.is_none() && panel.form_write.is_none() && !panel.form_write_blocked;
    let mut body = col().key("team-dialog-fields").w_full().padding(18.0).gap(18.0);
    // `.lc-dialog__note` (shell.css:11248-11254), first in the body (NewTeammateDialog.tsx:509-511).
    body = body.child(
        text("A teammate is a name, a face and a place to keep conversations. It grants no new access.".to_owned())
            .key("team-dialog-note")
            .font(type_::BODY.lh(type_::BODY.size * 1.5))
            .color(l.c("text-muted"))
            .w_full()
            .pretty_lines(),
    );
    // `.lc-dialog__identity` (511-559): the preview that moves on the left, and beside it a column of Name, its box,
    // the name-taken line and the colour swatches under them (`.lc-dialog__fields`, gap space-4).
    let mut identity_fields = col().key("team-identity-fields").grow(1.0).shrink().min_w(0.0).gap(l.t.px("space-4"));
    if !panel.fields.is_empty() {
        // `.lc-input` (shell.css:10821-10831): 34 high, 11 across, radius-button, the card edge on the raised ground.
        let height = 34.0;
        let size = l.t.px("text-control");
        let face = rune::TextStyle { size, weight: 400.0, ..l.ty.body }.lh(size * type_::LEADING);
        let line_inset = (height - face.line_px()) * 0.5 - 1.0;
        let name_box = text_input(&panel.fields[0], face)
            .placeholder(people::suggested_name(&taken_names), l.c("text-faint"))
            .key("person-field-0")
            .label("Name")
            .invalid(clash.is_some())
            .single_line()
            .w_full()
            .h(height)
            .px(11.0)
            .py(line_inset)
            .radius(l.t.px("radius-button"))
            .border(1.0, l.c("border-card"))
            .border_layout()
            .focus_within_ring(1.0, -1.0, l.c("focus-edge"))
            .focus_within_glow(3.0, l.c("focus-glow"))
            .fill(l.c("bg-raised"))
            .color(l.c("text-primary"))
            .on_edit(|s: &mut State| use_max_length(&mut s.people_panel.fields[0], 40));
        identity_fields = identity_fields.child(field_label(&l, "Name").key("team-label-name")).child(name_box);
        if let Some(taken) = clash {
            // `.lc-dialog__error` (shell.css:11256-11260).
            identity_fields = identity_fields
                .child(text(format!("Another teammate is already called {taken}.")).key("team-name-clash").font(l.ty.body).color(l.c("red-text")).wrap());
        }
        // NewTeammateDialog.tsx `agentMatch`: a name an AI agent also has is said, and does not stop the save; the
        // roster tells the other teammates this one is a teammate (briefing::describe_peer).
        if let Some(agent) = locust_core::briefing::agent_named(panel.fields[0].text.trim()) {
            identity_fields = identity_fields.child(
                text(format!("{agent} is also an AI agent's name. Your other teammates will be told this {agent} is a teammate."))
                    .key("team-name-agent")
                    .font(l.ty.body)
                    .color(l.c("text-muted"))
                    .wrap(),
            );
        }
    }
    identity_fields = identity_fields.child(crate::look_picker::swatches(s, &l));
    body = body.child(
        row()
            .key("team-identity")
            .w_full()
            .gap(l.t.px("space-6"))
            .center_y()
            .child(crate::look_picker::preview(s, &l))
            .child(identity_fields),
    );
    // The model first, under the name (NewTeammateDialog.tsx:561-622), for a new teammate and an edit alike.
    body = body.child(model_row(s, p));
    if let Some(account) = account_row(s, p) {
        body = body.child(account);
    }
    // The look and its pets (NewTeammateDialog.tsx:624-766).
    body = body.child(crate::look_picker::section(s, &l));
    // Role (768-801): a grid of cards, and for Custom what they do.
    body = body.child(role_section(s, &l));
    // Own copy (803-829), `.lc-field--switch` (shell.css:3965-3975).
    let own_copy = panel.entry["worktree"] == true;
    let branch = locust_core::worktrees::branch_name_for(if name_now.is_empty() { "teammate" } else { &name_now }, None);
    body = body.child(switch_field(
        &l,
        "team-own-copy",
        own_copy,
        "Own copy",
        format!("Works in its own copy of the folder, on branch {branch}. Needs the folder to be a git repository. Merging back is yours to do."),
        toggle_own_copy,
    ));
    if let Some(folder) = teammate_folder_row(s, p) { body = body.child(folder); }
    if let Some(connectors) = connectors_field(s, &l) { body = body.child(connectors); }
    if let Some(id) = panel.entry["teammateId"].as_str().filter(|id| !id.is_empty()) {
        let on = panel.entry["ownBrowser"] == true;
        let said = if on {
            format!("On. In the browser panel, {who} signs in to sites apart from you and every other teammate, and its tabs carry its color. To sign it in, press + in the browser panel and pick {}. Turning this off forgets those sign-ins.", if name_now.is_empty() { "its name" } else { &name_now })
        } else {
            format!("Off. {} uses the browser panel's shared sign-ins, as every teammate does. Turn this on to give it its own, so two teammates can be in two accounts on one site.", if name_now.is_empty() { "This teammate" } else { &name_now })
        };
        let id = id.to_owned();
        body = body.child(switch_field(&l, "team-own-browser", on, "Own browser sign-ins", said, move |s: &mut State| set_own_browser(s, &id, !on)));
    }
    body = body.child(limit_field(s, &l, creating, &name_now, limit_error.is_some()));
    // Instructions (NewTeammateDialog.tsx:982–996): a three-row textarea, capped at MAX_TEAMMATE_INSTRUCTIONS.
    body = body.child(
        col()
            .key("team-instructions")
            .w_full()
            .gap(l.t.px("space-3"))
            .mt(l.t.px("space-5"))
            .child(field_label(&l, "Instructions"))
            .children(panel.fields.get(2).map(|edit| {
                text_input(edit, rune::TextStyle { size: l.t.px("text-control"), weight: 400.0, line_height: 0.0, ..l.ty.body }.lh(l.t.px("text-control") * 1.6))
                    .placeholder("Answer in short bullet points. Ask before adding a dependency.", l.c("text-faint"))
                    .key("person-field-2")
                    .label("Instructions for this teammate")
                    .w_full()
                    .min_h(72.0)
                    .py(7.0)
                    .px(11.0)
                    .radius(l.t.px("radius-button"))
                    .border(1.0, l.c("border-card"))
                    .fill(l.c("bg-raised"))
                    .color(l.c("text-primary"))
                    .on_edit(|s: &mut State| use_max_length(&mut s.people_panel.fields[2], locust_core::interview::MAX_TEAMMATE_INSTRUCTIONS))
            }))
            .child(field_hint(&l, format!("Optional. Every turn {who} takes is given these, after a group's instructions."))),
    );
    // The interview (997-1005): `.lc-field--interview`, a `.lc-button` and its note.
    let who_pronoun = if name_now.is_empty() { "it" } else { &name_now };
    let interview_label = if creating { format!("Let {who} interview you instead") } else { format!("Let {who} interview you again") };
    body = body.child(
        col()
            .key("team-interview-field")
            .gap(l.t.px("space-2"))
            .child(crate::look::controls::button(&l, &interview_label, crate::look::controls::Tone::Neutral, !can_create).key("team-interview").on_press_tx(|s: &mut State, tx| {
                if s.people_panel.form_open && s.people_panel.form_write.is_none() && !s.people_panel.form_write_blocked { save_and_interview(s, tx); }
            }))
            .child(field_hint(&l, format!(
                "{} {who}, then opens a conversation where {who_pronoun} asks you a few short questions and writes its instructions for you to keep. The interview only asks: nothing is changed in the folder.",
                if creating { "Creates" } else { "Saves" }
            ))),
    );
    // Its keys (KeyCard.tsx TeammateKeysField), for a teammate that exists: a new one has no id to keep them under yet.
    if let Some(id) = panel.editing.as_deref().filter(|_| !creating) {
        body = body.child(crate::key_card::field(s, p, id, &who));
    }
    if !creating
        && let Some(tm_id) = panel.entry["teammateId"].as_str().filter(|s| !s.is_empty())
    {
        if let Some(lessons) = lessons_field(panel, tm_id, &l) { body = body.child(lessons); }
        if let Some(skills) = skills_field(s, tm_id, &l) { body = body.child(skills); }
    }
    body = body.child(voice_field(s, &l, &name_now));
    // `.lc-dialog__summary` / `.lc-summarycard` (1086-1099; shell.css:11218-11246): the mode the next run takes, and APPROVALS.
    let summary = locust_core::mode_facts::mode_summary(shown_route(s).as_ref().map(|r| r.mode.as_str()).unwrap_or("ask"));
    body = body.child(
        row()
            .key("team-summary")
            .w_full()
            .center_y()
            .gap(9.0)
            .py(11.0)
            .px(13.0)
            .radius(crate::look::shape::PEOPLE_PANEL_EDIT_FORM_SURFACE)
            .border(1.0, l.c("border-card"))
            .border_layout()
            .fill(l.c("bg-raised"))
            .child(text(summary).key("team-permissions").font(l.ty.body).color(l.c("text-secondary")).grow(1.0).shrink().min_w(0.0).wrap())
            .child(text("APPROVALS".to_owned()).key("team-summary-label").font(summary_label_style(&l)).color(l.c("text-muted"))),
    );
    if !panel.error.is_empty() {
        body = body.child(text(panel.error.clone()).key("team-dialog-error").font(l.ty.body).color(l.c("red-text")).w_full().wrap());
    }
    // `.lc-dialog__foot` (shell.css:11262-11270): Cancel, the ghost, then the primary, at the right (1104-1116).
    let save_label = if creating { "Create teammate" } else { "Save changes" };
    let mut save_button = crate::look::controls::primary_button(&l, save_label, !can_create).key("team-save");
    if can_create {
        // NewTeammateDialog.tsx:378–384: a second queued press may not save an already-closed draft.
        save_button = save_button.on_press(|s: &mut State| {
            if s.people_panel.form_open { save(s); }
        });
    }
    let foot = row()
        .key("team-dialog-foot")
        .w_full()
        .center_y()
        .gap(10.0)
        .pt(12.0)
        .pr(16.0)
        .pb(12.0)
        .pl(20.0)
        .fill(l.c("bg-raised"))
        .child(el().grow(1.0))
        .child(crate::look::controls::ghost_button(&l, "Cancel").key("team-cancel").on_press(close_form))
        .child(save_button);
    // `.lc-dialog` (shell.css:10705-10717): 560 wide, raised-2, the dialog edge, radius 14, the top highlight and the
    // palette's shadow; the head and the foot stay, the body between them scrolls.
    let mut dialog = col()
        .key("team-form")
        .role("dialog")
        .label(title)
        .w(560.0)
        .shrink()
        .min_h(0.0)
        .radius(crate::look::shape::PEOPLE_PANEL_EDIT_FORM_DIALOG)
        .clip_rounded(crate::look::shape::PEOPLE_PANEL_EDIT_FORM_DIALOG)
        .fill(l.c("bg-raised-2"))
        .border(1.0, l.c("dialog-edge"))
        .border_layout()
        .box_shadow(rune::Shadow { y: 1.0, inset: true, color: l.c("dialog-highlight"), ..rune::Shadow::default() });
    for shadow in l.t.shadows("shadow-palette") {
        dialog = dialog.box_shadow(shadow);
    }
    crate::window_glass::frosted_surface(s, p.dark, dialog)
        .child(head)
        .child(el().key("team-dialog-head-edge").w_full().h(1.0).fill(l.c("border-hairline")))
        .child(col().key("team-dialog-body").w_full().shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(body))
        .child(el().key("team-dialog-foot-edge").w_full().h(1.0).fill(l.c("border-hairline")))
        .child(foot)
}

/// `.lc-field--switch` (shell.css:3965-3975): the switch, then its name and what it means in a column 2 apart.
fn switch_field(l: &crate::look::controls::Look, key: &str, on: bool, name: &str, said: String, press: impl Fn(&mut State) + 'static) -> El {
    row()
        .key(format!("{key}-field"))
        .w_full()
        .gap(l.t.px("space-3"))
        .child(crate::look::controls::switch(l, on, name, false).key(key.to_owned()).mt(1.0).on_press(press))
        .child(col().gap(2.0).grow(1.0).shrink().min_w(0.0).child(field_label(l, name)).child(field_hint(l, said)))
}

/// Role (NewTeammateDialog.tsx:768-801): `.lc-rolegrid` of `.lc-rolecard`s (shell.css:11134-11170), the chosen one
/// lime; for Custom, "What they do" (`.lc-field--roletitle`, shell.css:16062-16077).
fn role_section(s: &State, l: &crate::look::controls::Look) -> El {
    let panel = &s.people_panel;
    let chosen = panel.fields.get(1).map(|f| f.text.trim().to_owned()).unwrap_or_default();
    let gap = l.t.px("space-4");
    // shell.css:24–37,11140–11170: the name inherits the shell's leading. The
    // button centers its content in its grid slot, inside its border and padding.
    let name_style = l.ty.control.lh(l.t.px("text-control") * type_::LEADING);
    let hover = crate::look::press::ease(crate::look::motion::CONTROL_HOVER_SECONDS);
    let card = |role: &'static str, desc: &'static str| {
        let on = chosen == role;
        row()
            .key(format!("team-role-{role}"))
            .w_full()
            .min_w(0.0)
            .center_y()
            .py(10.0)
            .px(12.0)
            .radius(crate::look::shape::PEOPLE_PANEL_ROLE_SECTION_TEAM_ROLE)
            .border(1.0, l.c(if on { "lime-border" } else { "border-card" }))
            .border_layout()
            .fill(l.c(if on { "lime-tint" } else { "bg-raised" }))
            .hover_border(if on { l.c("lime-border") } else { l.c("hover-border") })
            .hover_motion(hover, hover)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .role("radio")
            .checked(on)
            .label(role)
            .focusable(true)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text(role.to_owned()).key(format!("team-role-name-{role}")).font(name_style).color(l.c("text-primary")).wrap())
                    .child(
                        text(desc.to_owned())
                            .key(format!("team-role-desc-{role}"))
                            .font(rune::TextStyle { size: l.t.px("text-description"), weight: 400.0, line_height: 0.0, ..l.ty.body }.lh(l.t.px("text-description") * 1.4))
                            .color(l.c("text-muted"))
                            .mt(3.0)
                            .wrap(),
                    ),
            )
            .on_press(move |s: &mut State| {
                if let Some(f) = s.people_panel.fields.get_mut(1) {
                    *f = field(role);
                }
            })
    };
    let mut grid = col().key("team-roles").role("radiogroup").label("Role").w_full().gap(gap);
    for pair in ROLE_CARDS.chunks(2) {
        // `grid-template-columns: repeat(2, minmax(0, 1fr))`: two equal columns, the odd one out in the first.
        let mut line = row().w_full().equal_columns(2).gap(gap);
        for (role, desc) in pair {
            line = line.child(card(role, desc));
        }
        grid = grid.child(line);
    }
    let mut section = col().key("team-role-section").w_full().gap(l.t.px("space-4")).child(field_label(l, "Role")).child(grid);
    // NewTeammateDialog.tsx:790–798: a single-line input with maxLength={60}.
    if chosen == "Custom" {
        section = section.child(
            col()
                .key("team-role-title-field")
                .w_full()
                .gap(l.t.px("space-3"))
                .mt(l.t.px("space-5"))
                .child(field_label(l, "What they do"))
                .child(
                    text_input(&panel.role_title, rune::TextStyle { size: l.t.px("text-control"), weight: 400.0, line_height: 0.0, ..l.ty.body })
                        .placeholder("e.g. Release manager, or Reviews every PR for security", l.c("text-faint"))
                        .key("team-role-title")
                        .label("What they do")
                        .w_full()
                        .py(l.t.px("space-4"))
                        .px(l.t.px("space-5"))
                        .radius(l.t.px("radius-control"))
                        .border(1.0, l.c("border-control"))
                        .fill(l.c("bg-field"))
                        .color(l.c("text-primary"))
                        .on_edit(|s: &mut State| use_max_length(&mut s.people_panel.role_title, 60)),
                )
                .child(field_hint(l, "Shown beside their name, and told to their AI agent as their role.".to_owned())),
        );
    }
    section
}

/// Connectors (NewTeammateDialog.tsx:888-930), for a teammate that exists, once Claude Code has said which it has.
fn connectors_field(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    let panel = &s.people_panel;
    let id = panel.entry["teammateId"].as_str().filter(|id| !id.is_empty())?.to_owned();
    let found = s.connectors.connectors.as_ref().filter(|c| !c.is_empty())?;
    let narrowed: Vec<String> = panel.entry["connectors"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect();
    // `.lc-connectorgrid` (shell.css:16171-16175) of `.lc-connectorpick`s (16177-16201).
    let mut grid = row().key("team-connectors").role("group").label("Connectors this teammate may use").w_full().flex_wrap().gap(l.t.px("space-3"));
    for connector in found {
        let on = narrowed.contains(&connector.name);
        let ready = connector.status == locust_core::connector_reader::Status::Connected;
        let title = if ready {
            format!("{} — {}", connector.name, connector.location)
        } else {
            format!("{} — {}", connector.name, if connector.status == locust_core::connector_reader::Status::NeedsAuth { "not signed in yet" } else { "not responding" })
        };
        let next: Vec<String> = if on { narrowed.iter().filter(|n| **n != connector.name).cloned().collect() } else { narrowed.iter().cloned().chain([connector.name.clone()]).collect() };
        let id = id.clone();
        let mut pick = row()
            .key(format!("team-connector-{}", connector.name))
            .h(26.0)
            .px(10.0)
            .center_y()
            .radius(l.t.px("radius-control"))
            .border(1.0, l.c(if on { "lime-border" } else { "border-control" }))
            .fill(l.c(if on { "lime-tint" } else { "bg-control" }))
            .role("checkbox")
            .checked(on)
            .label(connector_label(&connector.name))
            .help(title)
            .focusable(true)
            .child(text(connector_label(&connector.name)).font(l.ty.body).color(l.c(if on { "text-primary" } else { "text-muted" })))
            .on_press(move |s: &mut State| set_teammate_connectors(s, &id, next.clone()));
        if !ready {
            pick = pick.opacity(0.55);
        }
        grid = grid.child(pick);
    }
    Some(
        col()
            .key("team-connectors-field")
            .w_full()
            .gap(l.t.px("space-3"))
            .mt(l.t.px("space-5"))
            .child(field_label(l, "Connectors"))
            .child(grid)
            .child(field_hint(l, if narrowed.is_empty() {
                "Off. This teammate works without your connectors, which keeps each Claude Code turn about ten times lighter. Tick the ones it may use.".to_owned()
            } else {
                "On. The ticked ones work without asking. While any is ticked, Claude Code loads all your connectors, and a call to one not ticked asks you first.".to_owned()
            })),
    )
}

/// Monthly limit (NewTeammateDialog.tsx:952-981): `.lc-field--limit` with the `$` drawn inside a 168-wide box
/// (`.lc-limitinput`, shell.css:16110-16146), amber-edged and said in amber when it does not read.
fn limit_field(s: &State, l: &crate::look::controls::Look, creating: bool, name_now: &str, invalid: bool) -> El {
    let panel = &s.people_panel;
    let spent = month_spend(s, panel.entry["teammateId"].as_str().unwrap_or(""));
    let org_cap = locust_core::org_policy::current().policy.get("monthlyLimitUsd").and_then(serde_json::Value::as_f64);
    let mut out = col().key("team-limit-field").w_full().gap(l.t.px("space-3")).mt(l.t.px("space-5")).child(field_label(l, "Monthly limit"));
    if let Some(cap) = org_cap {
        out = out
            .child(text("Set by your organization".to_owned()).font(l.ty.body).color(l.c("text-muted")))
            .child(field_hint(l, format!("Maximum {cap:.2} USD. You can set a lower amount.")));
    }
    let control = rune::TextStyle { size: l.t.px("text-control"), weight: 400.0, line_height: 0.0, ..l.ty.body };
    let pad = l.t.px("space-5");
    let input = text_input(&panel.limit, control)
        .placeholder(org_cap.map(|c| format!("{c:.2}")).unwrap_or_else(|| "No limit".to_owned()), l.c("text-faint"))
        .key("team-monthly-limit")
        .label("Monthly limit")
        .disabled(org_cap == Some(0.0))
        .invalid(invalid)
        .w_full()
        .py(l.t.px("space-4"))
        .pr(pad)
        .pl(pad + 12.0)
        .radius(l.t.px("radius-control"))
        .border(1.0, l.c(if invalid { "amber-border" } else { "border-control" }))
        .fill(l.c("bg-field"))
        .color(l.c("text-primary"))
        .on_edit(|s: &mut State| &mut s.people_panel.limit)
        // NewTeammateDialog.tsx:967–969: keep the spelling while the
        // person types, then show two decimals only for a numeric limit.
        // Early focus changes run before the next input; a removed
        // field receives no blur. Cancellation discards this local
        // draft, and opening any editor initializes it from that entry.
        // This formats only the draft, never a separate save.
        .on_focus_change_before_next_input(|s: &mut State, focused, _| {
            if focused { return; }
            if let Ok(Some(amount)) = locust_core::teammate_month::parsed_limit(&s.people_panel.limit.text) {
                let shown = format!("{amount:.2}");
                if s.people_panel.limit.text != shown {
                    s.people_panel.limit.replace_text(shown);
                }
            }
        });
    out = out.child(
        row()
            .key("team-limit-box")
            .w(168.0)
            .center_y()
            .child(input)
            .child(row().absolute(pad, 0.0).h_full().center_y().child(text("$".to_owned()).key("team-limit-currency").font(control.mono()).color(l.c("text-muted")))),
    );
    let who = if name_now.is_empty() { "This teammate" } else { name_now };
    out = out.child(if invalid {
        // Under an organization's maximum an empty box is not allowed, so it is not offered.
        let how = if org_cap.is_some() {
            "Enter an amount like 5 or 12.50, at or below your organization's maximum."
        } else {
            "Enter an amount like 5 or 12.50, or leave it empty for no limit."
        };
        text(how.to_owned()).key("team-limit-hint").font(l.ty.body).color(l.c("amber-text")).w_full().wrap()
    } else {
        field_hint(l, locust_core::teammate_month::limit_hint(who, spent.as_ref(), !creating)).key("team-limit-hint")
    });
    if let Some(error) = &panel.month_error {
        out = out.child(text(format!("This month's spending could not be read: {error}")).font(l.ty.body).color(l.c("red-text")).w_full().wrap());
    }
    out
}

/// NewTeammateDialog.tsx:1010–1016 consumes the last loaded list. Worker's
/// stamps and file reads never hold the presentation thread. Unreadable is
/// unknown; it does not withdraw a previously shown lesson.
fn refresh_edit_lessons(s: &mut State) -> bool {
    let visible = teammate_dialog_open(s);
    let panel = &mut s.people_panel;
    let scope = visible.then(|| {
        let id = panel.entry["teammateId"].as_str().filter(|id| !id.is_empty())?;
        let store = s.data.as_ref()?;
        Some(LessonScope { root: store.root().to_owned(), electron: store.electron().to_owned(), teammate: id.to_owned() })
    }).flatten();
    let changed_scope = panel.lesson_scope != scope;
    if changed_scope {
        panel.lesson_job.cancel();
        panel.lesson_worker = Default::default();
        panel.lesson_scope = scope.clone();
        panel.lesson_teammate = scope.as_ref().map(|scope| scope.teammate.clone());
        panel.lessons = Default::default();
    }
    let Some(scope) = scope else { return changed_scope; };
    // Take before asking: a reply may already be ready on this look.
    if let Some(changed) = land_lesson_read(panel, &scope) {
        return changed || changed_scope;
    }
    if !panel.lesson_job.is_pending() {
        let store = s.data.as_ref().unwrap().clone();
        let worker = panel.lesson_worker.clone();
        #[cfg(test)]
        let gate = panel.lesson_gate.clone();
        panel.lesson_job.request_opt(scope, move |scope| {
            #[cfg(test)]
            if let Some(gate) = gate { gate(); }
            let mut worker = worker.lock().unwrap_or_else(|e| e.into_inner());
            if worker.scope.as_ref() != Some(&scope) {
                *worker = LessonWorker::default();
                worker.scope = Some(scope.clone());
            }
            let changed = worker.cache.refresh(&crate::draw_cache::profile_paths(&store, crate::draw_cache::LESSONS_FILE),
                || locust_core::tune_lesson_store::list_checked(&store, Some(&scope.teammate)).ok());
            changed.then(|| LessonRead {
                scope,
                value: worker.cache.value().clone(),
                #[cfg(test)]
                reads: worker.cache.reads,
            })
        });
    }
    changed_scope
}

fn land_lesson_read(panel: &mut Panel, scope: &LessonScope) -> Option<bool> {
    let answer = panel.lesson_job.take()?;
    if &answer.scope != scope { return Some(false); }
    #[cfg(test)]
    { panel.lessons.reads = answer.reads; }
    if let Some(lessons) = answer.value {
        let changed = panel.lessons.value != lessons;
        panel.lessons.value = lessons;
        return Some(changed);
    }
    Some(false)
}

#[cfg(test)]
pub(super) fn wait_for_lessons_test(s: &mut State) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while s.people_panel.lesson_job.is_pending() {
        assert!(std::time::Instant::now() < deadline, "lesson read did not end");
        std::thread::yield_now();
    }
    let panel = &mut s.people_panel;
    if let Some(scope) = panel.lesson_scope.clone() { land_lesson_read(panel, &scope); }
}

/// Tune lessons (NewTeammateDialog.tsx:1013-1033): `.lc-field--lessons` (shell.css:25073-25074), each line with a ghost Remove.
fn lessons_field(panel: &Panel, tm_id: &str, l: &crate::look::controls::Look) -> Option<El> {
    let lessons = (panel.lesson_teammate.as_deref() == Some(tm_id)).then(|| panel.lessons.value())?;
    if lessons.is_empty() {
        return None;
    }
    let mut list = col().w_full().gap(l.t.px("space-2"));
    for lesson in lessons {
        let lid = lesson.lesson_id.clone();
        list = list.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text(locust_core::tune::tune_lesson_line(&lesson.when, &lesson.r#do)).font(l.ty.body).color(l.c("text-primary")).grow(1.0).shrink().min_w(0.0).wrap())
                .child(crate::look::controls::ghost_button(l, "Remove").key(format!("team-lesson-remove-{}", lesson.lesson_id)).on_press(move |s: &mut State| {
                    let removed = s.data.as_ref().is_some_and(|store| locust_core::tune_lesson_store::remove(store, &lid).is_ok());
                    let panel = &mut s.people_panel;
                    if removed {
                        panel.lesson_job.cancel();
                        panel.lesson_worker = Default::default();
                        panel.lessons.value.retain(|lesson| lesson.lesson_id != lid);
                        panel.error.clear();
                    } else {
                        panel.error = "That lesson could not be removed. It is still here.".into();
                    }
                    refresh_edit_lessons(s);
                    request_profile(s);
                })),
        );
    }
    Some(col().key("team-tune-lessons").w_full().gap(l.t.px("space-3")).mt(l.t.px("space-5")).child(field_label(l, "Tune lessons")).child(list))
}

/// NewTeammateDialog.tsx:1035–1068 consumes the held skill list. Index and
/// body stamps are sampled only on the worker, including external edits.
fn refresh_edit_skills(s: &mut State) -> bool {
    use locust_core::teammate_skills::{EDIT_INDEX_PATH, edit_index};
    let visible = teammate_dialog_open(s);
    let panel = &mut s.people_panel;
    let scope = visible.then(|| {
        let id = panel.entry["teammateId"].as_str().filter(|id| !id.is_empty())?;
        let store = s.data.as_ref()?;
        Some(LessonScope { root: store.root().to_owned(), electron: store.electron().to_owned(), teammate: id.to_owned() })
    }).flatten();
    let changed_scope = panel.skill_scope != scope;
    if changed_scope {
        panel.skill_job.cancel();
        panel.skill_worker = Default::default();
        panel.skill_scope = scope.clone();
        panel.skill_teammate = scope.as_ref().map(|scope| scope.teammate.clone());
        panel.skills = Default::default();
    }
    let Some(scope) = scope else { return changed_scope; };
    if let Some(changed) = land_skill_read(panel, &scope) {
        return changed || changed_scope;
    }
    if !panel.skill_job.is_pending() {
        let store = s.data.as_ref().unwrap().clone();
        let worker = panel.skill_worker.clone();
        #[cfg(test)]
        let gate = panel.skill_gate.clone();
        panel.skill_job.request_opt(scope, move |scope| {
            #[cfg(test)]
            if let Some(gate) = gate { gate(); }
            #[cfg(test)]
            locust_core::teammate_skills::take_skill_body_reads();
            let mut worker = worker.lock().unwrap_or_else(|e| e.into_inner());
            let SkillWorker { index, skills } = &mut *worker;
            let indexes = crate::draw_cache::profile_paths(&store, EDIT_INDEX_PATH);
            let changed = index.refresh(&indexes, || Some(edit_index(&store, &scope.teammate)));
            let index = index.value().as_ref()?;
            let paths: Vec<_> = indexes.into_iter().chain(index.iter().flat_map(|index| index.body_paths())).collect();
            if changed { *skills = Default::default(); }
            let changed = skills.refresh(&paths, || Some(index.as_ref().map(|index| index.read()).map_err(Clone::clone))) || changed;
            let value = skills.value().clone()?;
            changed.then(|| SkillRead {
                scope, value,
                #[cfg(test)]
                body_reads: locust_core::teammate_skills::take_skill_body_reads(),
            })
        });
    }
    changed_scope
}

fn land_skill_read(panel: &mut Panel, scope: &LessonScope) -> Option<bool> {
    let answer = panel.skill_job.take()?;
    if &answer.scope != scope { return Some(false); }
    #[cfg(test)]
    { panel.skills.body_reads += answer.body_reads; }
    // Keep a known list through a refusal. There is no evidence of removal.
    if answer.value.is_ok() || panel.skills.value.as_ref().is_none_or(Result::is_err) {
        let changed = panel.skills.value.as_ref() != Some(&answer.value);
        panel.skills.value = Some(answer.value);
        return Some(changed);
    }
    Some(false)
}

#[cfg(test)]
fn wait_for_skills_test(s: &mut State) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while s.people_panel.skill_job.is_pending() {
        assert!(std::time::Instant::now() < deadline, "skill read did not end");
        std::thread::yield_now();
    }
    let panel = &mut s.people_panel;
    let Some(scope) = panel.skill_scope.clone() else { return false; };
    land_skill_read(panel, &scope).unwrap_or(false)
}

/// Skills (NewTeammateDialog.tsx:1035-1068): each skill's name in mono and when to use it, a ghost Remove, then the note.
fn skills_field(s: &State, tm_id: &str, l: &crate::look::controls::Look) -> Option<El> {
    let panel = &s.people_panel;
    let result = (panel.skill_teammate.as_deref() == Some(tm_id)).then(|| panel.skills.value().as_ref()).flatten()?;
    let skills = match result {
        Ok(skills) => skills,
        Err(error) => return Some(col().key("team-tune-skills").w_full().gap(l.t.px("space-3")).mt(l.t.px("space-5"))
            .child(field_label(l, "Skills")).child(field_hint(l, error.clone()))),
    };
    if skills.is_empty() {
        return None;
    }
    let mut list = col().w_full().gap(l.t.px("space-2"));
    for sk in skills {
        let sid = sk.skill_id.clone();
        list = list.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(text(sk.name.clone()).font(l.ty.mono).color(l.c("text-primary")))
                        .child(text(sk.description.clone()).font(l.ty.body).color(l.c("text-muted")).wrap()),
                )
                .child(crate::look::controls::ghost_button(l, "Remove").key(format!("team-skill-remove-{}", sk.skill_id)).on_press(move |s: &mut State| {
                    s.people_panel.skill_problem = None;
                    // NewTeammateDialog.tsx:1047–1053 and main/index.ts:5806–5813
                    // say a refusal beside the skills and keep the existing list.
                    let result = s.data.as_ref().ok_or("Locust is not ready. The teammate’s skills are unchanged.")
                        .and_then(|st| locust_core::teammate_skills::remove(st, &sid)
                            .map_err(|_| "That skill could not be removed. The teammate’s skills are unchanged."));
                    match result {
                        Ok(_) => {
                            let panel = &mut s.people_panel;
                            panel.skill_job.cancel();
                            panel.skill_worker = Default::default();
                            if let Some(Ok(skills)) = &mut panel.skills.value {
                                skills.retain(|skill| skill.skill_id != sid);
                            }
                            refresh_edit_skills(s);
                            request_profile(s);
                        }
                        Err(why) => s.people_panel.skill_problem = Some(why.to_owned()),
                    }
                })),
        );
    }
    let runtime = shown_route(s).map(|r| r.runtime);
    let note = if locust_core::skill_runtimes::takes_skills(runtime.as_deref()) {
        "Kept from tunes. A run loads one only when the work matches when to use it.".to_owned()
    } else {
        format!("Kept from tunes. Only a {} run is handed these, so they wait until this teammate runs on one of them again.", locust_core::skill_runtimes::SKILL_RUNTIME_NAMES)
    };
    Some(col().key("team-tune-skills").w_full().gap(l.t.px("space-3")).mt(l.t.px("space-5"))
        .child(field_label(l, "Skills")).child(list).child(field_hint(l, note))
        // NewTeammateDialog.tsx:1067: lc-field__hint lc-tone-red role=alert.
        .children(panel.skill_problem.as_ref().map(|why| field_hint(l, why.clone())
            .key("team-skill-problem").color(l.c("red-text")).role("alert"))))
}

/// Rust's own account choice for Claude Code and Codex teammates (Electron picks the account inside the RoutePicker and
/// names it in the model's line): kept until the owner decides, because a window test drives it.
fn account_row(s: &State, p: &Palette) -> Option<El> {
    let panel = &s.people_panel;
    let route = shown_route(s);
    let runtime_now = route.as_ref().map(|r| r.runtime.as_str()).unwrap_or("");
    let agent = locust_core::agent_accounts::Agent::parse(runtime_now)?;
    let policy = locust_core::org_policy::current();
    let allowed = locust_core::org_policy::feature_refusal(Some(&policy), "accounts").is_none();
    let matches: Vec<&locust_core::agent_accounts::Account> =
        if allowed { s.agent_accounts.accounts.iter().filter(|a| a.agent == agent).collect() } else { Vec::new() };
    if matches.is_empty() && panel.account.is_none() {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let pick_btn = |title: String, key: String, selected: bool| {
        row()
            .child(text(title).font(type_::LABEL).color(if selected { p.text } else { p.secondary }))
            .padding(6.0)
            .fill(if selected { p.selected } else { p.field })
            .radius(crate::look::shape::PEOPLE_PANEL_ACCOUNT_ROW_CORNER)
            .key(key)
    };
    let mut choices = row().w_full().gap(6.0).center_y();
    choices = choices.child(pick_btn("This computer's sign-in".to_owned(), "team-account-default".to_owned(), panel.account.is_none()).on_press(|s: &mut State| set_form_account(s, None)));
    for acc in matches {
        let acc_id = acc.id.clone();
        let selected = panel.account.as_deref() == Some(acc.id.as_str());
        let label = if acc.state == locust_core::agent_accounts::AccountState::Ready { acc.name.clone() } else { format!("{} (sign in)", acc.name) };
        choices = choices.child(pick_btn(label, format!("team-account-{}", acc.id), selected).on_press(move |s: &mut State| set_form_account(s, Some(acc_id.clone()))));
    }
    Some(col().w_full().gap(6.0).child(field_label(&l, "Account")).child(choices))
}

/// Screens.tsx's roster (`.lc-rostergrid`, `.lc-rostercard`): a card per teammate with its face, name and role, the
/// message, edit and remove buttons, its route and mode, how many conversations and when it last ran, and its three most
/// recent conversations; then the New teammate card.
fn team_grid(s: &State, p: &Palette) -> El {
    use crate::team_board::Section;
    let panel = &s.people_panel;
    let l = crate::look::controls::Look::of(p);
    let team = panel.team["teammates"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    // Sidebar loads both profiles. Its rows can arrive before their full summaries have been painted.
    let only_listed: Vec<ledger::Summary> = s.recent.iter().filter(|r| !s.ledger_summaries.contains_key(&r.id))
        .map(|r| ledger::Summary {
            mission_id: r.id.clone(), title: r.title.clone(), updated: r.updated.clone(),
            running: r.state == "running", failed: r.state == "failed", cancelled: r.state == "cancelled",
            ..Default::default()
        }).collect();
    // Borrowed: every summary, its prompts included, was copied each time the page was built.
    let mut missions: locust_core::teammate_work::ById = s.ledger_summaries.iter().map(|(id, m)| (id.as_str(), m)).collect();
    for m in &only_listed {
        missions.entry(m.mission_id.as_str()).or_insert(m);
    }
    let mut owners: RosterOwners = panel.team["missionOwners"].as_object().into_iter().flatten()
        .filter_map(|(mission, owner)| Some((mission.clone(), owner.as_str()?.to_owned())))
        .collect();
    owners.extend(panel.roster_owners.clone());
    let groups = crate::team_board::team_board(team, |t| {
        let id = t["teammateId"].as_str().unwrap_or("");
        crate::home_panel::teammate_section(s, id, s.teammates.iter().any(|m| m.id == id && m.busy), t["route"]["runtime"].as_str())
    });
    // shell.css:11832–11841,11863–11896. A quiet team is an auto-fill grid. With a board,
    // each urgent section is a column and Ready occupies what is left beside it.
    let width = panel.roster_width.unwrap_or(900.0);
    let gap = l.t.px("space-5");
    let gap_board = l.t.px("space-6");
    let columns = |space: f32, min: f32| (((space + gap) / (min + gap)) as usize).max(1);
    let new_card = || team_new(&l);
    let mut rows = col().key("team-grid").w_full().gap(gap_board).on_layout(|s: &mut State, rect| {
        if rect[2].is_finite() && rect[2] > 0.0 && s.people_panel.roster_width != Some(rect[2]) {
            s.people_panel.roster_width = Some(rect[2]);
        }
    });
    let waiting = crate::rail::needs_you_items(s);
    let card = |t: &Value, section: Section, board: bool| team_card(s, p, &l, t, section, board, &missions, &owners, &waiting);
    let Some(groups) = groups else {
        return rows.child(col().w_full().equal_columns(columns(width, 280.0)).gap(gap)
            .children(team.iter().map(|t| card(t, Section::Ready, false)).chain(std::iter::once(new_card()))));
    };
    let last = groups.len() - 1;
    let mut line = row().w_full().gap(gap_board).items_start();
    let mut used = 0.0;
    for (index, (section, members)) in groups.into_iter().enumerate() {
        let basis = width.min(256.0);
        if used > 0.0 && width - used < basis {
            rows = rows.child(line);
            line = row().w_full().gap(gap_board).items_start();
            used = 0.0;
        }
        let section_width = if section == Section::Ready { (width - used).max(basis) } else { basis };
        used += section_width + gap_board;
        let mut grid = col().w_full().equal_columns(if section == Section::Ready { columns(section_width, 240.0) } else { 1 }).gap(gap);
        for t in members.iter().copied() { grid = grid.child(card(t, section, true)); }
        if index == last { grid = grid.child(new_card()); }
        let ink = if section == Section::NeedsYou { l.c("amber-text") } else { l.c("text-secondary") };
        let dot = match section { Section::NeedsYou => "amber", Section::Working => "lime", Section::Finished => "green", Section::Ready => "text-muted" };
        line = line.child(col().key(format!("team-section-{}", section.title())).w(section_width).gap(l.t.px("space-4"))
            .child(row().role("heading").level(2).label(section.title()).gap(l.t.px("space-3")).center_y()
                .child(el().size(7.0, 7.0).radius(crate::look::shape::PEOPLE_PANEL_TEAM_GRID_TEAM_SECTION).fill(l.c(dot)).a11y_hidden())
                .child(text(section.title()).font(type_::GROUP_LABEL.lh(12.0 * type_::LEADING)).color(ink))
                .child(text(members.len().to_string()).key(format!("team-section-count-{}", section.title())).font(type_::ROSTER_COUNT).color(ink).opacity(0.7)))
            .child(grid));
    }
    rows.child(line)
}

fn team_icon(l: &crate::look::controls::Look, icon: &'static rune::Icon, label: String) -> El {
    // Screens.tsx:732–759 uses both ghostbutton and iconbutton. shell.css:17683–17699
    // wins the size, rest ink and even Remove's hover. The ghostbutton transitions
    // only its background (:11272–11282); the icon ink and :active scale snap (:267–269).
    let radius = l.t.px("radius-button");
    let wash = crate::look::press::ease(crate::look::motion::CONTROL_HOVER_SECONDS);
    row().size(28.0, 28.0).center().role("button").label(label).focusable(true)
        .radius(radius).hover_group().hover_motion(rune::Curve::Instant, rune::Curve::Instant)
        .press_scale(crate::look::motion::SEND_PRESS_SCALE)
        .press_motion(rune::Anim::INSTANT)
        .child(el().key("team-action-wash").radius(radius).a11y_hidden()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .hover(l.c("hover-surface-strong")).hover_motion(wash, wash))
        .child(crate::look::controls::glyph(l, icon, 14.0, Some(l.c("text-muted")))
            .key("team-action-mark").group_color(l.c("text-primary")))
}

fn team_has(s: &State, id: &str) -> bool {
    team_is_shown(s) && s.people_panel.team["teammates"].as_array().is_some_and(|entries| entries.iter().any(|e| e["teammateId"] == id))
}

// ArmedButton.tsx: the second press is a distinct decision, never the second click of a double-click.
#[derive(Clone, Copy)]
enum RosterPress {
    Live(std::time::Instant),
    #[cfg(test)]
    Fixture(u32),
}

/// Set the existing monotonic armed-press fixture clock. A drawn frame's
/// animation delta is not the input timestamp used by ArmedButton.
#[cfg(test)]
pub(super) fn set_roster_press_clock_test(s: &mut State, ms: u32) {
    s.people_panel.roster_now = Some("2026-11-25T12:00:00Z".parse().unwrap());
    s.people_panel.roster_press_ms = ms;
}

fn roster_press(s: &State, tx: &Tx) -> RosterPress {
    #[cfg(test)]
    if s.people_panel.roster_now.is_some() { return RosterPress::Fixture(s.people_panel.roster_press_ms); }
    let _ = s;
    RosterPress::Live(tx.input_time().unwrap_or_else(std::time::Instant::now))
}

fn disarm_team_removal(s: &mut State, id: &str) -> bool {
    if s.people_panel.removing.as_deref() != Some(id) { return false; }
    s.people_panel.removing = None;
    s.people_panel.removing_at = None;
    true
}

/// The second press removes only 400 ms or more after the first (ArmedButton.tsx:39-73), on the live clock and the
/// test clock alike.
fn armed_long_enough(ms: u128) -> bool {
    ms >= 400
}

fn confirm_team_removal(s: &mut State, id: &str, tx: &Tx) {
    if !team_has(s, id) || s.people_panel.removing.as_deref() != Some(id) { return; }
    let settled = s.people_panel.removing_at.is_some_and(|at| match (roster_press(s, tx), at) {
        (RosterPress::Live(now), RosterPress::Live(at)) => armed_long_enough(now.saturating_duration_since(at).as_millis()),
        #[cfg(test)]
        (RosterPress::Fixture(now), RosterPress::Fixture(at)) => armed_long_enough(u128::from(now.saturating_sub(at))),
        #[cfg(test)]
        _ => false,
    });
    if !settled { return; }
    disarm_team_removal(s, id);
    request_remove(s,id);
}

/// App.tsx:7157-7172: a teammate removed mid-run is stopped first, then taken off the roster. A stop that
/// is refused does not keep the teammate; a list of running turns that can't be read does, as nothing then says what to
/// stop. The Team page and the roster's right-click menu both remove through here.
pub(super) fn remove_on_disk(store:&crate::store::Store,id:&str,demo:bool,
    stand_in:Option<Arc<dyn locust_core::engine_api::EngineApi>>)->Result<bool,String> {
    let file = people::team(store)?;
    let row = file["teammates"].as_array().and_then(|rows|rows.iter().find(|r|r["teammateId"]==id))
        .ok_or("That teammate could not be found.")?;
    let own = row["ownBrowser"] == true;
    let theirs: std::collections::HashSet<String> = file["missionOwners"].as_object().into_iter().flatten()
        .filter(|(_, who)| who.as_str() == Some(id)).map(|(mission, _)| mission.clone()).collect();
    if !demo && !theirs.is_empty() {
        // Electron dispatches Stop before the removal IPC (App.tsx:7142–7149).
        // The native engine exposes a synchronous port, not a fire-and-forget
        // one. This is the shared removal WORKER, never the window thread:
        // invoke Stop here so its request cannot race the profile deletion.
        // A known run's refused Stop still does not veto removal, as in
        // Electron. An unavailable fresh live list is not a known empty one.
        let engine: &dyn locust_core::engine_api::EngineApi = match &stand_in {
            Some(engine)=>engine.as_ref(),None=>locust_core::engine_api::api(),
        };
        let running=engine.running_now().map_err(|_|
            "Locust could not check that teammate’s running turns. Nothing was removed.")?;
        for run in running.iter().filter(|run| theirs.contains(*run)) {
            let _ = engine.stop(run);
        }
    }
    people::remove_teammate(store, id)?;
    Ok(own)
}

struct RemoveAction {
    id:String,
    scope:ReadScope,
    team_revision:u64,
    from_team:bool,
    job:Latest<Result<RemoveAnswer,String>>,
}
struct RemoveAnswer {
    own:bool,
    profile:TeamActivity,
    team:Option<(Value,Vec<Teammate>)>,
    org:crate::org::OrgState,
}

/// Shared worker entry for the Team and context menu. Capture the full
/// profile reload on the same worker after the once-accepted removal.
pub(crate) fn request_remove(s:&mut State,id:&str) {
    if !s.teammates.iter().any(|mate|mate.id==id) {return;}
    if let Some(running)=&s.people_panel.remove_action {
        if running.id!=id {remove_refused(s,team_is_shown(s),"Another teammate is still being removed. Try again in a moment.".into());}
        return;
    }
    let (Some(store),Some(scope))=(s.data.clone(),ReadScope::current(s)) else {remove_refused(s,team_is_shown(s),"No native data folder".into());return;};
    let team_revision=s.people_panel.team_revision;
    let routine_revision=s.routines.read_revision;
    let rule_revision=s.people_panel.rule_removals.revision;
    let note_at_press=s.people_panel.note.text.clone();
    let demo=s.demo;
    let who=id.to_owned();
    let asked=scope.clone();
    let job=s.waiting.sibling().own_workers();
    #[cfg(test)]
    let hold=s.people_panel.remove_hold.take();
    job.request((),move |()| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
            #[cfg(test)]
            if let Some(hold)=hold {hold();}
            let own=remove_on_disk(&store,&who,demo,None)?;
            let answer=read_profile(&store,ReadKind::Full,asked.folder.as_deref());
            let team=answer.profile.as_ref().and_then(|p|p.as_ref().ok()).and_then(|p|
                native::parse_roster(&p.team.to_string()).ok().map(|members|(p.team.clone(),members)));
            let org=crate::org::load_org(&store);
            Ok(RemoveAnswer {own,team,org,profile:TeamActivity {scope:asked,kind:ReadKind::Full,
                routine_revision,rule_revision,team_revision,note_at_press,answer:Ok(answer)}})
        })).unwrap_or_else(|_|Err("The teammate removal could not be confirmed. Check Team before trying again.".into()))
    });
    s.people_panel.remove_action=Some(RemoveAction {id:id.into(),scope,team_revision,from_team:team_is_shown(s),job});
}
fn poll_remove(s:&mut State)->bool {
    let Some(pending)=&s.people_panel.remove_action else {return false;};
    let Some(answer)=pending.job.take() else {return false;};
    let pending=s.people_panel.remove_action.take().unwrap();
    let Some(current)=ReadScope::current(s) else {return false;};
    if current.root!=pending.scope.root||current.electron!=pending.scope.electron {return false;}
    match answer {
        Ok(removed)=>{
            if removed.own {crate::browser_panel::forget_sign_ins(s,&pending.id);}
            s.mission_owners.retain(|_,owner|owner!=&pending.id);
            let fresh=current==pending.scope&&s.people_panel.team_revision==pending.team_revision;
            if fresh {
                land_profile(s,removed.profile);
                if let Some((loaded,team))=removed.team {
                    s.org=removed.org;
                    apply_team_loaded(s,team,loaded);
                } else {forget_drawn_teammate(s,&pending.id);}
            } else {
                // Removal itself is confirmed, but a newer project/roster
                // must not inherit this older full reload.
                forget_drawn_teammate(s,&pending.id);
                request_profile(s);
            }
        }
        Err(words)=>{
            remove_refused(s,pending.from_team,words);
        }
    }
    true
}
/// A removal that was refused says why where it was asked: on the Team page, else in the status line.
fn remove_refused(s:&mut State,from_team:bool,words:String) {
    if from_team {s.people_panel.error=words;}
    else {s.status=words;s.status_tone=StatusTone::Amber;}
}
#[cfg(test)]
pub(super) fn wait_for_remove_test(s:&mut State) {
    let until=std::time::Instant::now()+Duration::from_secs(30);
    while s.people_panel.remove_action.is_some() {
        poll_remove(s);
        assert!(std::time::Instant::now()<until,"the removal never answered");
        std::thread::yield_now();
    }
}
/// A confirmed browser action installs only the deletion receipt and uses
/// the very same roster reader as the native Team page. No covered draft
/// or newer project's list is replaced by a worker's old snapshot.
pub(super) fn apply_desk_removal(s:&mut State,id:&str,own:bool) {
    if own {crate::browser_panel::forget_sign_ins(s,id);}
    s.mission_owners.retain(|_,owner|owner!=id);
    forget_drawn_teammate(s,id);
    request_profile(s);
    crate::refresh_recent(s);
}

fn forget_drawn_teammate(s:&mut State,id:&str) {
    let mut loaded=s.people_panel.team.clone();
    if let Some(rows)=loaded["teammates"].as_array_mut(){rows.retain(|r|r["teammateId"]!=id);}
    if let Some(owners)=loaded["missionOwners"].as_object_mut(){owners.retain(|_,owner|owner!=id);}
    let team=s.teammates.iter().filter(|mate|mate.id!=id).cloned().collect();
    apply_team_loaded(s,team,loaded);
}

fn team_age(s: &State, iso: &str) -> Option<String> {
    #[cfg(test)]
    if let Some(now) = s.people_panel.roster_now { return ago_label_at(iso, now); }
    // A scene pins its own clock (electron-refs.mjs freezes Date), so a locked picture never reads the wall clock.
    if let Some(now) = s.scene_live_now_ms.and_then(chrono::DateTime::from_timestamp_millis) { return ago_label_at(iso, now); }
    ago_label(iso)
}

#[allow(clippy::too_many_arguments)]
fn team_card(s: &State, p: &Palette, l: &crate::look::controls::Look, t: &Value, section: crate::team_board::Section,
    board: bool, missions: &locust_core::teammate_work::ById, owners: &std::collections::HashMap<String, String>,
    waiting: &[locust_core::needs_you::NeedsYouItem]) -> El
{
    use crate::team_board::Section;
    use locust_core::{home_team_state::{Waiting, waiting_line}, needs_you::NeedsYouItem};
    let panel = &s.people_panel;
    let id = t["teammateId"].as_str().unwrap_or("");
    let name = t["name"].as_str().unwrap_or("");
    let role = t["roleTitle"].as_str().or_else(|| t["role"].as_str()).unwrap_or("");
    let runtime = t["route"]["runtime"].as_str().unwrap_or("");
    let model = t["route"]["model"].as_str().unwrap_or("");
    let work = locust_core::teammate_work::teammate_work_in(id, missions, owners, |m| m.title.clone());
    let runs = locust_core::teammate_work::owned_runs(owners, id);
    let last_at = locust_core::teammate_work::last_run(work.last_run_at, panel.last_runs.get(id).map(String::as_str));
    // Recover the age from the completed routine receipt only when the mission time isn't readable.
    // Screens.tsx:787–795 and teammateWork.ts:53–60: retain the ordinary mission time and the existing Runs count.
    let last_at = if last_at.is_none_or(|at| chrono::DateTime::parse_from_rfc3339(at).is_err()) {
        locust_core::teammate_work::last_completed_routine_at(&s.routines.file, id).or(last_at)
    } else { last_at };
    let last = if last_at.is_none() && runs > 0 {
        "unknown".into()
    } else {
        locust_core::teammate_work::last_run_words(last_at, |iso| team_age(s, iso))
    };
    let status = crate::home_panel::teammate_status(s, id, s.teammates.iter().any(|m| m.id == id && m.busy), Some(runtime), role);
    use locust_core::bot_rig::FaceActivity;
    let (presence, activity) = match status.status {
        "working" => (Some(crate::look::bot_stage::PresenceDot::Working), FaceActivity::Working),
        "approval-needed" => (Some(crate::look::bot_stage::PresenceDot::Waiting), FaceActivity::Waiting),
        "blocked" => (Some(crate::look::bot_stage::PresenceDot::Blocked), FaceActivity::Blocked),
        _ => (None, FaceActivity::Idle),
    };
    let face = crate::look::faces::bot_face(s, &format!("team-face-{id}"), id, 44.0,
        crate::look::faces::BotFaceOpts { presence, activity, ..Default::default() }, l);
    let (message, edit_id, remove_id) = (id.to_owned(), id.to_owned(), id.to_owned());
    let mut actions = row().key(format!("team-actions-{id}")).gap(l.t.px("space-1")).center_y()
        .child(team_icon(l, &crate::look::icons::MESSAGE, format!("Message {name}")).help("Message teammate").key(format!("team-message-{id}"))
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                if !team_has(s, &message) { return; }
                if crate::pages::is(s, crate::pages::Page::Team) {
                    crate::pages::show(s, crate::pages::Page::Conversation);
                }
                select_teammate(s, &message, tx);
            }))
        .child(team_icon(l, &crate::look::icons::PENCIL, format!("Edit {name}")).help("Edit teammate").key(format!("team-edit-{id}"))
            .on_press(move |s: &mut State| {
                if team_has(s, &edit_id) { s.people_panel.removing = None; s.people_panel.error.clear(); request_form(s, false, Some(edit_id.clone())); }
            }));
    let remove_button = if panel.remove_action.is_some() {
        team_icon(l, &crate::look::icons::CLOSE, format!("Remove {name}")).disabled(true).hit()
    } else if panel.removing.as_deref() == Some(id) {
        let routine_count = s.org.routines.iter().filter(|routine| routine.teammate.as_deref() == Some(id)).count();
        let question = if routine_count == 0 { format!("Remove {name}?") } else {
            format!("Remove, with {routine_count} {}?", if routine_count == 1 { "routine" } else { "routines" })
        };
        row().h(26.0).px(l.t.px("space-3")).center()
            .fill(l.c("red-tint")).border(1.0, l.c("red-border")).border_layout().radius(l.t.px("radius-button"))
            .role("button").label(question.clone()).focusable(true)
            .child(text(question).key(format!("team-remove-yes-{id}")).font(type_::LABEL).color(l.c("red-text")))
            .on_press_tx(move |s: &mut State, tx: &mut Tx| confirm_team_removal(s, &remove_id, tx))
    } else {
        team_icon(l, &crate::look::icons::CLOSE, format!("Remove {name}")).help("Remove teammate")
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                if team_has(s, &remove_id) && s.people_panel.remove_action.is_none() {
                    s.people_panel.removing = Some(remove_id.clone());
                    s.people_panel.removing_at = Some(roster_press(s, tx));
                }
            })
    };
    let (blur, escape) = (id.to_owned(), id.to_owned());
    actions = actions.child(remove_button.key(format!("team-remove-{id}"))
        .on_physical_input(move |s: &mut State, event, _| {
            matches!(event, rune::PhysicalInput::FocusLost) && disarm_team_removal(s, &blur)
        })
        .on_key(move |s: &mut State, event, _| event.key == Key::Escape && disarm_team_removal(s, &escape)));
    let name_row = row().w_full().center_y().gap(l.t.px("space-5"))
        .child(text(name.to_owned()).font(type_::ROSTER_NAME).color(l.c("text-name")).grow(1.0).min_w(0.0).truncate());
    let mut identity = col().grow(1.0).min_w(0.0).gap(1.0)
        .child(if board { name_row } else { name_row.child(actions.clone()) })
        .child(text(role.to_owned()).font(type_::BODY).color(l.c("text-muted")).wrap());
    // Locust's existing runtime probe names what is actually blocking a teammate here.
    // Keep the actionable diagnosis; ordinary work is only a presence dot as in Team.
    if status.status == "blocked" {
        identity = identity.child(text(status.label.clone()).role("status").label(status.presence)
            .font(type_::LABEL).color(crate::home_panel::teammate_status_color(&status, p)).wrap());
    }
    let head = row().w_full().gap(l.t.px("space-5")).center_y().child(face).child(identity);
    let mut card = col().key(format!("team-card-{id}")).w_full().min_w(0.0).gap(14.0).padding(l.t.px("space-6"))
        .radius(l.t.px("radius-card")).border(1.0, match section { Section::NeedsYou => l.c("amber-border"),
            Section::Finished => l.c("green-border"), _ => l.c("border-hairline") }).border_layout()
        .fill(l.c("bg-raised")).child(head);
    // shell.css:12140–12148 layers the colored wash over the opaque card.
    let tint = match section {
        Section::NeedsYou => Some(l.c("amber-tint")),
        Section::Finished => Some(l.c("green-tint")),
        _ => None,
    };
    if let Some(tint) = tint {
        card = card.gradient(tint, tint);
    }
    if board {
        let inset = l.t.px("space-5");
        let fade = crate::look::press::ease(crate::look::motion::TEAM_ROSTER_ACTIONS_SECONDS);
        card = card.hover_group_focus_within().hover_motion(fade, fade).child(actions.group_opacity(if panel.removing.as_deref() == Some(id) { 1.0 } else { 0.45 }, 1.0)
            .pin(None, Some(inset), Some(inset), None));
    }
    if !runtime.is_empty() && !model.is_empty() {
        let oc_models = s.models.get(id).or_else(|| s.models.get(CARRY_TARGET))
            .and_then(|agents| agents.iter().find(|a| a.runtime == "opencode"))
            .map(|a| a.models.as_slice()).unwrap_or(&[]);
        let dropped = locust_core::connectors_off::dropped_free_model(runtime, Some(model), oc_models);
        let mut words = row().w_full().gap(4.0).center_y();
        if !locust_core::teammate_tooltip::is_own_route(model)
            && let Some(mark) = crate::look::controls::agent_mark(l, runtime, 12.0, l.c("text-secondary"))
        { words = words.child(mark); }
        let mut model_name = text(locust_core::teammate_tooltip::route_label(runtime, model))
            .font(type_::ROSTER_ROUTE).color(if dropped { l.c("amber-text") } else { l.c("text-secondary") }).wrap().shrink();
        if dropped {
            let model = locust_core::teammate_tooltip::route_model_name(runtime, model);
            model_name = model_name.help(format!("OpenCode no longer offers {model}. Message {name} to switch."));
        }
        words = words.child(model_name);
        let mode = locust_core::mode_facts::mode_label(t["route"]["mode"].as_str());
        // shell.css:26243. CSS capitalizes each word, including the second half of "Read-Only".
        let mut fresh_word = true;
        let mode: String = mode.chars().map(|c| {
            let mapped = if fresh_word { c.to_ascii_uppercase() } else { c };
            fresh_word = c.is_ascii_whitespace() || c == '-';
            mapped
        }).collect();
        card = card.child(col().w_full().gap(l.t.px("space-1")).child(words)
            .child(row().self_start().mt(4.0).px(7.0).py(1.0).radius(crate::look::shape::PEOPLE_PANEL_TEAM_CARD_TEAM_MODE).fill(l.c("chip-bg"))
                .child(text(mode).key(format!("team-mode-{id}")).font(type_::COMMAND_NOTE).color(l.c("text-secondary")).wrap())));
    }
    if let Some((mission, question)) = waiting.iter().find_map(|item| match item {
        NeedsYouItem::Approval { mission_id, teammate_id: Some(owner), what, asking, command, .. } if owner == id =>
            waiting_line(Waiting::Approval { what, asking: *asking, command: *command }).map(|q| (mission_id.clone(), q)),
        NeedsYouItem::Decision { mission_id, teammate_id: Some(owner), what, .. } if owner == id =>
            waiting_line(Waiting::Decision { what }).map(|q| (mission_id.clone(), q)),
        _ => None,
    }) {
        card = card.child(team_waiting(l, id, question, mission, panel.answer_hover.as_deref() == Some(id)));
    }
    let stat = |label: &str, value: String, quiet: bool| {
        col().gap(l.t.px("space-1"))
            .child(text(label.to_owned()).font(type_::LABEL).color(l.c("text-muted")))
            .child(text(value).font(type_::ROSTER_STAT.features("'tnum' 1")).color(l.c(if quiet { "text-muted" } else { "text-primary" })).wrap_anywhere())
    };
    card = card.child(row().w_full().gaps(6.0, 28.0).flex_wrap()
        .child(stat("Runs", runs.to_string(), runs == 0).key(format!("team-runs-{id}")))
        .child(stat("Last run", last, last_at.is_none()).key(format!("team-last-run-{id}"))));
    let spent = roster_month_spend(s, id, owners);
    if let Some(error) = &panel.month_error {
        // Keep honest when the read fails, rather than telling the person there was no spend.
        card = card.child(text(format!("This month's spending could not be read: {error}")).font(type_::LABEL).color(p.red).w_full().wrap());
    } else if let Some(line) = locust_core::teammate_month::month_spend_line(spent.as_ref(),
        // The managed limit, not the raw team file's: a policy cap lowers it (a-person-cannot-lift-the-organizations-spend-limit).
        locust_core::people::managed_teammate(t, Some(&locust_core::org_policy::current()))["monthlyLimitUsd"].as_f64()) {
        // `.lc-rostercard__cost` (Screens.tsx:820-826): one wrapping row, label then amount on the text's baseline,
        // `gap: 2px 10px` (shell.css:16743-16753, its box taken off at 26020-26024); the label in the app's face, 12px
        // weight 600, secondary (25951-25976); the amount mono at 11.5px (16764-16770), amber at the limit, where the row
        // wears the amber tint (16775-16782); runs on a model of one's own a muted line of its own (16786-16789).
        let mut cost = row().key(format!("team-month-{id}")).w_full().flex_wrap().items_baseline().gaps(2.0, 10.0)
            .radius(l.t.px("radius-control"))
            .child(text(if line.reached { "Limit reached" } else { "This month" }).key(format!("team-month-label-{id}"))
                .font(type_::GROUP_LABEL).color(l.c("text-secondary")))
            .child(text(line.text).key(format!("team-month-amount-{id}")).font(type_::SIDEBAR_MONO_CAPTION)
                .color(l.c(if line.reached { "amber-text" } else { "text-primary" })).wrap_anywhere().shrink().min_w(0.0));
        if line.reached { cost = cost.fill(l.c("amber-tint")); }
        if let Some(unpriced) = line.unpriced {
            let mut words = text(unpriced).key(format!("team-month-unpriced-{id}")).font(type_::SIDEBAR_MONO_CAPTION)
                .color(l.c("text-muted")).w_full().wrap_anywhere();
            if let Some(note) = line.note { words = words.help(note); }
            cost = cost.child(words);
        }
        card = card.child(cost);
    }
    if !work.recent.is_empty() {
        let mut recent = col().w_full().gap(l.t.px("space-1")).pt(l.t.px("space-5"))
            .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
            // `.lc-rostercard__recentlabel` (shell.css:16918-16925, 26033-26048): its padding around the word, which keeps
            // the body's line-height.
            .child(row().px(l.t.px("space-4")).pb(l.t.px("space-2"))
                .child(text("Recent").key("team-recent-label").font(type_::ROSTER_RECENT_LABEL).color(l.c("text-secondary"))));
        for r in &work.recent {
            let m = r.mission;
            let phase = if s.live_turns.contains(&m.mission_id) || m.running { "running" }
                else if m.failed { "failed" } else if m.cancelled { "interrupted" } else { "completed" };
            let phase_view = crate::missions_screen::mission_phase_view(phase, m.integrity_issues);
            let tone = match crate::missions_screen::list_tone(phase_view) {
                "live" => "text-primary", // shell.css:19011–19013
                "red" => "red",
                "amber" => "amber",
                _ => "text-muted",
            };
            recent = recent.child(team_mission_button(l, r.title.clone(), team_age(s, &m.updated).unwrap_or_default(),
                tone, format!("team-recent-open-{}", m.mission_id), m.mission_id.clone(), Some(phase_view.label)));
        }
        card = card.child(recent);
    }
    card = card.children(crate::routines_panel::team_routines(s, id, p));
    // Electron layers a translucent state tint over the normal raised surface (shell.css:12140–12148).
    if matches!(section, Section::NeedsYou | Section::Finished) {
        col().w_full().min_w(0.0).radius(l.t.px("radius-card")).fill(l.c("bg-raised")).child(card)
    } else {
        card
    }
}

fn roster_month_spend(s: &State, id: &str, owners: &std::collections::HashMap<String, String>) -> Option<locust_core::spend::Spend> {
    if s.people_panel.month_error.is_some() || s.people_panel.month_turns.is_empty() { return None; }
    #[cfg(test)]
    let fixed = s.people_panel.roster_now.map(|t| t.to_rfc3339());
    #[cfg(not(test))]
    let fixed: Option<String> = None;
    let at = fixed.unwrap_or_else(|| chrono::Local::now().to_rfc3339());
    let month = locust_core::spend::month_of(&at)?;
    locust_core::teammate_month::spend_for_month(&s.people_panel.month_turns, &month, |mission| owners.get(mission).is_some_and(|owner| owner == id))
}

fn team_mission_button(l: &crate::look::controls::Look, words: String, tail: String, tone: &str, key: String, mission: String, phase: Option<&str>) -> El {
    // Screens.tsx:827–841; shell.css:15908–15934,16927–16936.
    let dot = el().size(6.0, 6.0).radius(crate::look::shape::PEOPLE_PANEL_TEAM_MISSION_BUTTON_DOT).fill(l.c(tone));
    let dot = match phase {
        // Screens.tsx:837: a bare `.lc-dot` span, saying nothing of its own; the row's title and age are what is read.
        Some(_) => dot.key(format!("team-recent-{mission}")).a11y_hidden(),
        None => dot.a11y_hidden(),
    };
    let age_key = format!("{key}-age");
    row().key(key).w_full().px(l.t.px("space-4")).py(5.0).gap(l.t.px("space-4")).center_y()
        .role("button").label(words.clone()).focusable(true).radius(l.t.px("radius-control")).hover(l.c("hover-surface"))
        .child(dot)
        .child(text(words).grow(1.0).min_w(0.0).truncate().font(type_::BODY).color(l.c("text-secondary")))
        .child(text(tail).key(age_key).font(type_::ROSTER_AGE).color(l.c("text-muted")))
        .on_press_tx(move |s: &mut State, tx: &mut Tx| open_team_mission(s, &mission, tx))
}

/// A card's Recent row or its waiting button opens that conversation (Screens.tsx:782,834), if it is still there.
fn open_team_mission(s: &mut State, mission: &str, tx: &mut Tx) {
    if !team_is_shown(s) || !(s.ledger_summaries.contains_key(mission) || s.recent.iter().any(|r| r.id == mission)
        || crate::rail::needs_you_items(s).iter().any(|item| matches!(item,
            locust_core::needs_you::NeedsYouItem::Approval { mission_id, .. }
            | locust_core::needs_you::NeedsYouItem::Decision { mission_id, .. } if mission_id == mission))) { return; }
    crate::pages::show(s, crate::pages::Page::Conversation);
    crate::peer_thread::open_mission_by_id(s, mission.to_owned(), tx);
}

/// `.lc-rostercard__waiting` (Screens.tsx:780-785): one button, the question over its Answer. The question takes two
/// lines at most, breaking anywhere, its whole words its hover (shell.css:16721-16728); Answer and its chevron are amber
/// (16730-16735) and underlined while the button is under the pointer (16737-16739). It opens the waiting
/// conversation, never the newest one.
fn team_waiting(l: &crate::look::controls::Look, id: &str, question: String, mission: String, hovered: bool) -> El {
    let hover = id.to_owned();
    let answer = "Answer";
    let underline = if hovered { vec![rune::Span::new(0, answer.len()).underline(l.c("amber-text"))] } else { Vec::new() };
    col().key(format!("team-wait-{id}")).w_full().gap(l.t.px("space-2")).items_start()
        .role("button").label(question.clone()).focusable(true).cursor(rune::Cursor::Pointer)
        .child(text(question.clone()).key(format!("team-wait-question-{id}")).font(type_::ROSTER_QUESTION)
            .color(l.c("text-secondary")).w_full().wrap_anywhere().max_lines(2).help(question))
        .child(row().key(format!("team-wait-answer-{id}")).gap(l.t.px("space-1")).center_y()
            .child(text(answer).key(format!("team-wait-answer-words-{id}")).font(type_::ROSTER_ANSWER).color(l.c("amber-text")).spans(underline))
            .child(crate::look::controls::glyph(l, &crate::look::icons::CHEVRON_RIGHT, 13.0, Some(l.c("amber-text")))))
        .on_hover_change(move |s: &mut State, on, _| {
            if on { s.people_panel.answer_hover = Some(hover.clone()); }
            else if s.people_panel.answer_hover.as_deref() == Some(hover.as_str()) { s.people_panel.answer_hover = None; }
        })
        .on_press_tx(move |s: &mut State, tx: &mut Tx| open_team_mission(s, &mission, tx))
}

fn team_new(l: &crate::look::controls::Look) -> El {
    // Screens.tsx:900–905; shell.css:12150–12183,16568–16569 (the last rule also sets this card’s gap).
    col().key("team-new").w_full().role("button").label("New teammate").focusable(true).items_start()
        .gap(14.0).padding(l.t.px("space-6")).radius(l.t.px("radius-card"))
        .border(1.0, l.c("border-hairline")).border_dash(4.0, 3.0).border_layout()
        .hover(l.c("hover-surface")).hover_border(l.c("hover-border"))
        .child(row().key("team-new-plus").size(32.0, 32.0).radius(crate::look::shape::PEOPLE_PANEL_TEAM_NEW_PLUS).fill(l.c("chip-bg")).center()
            .border(1.0, l.c("border-hairline")).child(text("+").font(type_::REPLY_HEADING_1).color(l.c("text-muted"))))
        .child(text("New teammate").key("team-new-name").font(type_::ROSTER_NAME).color(l.c("text-name")))
        .child(text("Name, role and avatar. Their conversations group under them.").font(type_::BODY).color(l.c("text-muted")).wrap())
        .on_press(|s: &mut State| { if team_is_shown(s) { s.people_panel.error.clear(); request_form(s, false, None); } })
}

/// The settings a paired browser changed, shown here too (App.tsx:1841 rereadSettings): the memory mode, and About you
/// unless the person is part-way through writing it.
pub(super) fn settings_changed_elsewhere(s: &mut State, settings: &Value) {
    let panel = &mut s.people_panel;
    show_saved_note(panel, settings["aboutYou"].as_str().unwrap_or(""));
    panel.memory_mode = settings["memoryMode"].as_str().unwrap_or(crate::workspace_settings::DEFAULT_MEMORY_MODE).to_owned();
    if panel.team.is_object() {
        panel.team["settings"] = settings.clone();
    }
}

/// A focus reading has only the fields that were not overtaken by a
/// direct local writer. Do not turn a missing field in that patch into
/// an answer for Memory or its editor (or a whole older team receipt).
pub(super) fn focus_settings_changed(s:&mut State,patch:&Value){
    let panel=&mut s.people_panel;
    let Some(fields)=patch.as_object().filter(|fields|!fields.is_empty()) else{return;};
    if let Some(note)=fields.get("aboutYou").and_then(Value::as_str){
        show_saved_note(panel,note);
    }
    if let Some(mode)=fields.get("memoryMode").and_then(Value::as_str){
        panel.memory_mode=mode.to_owned();
    }
    if panel.team.is_object(){
        if !panel.team["settings"].is_object(){panel.team["settings"]=json!({});}
        let settings=panel.team["settings"].as_object_mut().unwrap();
        if fields.iter().any(|(key,value)|settings.get(key)!=Some(value)){
            settings.extend(fields.clone());
            panel.team_revision=panel.team_revision.wrapping_add(1);
        }
    }
}

fn set_memory_mode(s: &mut State, mode: &str) {
    let result = s.data.clone().ok_or("No native data folder".to_owned()).and_then(|store| {
        crate::workspace_settings::write_settings(&store, &json!({"memoryMode": mode})).map(drop)
    });
    if result.is_ok(){crate::settings_panel::local_focus_choice(s,"memoryMode");}
    memory_done(s, result);
}

// Electron offers its callback even for an empty roster, so the menu can explain
// why no teammate can be asked yet. Offline and demo screens cannot send.
fn tidy_available(s: &State, kept_here: usize) -> bool {
    !s.demo && s.engine == Some(Kind::Native) && s.people_panel.memory_mode != "off" && kept_here >= 2
}

fn tidy_kept_here(s: &State) -> usize {
    let Some(workspace) = current_workspace_id(s) else { return 0 };
    s.people_panel.memories["memories"].as_array().into_iter().flatten()
        .filter(|m| m["status"] == "kept" && m["scope"] == "workspace" && m["workspaceId"] == workspace)
        .count()
}

pub(super) fn tidy_teammates(s: &State) -> impl Iterator<Item = &Teammate> {
    s.teammates.iter().filter(|t| !t.id.is_empty() && t.id != LEDGER_TARGET)
}

/// App.tsx tidyMemory: a new conversation as the chosen teammate. Use the same
/// start route as their composer. Tidy blocks are proposals, not edits.
pub(super) fn ask_to_tidy(s: &mut State, teammate_id: &str, tx: &mut Tx) {
    if !tidy_available(s, tidy_kept_here(s)) {
        return;
    }
    let Some(teammate) = tidy_teammates(s).find(|t| t.id == teammate_id).cloned() else { return };
    let as_teammate = super::review_action::start_as_for(s, &teammate);
    let model = (!as_teammate.route.model.is_empty() && as_teammate.route.model != "account-default")
        .then_some(as_teammate.route.model);
    let origin = native::Origin {
        // The memory reader keys proposals by the run folder. Tidy this card's folder.
        folder: s.home.folder_path.as_deref().map(std::path::PathBuf::from),
        mode: locust_core::approval::Mode::parse(&as_teammate.mode),
        runtime: Some(as_teammate.route.runtime),
        account: as_teammate.route.account.map(Some),
        ..Default::default()
    };
    let prompt = locust_core::memory_tidy::tidy_prompt();
    s.conversations.insert(teammate_id.to_owned(), Conversation::default());
    select_teammate(s, teammate_id, tx);
    s.own_turn = None;
    s.stop_when_named = None;
    s.flight = Some(Flight {
        teammate_id: teammate_id.to_owned(),
        conversation_id: None,
        header: Some(teammate.clone()),
        after_tip: None,
        // This prompt did not come from the composer. Do not restore it to a draft if refused.
        message: None,
    });
    set_status(s, teammate_id, "Sending…", StatusTone::Muted);
    let job = native::Send {
        teammate,
        conversation: None,
        prompt,
        model,
        effort: as_teammate.effort,
    };
    s.sending.request((job, origin), |(job, origin)| locust_core::engine_api::api().send(job, origin));
}

/// MemoryScreen.tsx (main 3f8b2e0b2), drawn as Electron draws it: the screen header band, then in its scrolling column
/// (`.lc-screen__scroll`, padding 14 24 22) the sections in Electron's order -- the notice, the error, Waiting for you,
/// About you, How memory is kept, This folder, Everywhere, Other folders, Recently forgotten, Remember something,
/// Forget -- each a box of its own (shell.css:26086-26120), each memory a card of its own (`.lc-memory`). The window
/// draws the two parts apart (the band stays as the sections scroll); this whole is the tests'.
#[cfg(test)]
fn memory_screen(s: &State, p: &Palette) -> El {
    let (header, sections) = memory_screen_parts(s, p);
    col().key("memory-screen").w_full().child(header).child(sections)
}

/// The Memory screen's header band and its scrolling column of sections, apart, so `view` can scroll the one under the
/// other.
fn memory_screen_parts(s: &State, p: &Palette) -> (El, El) {
    let panel = &s.people_panel;
    let l = crate::look::controls::Look::of(p);
    let ink = l.c("text-primary");
    // `.lc-screen__scroll:has(.lc-memoryform) > .lc-settings__section` (shell.css:26086-26094): a 680 column, 20 under
    // each, padded 14/16, radius 12, a 3.5% wash of the primary ink and a 0.5 ring of 7%.
    let card = |key: &str| {
        col()
            .key(key.to_owned())
            .w_full()
            .max_w(MEMORY_SECTION.0)
            .mb(MEMORY_SECTION.1)
            .py(MEMORY_SECTION.2)
            .px(MEMORY_SECTION.3)
            .radius(MEMORY_SECTION.4)
            .fill(ink.alpha(ink.a * 0.035))
            .border(0.5, ink.alpha(ink.a * 0.07))
    };
    // The heading 13/600, inheriting the body's leading, 4 above what follows (shell.css:24–30,26096–26100);
    // lede and notes 12.5/1.45 secondary (26102–26107).
    let heading = |words: String| {
        let size = type_::PEOPLE_DIALOG_BLOCK_TITLE_PX;
        text(words).font(rune::TextStyle { size, weight: 600.0, ..l.ty.body }.lh(size * type_::LEADING))
            .color(l.c("text-primary")).mb(4.0)
    };
    let small = rune::TextStyle { size: crate::look::type_::PEOPLE_DIALOG_BLOCK_NOTE_PX, weight: 400.0, line_height: 0.0, ..l.ty.body }.lh(crate::look::type_::PEOPLE_DIALOG_BLOCK_NOTE_PX * 1.45);
    // `.lc-settings__lede` (shell.css:12325-12331) keeps its 62ch measure inside the section.
    let lede = |words: &str| text(words.to_owned()).font(small).color(l.c("text-secondary")).w_full().max_w(LEDE_MEASURE_CH * rune::text::advance("0", small)).wrap().mb(l.t.px("space-4"));
    let note = |words: &str| text(words.to_owned()).font(small).color(l.c("text-secondary")).w_full().wrap();
    // A `span.lc-settings__note` in `.lc-memoryform__row` (shell.css:3889-3894): as wide as its words, wrapping only when
    // the row has no room, so the button after it follows it rather than the row's far end.
    let inline_note = |words: &str| text(words.to_owned()).font(small).color(l.c("text-secondary")).shrink().min_w(0.0).wrap();
    let memories: Vec<&Value> = panel.memories["memories"].as_array().into_iter().flatten().collect();
    let id_texts: Vec<(&str, &str)> = memories
        .iter()
        .filter(|m| m["status"] != "proposed")
        .filter_map(|m| Some((m["memoryId"].as_str()?, m["text"].as_str()?)))
        .collect();
    let workspace = current_workspace_id(s);
    let proposed: Vec<&Value> = memories.iter().filter(|m| m["status"] == "proposed").copied().collect();
    // MemoryScreen.tsx:120-123: kept ones, this folder's, everywhere, and other folders'.
    let is_kept = |m: &Value| m["status"] == "kept";
    let ours = |m: &Value| m["scope"] == "workspace" && workspace.as_deref().is_some_and(|w| m["workspaceId"] == w);
    let here: Vec<&Value> = memories.iter().copied().filter(|m| is_kept(m) && ours(m)).collect();
    let everywhere: Vec<&Value> = memories.iter().copied().filter(|m| is_kept(m) && m["scope"] == "global").collect();
    let elsewhere: Vec<&Value> = memories.iter().copied().filter(|m| is_kept(m) && m["scope"] == "workspace" && !ours(m)).collect();
    let kept = here.len() + everywhere.len() + elsewhere.len();
    let suggestions: Vec<&Value> = panel.team["settings"]["aboutYouSuggestions"].as_array().into_iter().flatten().collect();
    let about_you_waiting = suggestions.len();
    let waiting_count = proposed.len() + about_you_waiting;
    let mode = panel.memory_mode.as_str();
    // `.lc-screen__header` (shell.css:11529-11538): 60 high, the chrome, a hairline under it, 24 across, the title
    // (20/650, shell.css:26130-26135) and the meta (13, the interface face, muted, shell.css:25967-25972).
    let known_memories = panel.memories["memories"].is_array() || s.data.is_none();
    let header = row()
        .key("memory-header")
        .w_full()
        .h(60.0)
        .px(l.t.px("space-7"))
        .gap(l.t.px("space-5"))
        .center_y()
        .fill(l.c("bg-chrome"))
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
        .border_layout()
        .child(text("Memory").key("memory-title").font(crate::conversation_board::SCREEN_TITLE).color(l.c("text-primary")))
        .children(known_memories.then(||
            text(format!(
                "{}{}{}",
                if kept == 0 { "nothing remembered yet".to_owned() } else { format!("{kept} remembered") },
                if waiting_count > 0 { format!(" · {waiting_count} waiting for you") } else { String::new() },
                if mode == "off" { " · off" } else { "" }
            ))
            .key("memory-meta")
            .font(crate::conversation_board::SCREEN_META)
            .color(l.c("text-muted")),
        ));
    let mut out = col().key("memory-scroll").w_full().pt(14.0).px(l.t.px("space-7")).pb(22.0);
    if !known_memories {
        if !panel.error.is_empty() {
            out = out.child(text(panel.error.clone()).role("status").color(p.red).wrap());
        }
        return (header, out);
    }

    // What a teammate's reply just did to memory. One that points at something waiting goes once nothing does; one
    // about what already happened stays until dismissed (0.372: it stayed, pointing at a section that was gone).
    if let Some(notice) = panel.memory_notice.as_deref().filter(|n| !n.is_empty())
        && !(panel.memory_notice_waits && waiting_count == 0)
    {
        // `p.lc-settings__note.lc-memory__notice` (MemoryScreen.tsx:373-380): the scroll column's width, not a section's;
        // the description size (the Look's body) in secondary ink (shell.css:12872-12876), space-3 under it (3879-3881); Dismiss follows the
        // words after a space -- inside a paragraph the ghost button's `margin-left: auto` (11272-11273) pushes nothing.
        let notice_font = l.ty.body;
        out = out.child(
            row()
                .w_full()
                .mb(l.t.px("space-3"))
                .gap(rune::text::advance(" ", notice_font))
                .center_y()
                .key("memory-notice")
                .child(text(notice.to_owned()).key("memory-notice-words").font(notice_font).color(l.c("text-secondary")).shrink().min_w(0.0).wrap())
                .child(crate::look::controls::ghost_button(&l, "Dismiss").key("memory-notice-dismiss").on_press(|s: &mut State| {
                    s.people_panel.memory_notice = None;
                    s.people_panel.memory_notice_waits = false;
                })),
        );
    }

    // MemoryScreen.tsx:124–129,373–381: show a declined memory operation in the scrolling body,
    // after the dismissible notice and before Waiting for you. The box is absent without a refusal.
    if let Some(error) = panel.memory_error.as_ref() {
        out = out.child(text(error.clone()).key("memory-error").font(memory_was(&l))
            .color(l.c("red-text")).w_full().wrap());
    }

    // The complete held memory document determines each row, including
    // the targets of a proposed change. Hash it once per build. The view's
    // environment is included by Rune; the glass choice and the actual
    // date/unused label are also inputs. Live teammate faces and the active
    // editor keep their ordinary drawing path.
    use std::hash::{Hash, Hasher};
    let mut version = std::collections::hash_map::DefaultHasher::new();
    panel.memories.to_string().hash(&mut version);
    s.data.as_ref().map(|store| (store.root(), store.electron())).hash(&mut version);
    (p.dark, p.glass, l.ty.body, l.ty.control).hash(&mut version);
    let file_version = version.finish();
    let mut seen = std::collections::HashSet::new();
    let duplicates: std::collections::HashSet<&str> = panel.memories["memories"].as_array().into_iter().flatten()
        .filter_map(|m| m["memoryId"].as_str())
        .filter(|id| !seen.insert(*id)).collect();
    let row_of = |memory: &Value| {
        let Some(id) = memory["memoryId"].as_str().filter(|id| !id.is_empty()) else {
            return memory_row(s, memory, &id_texts, &l);
        };
        let writer = memory.get("updatedBy").filter(|v| v.is_object()).unwrap_or(&memory["by"]);
        if duplicates.contains(id) || writer["teammateId"].as_str().is_some() || panel.memory_editing.as_deref() == Some(id) {
            return memory_row(s, memory, &id_texts, &l);
        }
        let at = memory["updatedAt"].as_str().unwrap_or_else(|| memory["createdAt"].as_str().unwrap_or(""));
        let date = crate::memory_card::when_short(at);
        let unused = people::days_unused(memory, panel.memories["briefTrackingSince"].as_str(), chrono::Utc::now());
        rune::memo(format!("memory-{id}"), (file_version, date, unused, panel.changed_since.get(id)), || memory_row(s, memory, &id_texts, &l))
    };

    // What needs an answer, first (MemoryScreen.tsx:391-412): the About-you suggestions, then the proposals.
    if waiting_count > 0 {
        let mut waiting_card = card("memory-waiting").child(heading("Waiting for you".into()));
        if proposed.len() >= 2 {
            let proposed_ids: Vec<String> = proposed.iter().filter_map(|m| m["memoryId"].as_str().map(str::to_owned)).collect();
            waiting_card = waiting_card.child(
                memory_form_row(&l)
                    .child(note("Anything you keep can be put back.").grow(1.0).shrink())
                    .child(crate::look::controls::ghost_button(&l, &format!("Keep all {}", proposed.len())).key("memory-keep-all").on_press(move |s: &mut State| {
                        let result = match s.data.as_ref() {
                            None => Err("Native data folder could not be determined.".into()),
                            Some(store) => match crate::memory_card::keep_every(&proposed_ids, |id| people::change_memory(store, id, "keep", None).err()) {
                                Some(err) => Err(err),
                                None => Ok(()),
                            },
                        };
                        memory_done(s, result);
                    })),
            );
        }
        let mut list = memory_list(&l, "memory-waiting-list");
        for suggestion in &suggestions {
            list = list.child(suggestion_row(suggestion, &l));
        }
        for m in &proposed {
            list = list.child(row_of(m));
        }
        out = out.child(waiting_card.child(list));
    }

    // About you (MemoryScreen.tsx:584-646): the box four rows, the status line at the left, and a primary Save that is
    // off until something changed and reads Remove when the note is emptied.
    let saved = panel.team["settings"]["aboutYou"].as_str().unwrap_or("").to_owned();
    let draft = panel.note.text.clone();
    let changed = draft.trim() != saved.trim();
    let left = ABOUT_YOU_MAX as i64 - utf16_len(&draft) as i64;
    let status = match &panel.about_said {
        Some((said, _)) => said.clone(),
        None if left < 200 => format!("{left} characters left"),
        None => String::new(),
    };
    let refused = panel.about_said.as_ref().is_some_and(|(_, refused)| *refused);
    let save_words = if draft.trim().is_empty() && !saved.is_empty() { "Remove" } else { "Save" };
    out = out.child(
        card("memory-about")
            .child(heading("About you".into()))
            .child(lede("Every teammate reads this before each run, on every runtime — how you like to work, what to always or never do. Only you change it."))
            .child(
                col()
                    .w_full()
                    .gap(l.t.px("space-2"))
                    .child(
                        memory_textarea(&l, &panel.note)
                            .key("about-you")
                            .label("About you")
                            // MemoryScreen.tsx:624–629 supplies rows={4}; the later .lc-input:where(textarea)
                            // wins the equal-specificity min-height rule (shell.css:3898–3901,10838–10844).
                            .min_h(textarea_rows(4))
                            .placeholder("For example: I read diffs, not long explanations. Keep answers short. Ask before deleting anything.", l.c("text-muted"))
                            .on_edit(|s: &mut State| {
                                s.people_panel.about_said = None;
                                bounded(&mut s.people_panel.note, ABOUT_YOU_MAX)
                            }),
                    )
                    .child(
                        memory_form_row(&l)
                            .child(text(status).key("about-you-status").role("status").font(small).color(if refused { l.c("amber-text") } else { l.c("text-secondary") }).grow(1.0).shrink().wrap())
                            .child(
                                crate::look::controls::primary_button(&l, save_words, !changed).key("about-you-save").on_press(move |s: &mut State| {
                                    let text_now = s.people_panel.note.text.trim().to_owned();
                                    let result = s.data.as_ref().ok_or("No native data folder".into()).and_then(|store| people::settings(store, &text_now, None));
                                    s.people_panel.about_said = Some(match &result {
                                        Err(e) => (e.clone(), true),
                                        Ok(()) if text_now.is_empty() => ("Removed. Teammates are no longer given a note about you.".into(), false),
                                        Ok(()) => ("Saved. Every teammate reads this from their next run.".into(), false),
                                    });
                                    // AboutYouCard carries its own refusal under the textarea (MemoryScreen.tsx:608–641),
                                    // rather than setting the screen's error above Waiting for you.
                                    if result.is_ok() {
                                        crate::settings_panel::local_focus_choice(s,"aboutYou");
                                        done(s, result);
                                    }
                                }),
                            ),
                    ),
            ),
    );

    // How memory is kept (MemoryScreen.tsx:414-437): a segmented choice of three.
    let modes: Vec<(&str, &str)> = vec![("auto", crate::workspace_settings::MEMORY_KEEP), ("ask", crate::workspace_settings::MEMORY_ASK), ("off", crate::workspace_settings::MEMORY_OFF)];
    let chosen = if matches!(mode, "ask" | "off") { mode } else { "auto" };
    out = out.child(
        card("memory-mode")
            .child(heading("How memory is kept".into()))
            .child(lede("Every teammate in a folder reads what is remembered for that folder and everything marked everywhere. A teammate writes a memory by ending a reply with one; you can also write one below. Nothing here is uploaded: memory lives in Locust's own data on this machine."))
            .child(segmented(&l, "How a teammate's memory is treated", "memory-mode-choice", "memory-mode", &modes, chosen, |s: &mut State, value: &'static str| set_memory_mode(s, value)))
            .child(note(match mode {
                "ask" => "A memory a teammate writes, changes or forgets waits below until you answer it.",
                "off" => "Teammates are not told what is remembered and cannot write memory. What is kept stays here.",
                _ => "A memory a teammate writes is kept at once and said in the conversation; undo it here.",
            })),
    );

    let folder_name = s.home.folder_path.as_deref().and_then(|f| f.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next()).unwrap_or("no folder").to_owned();
    let mut here_card = card("memory-here").child(heading(format!("This folder · {folder_name}")));
    let kept_here = tidy_kept_here(s);
    if tidy_available(s, kept_here) {
        let nudge = if kept_here > locust_core::memory_tidy::TIDY_NUDGE_AT { format!("{kept_here} memories here. ") } else { String::new() };
        here_card = here_card.child(
            memory_form_row(&l)
                .child(note(&format!("{nudge}A teammate reads them and suggests merges and retirements; nothing changes until you keep it.")).grow(1.0).shrink())
                .child(
                    crate::look::controls::ghost_button(&l, "Tidy up…")
                        .key("memory-tidy")
                        .expanded(crate::context_menu::is_anchored_to(s, "memory-tidy"))
                        // Nothing drawn reads it, so a scroll runs no view for it.
                        .on_layout_tx(|s: &mut State, r, tx| {
                            s.people_panel.tidy_at = r;
                            tx.live_only();
                        })
                        .on_press(|s: &mut State| crate::context_menu::toggle_tidy_menu(s, "memory-tidy", s.people_panel.tidy_at)),
                ),
        );
    }
    here_card = if here.is_empty() {
        here_card.child(note("Nothing remembered for this folder yet."))
    } else {
        here_card.child(here.iter().fold(memory_list(&l, "memory-here-list"), |list, m| list.child(row_of(m))))
    };
    out = out.child(here_card);
    let everywhere_card = card("memory-everywhere").child(heading("Everywhere".into()));
    out = out.child(if everywhere.is_empty() {
        everywhere_card.child(note("Nothing remembered for every folder yet."))
    } else {
        everywhere_card.child(everywhere.iter().fold(memory_list(&l, "memory-everywhere-list"), |list, m| list.child(row_of(m))))
    });
    // Other folders (MemoryScreen.tsx:468-474): only when there are some.
    if !elsewhere.is_empty() {
        out = out.child(
            card("memory-elsewhere")
                .child(heading("Other folders".into()))
                .child(note("Remembered for folders Locust has been opened in. Teammates here do not read these."))
                .child(elsewhere.iter().fold(memory_list(&l, "memory-elsewhere-list"), |list, m| list.child(row_of(m)))),
        );
    }

    // Recently forgotten, newest first, with the way back (MemoryScreen.tsx:481-505).
    let forgotten: Vec<&Value> = panel.memories["forgotten"].as_array().into_iter().flatten().rev().collect();
    if !forgotten.is_empty() {
        let mut list = memory_list(&l, "memory-forgotten-list");
        for held in forgotten {
            let id = held["memory"]["memoryId"].as_str().unwrap_or("").to_owned();
            list = list.child(
                memory_card(&l, false)
                    .key(format!("memory-forgotten-{id}"))
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(l.t.px("space-1"))
                            .child(text(held["memory"]["text"].as_str().unwrap_or("").to_owned()).font(memory_text(&l)).color(l.c("text-muted")).w_full().wrap_anywhere())
                            .child(text(forgotten_meta(held)).font(MEMORY_META).color(l.c("text-muted")).w_full().wrap()),
                    )
                    .child(crate::look::controls::ghost_button(&l, "Restore").key(format!("memory-restore-{id}")).on_press(move |s: &mut State| action(s, &id, "restore"))),
            );
        }
        out = out.child(card("memory-forgotten").child(heading("Recently forgotten".into())).child(note("Kept for 7 days, then gone for good. Teammates do not read these.")).child(list));
    }

    // Remember something (MemoryScreen.tsx:507-538): two rows, the count from 240, where it applies, and Remember.
    let draft_len = utf16_len(&panel.memory.text);
    let mut form = col().key("memory-form").w_full().gap(l.t.px("space-2")).child(
        memory_textarea(&l, &panel.memory)
            .label("What to remember")
            .key("memory-text")
            .min_h(textarea_rows(2))
            .placeholder("One sentence, specific enough to act on", l.c("text-muted"))
            .on_edit(|s: &mut State| bounded(&mut s.people_panel.memory, MEMORY_MAX)),
    );
    if let Some(count) = length_left(draft_len, &l) {
        form = form.child(count);
    }
    let scope = if panel.memory_everywhere { "global" } else { "workspace" };
    form = form.child(
        memory_form_row(&l)
            .child(segmented(&l, "Where it applies", "memory-scope", "memory-scope", &[("workspace", "This folder"), ("global", "Everywhere")], scope, |s: &mut State, value: &'static str| {
                s.people_panel.memory_everywhere = value == "global";
            }))
            // `.lc-primarybutton` has no `margin-left: auto` (shell.css:11317-11328; only About you's row gives it one,
            // 3903-3905): Remember follows the choice of where it applies.
            .child(crate::look::controls::primary_button(&l, "Remember", panel.memory.text.trim().is_empty()).key("memory-remember").on_press(move |s: &mut State| {
                let words = s.people_panel.memory.text.trim().to_owned();
                if words.is_empty() {
                    return;
                }
                let global = s.people_panel.memory_everywhere;
                let workspace = current_workspace_id(s);
                let name = s.home.folder_path.as_deref().and_then(|f| std::path::Path::new(f).file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let result = s.data.as_ref().ok_or("No native data folder".into()).and_then(|store| match (global, workspace) {
                    (false, None) => Err("Open a folder first: a memory for this folder needs one.".into()),
                    (false, Some(ws)) => people::add_memory_in(store, &words, None, "workspace", &ws, &name, json!({"name":"you"}), "kept", None).map(|_| ()),
                    (true, Some(ws)) => people::add_memory_in(store, &words, None, "global", &ws, &name, json!({"name":"you"}), "kept", None).map(|_| ()),
                    (true, None) => people::add_memory(store, &words, None, "global", "native", json!({"name":"you"}), "kept"),
                });
                if result.is_ok() {
                    s.people_panel.memory = TextEdit::default();
                }
                memory_done(s, result);
            })),
    );
    out = out.child(card("memory-remember-section").child(heading("Remember something".into())).child(form));

    // Forget: everything for this folder, or everything. Held in Recently forgotten, so the confirm says so (A1.8).
    if kept + proposed.len() > 0 {
        let folder = current_workspace_id(s);
        let folder_name = s.home.folder_path.as_deref().and_then(|f| std::path::Path::new(f).file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut forget_card = card("memory-forget").child(heading("Forget".into()));
        match panel.confirming_clear {
            None => {
                let mut buttons = memory_form_row(&l);
                if folder.is_some() {
                    buttons = buttons.child(crate::look::controls::ghost_button(&l, "Forget everything for this folder").key("memory-forget-folder").on_press(|s: &mut State| s.people_panel.confirming_clear = Some("workspace")));
                }
                forget_card = forget_card.child(buttons.child(crate::look::controls::ghost_button(&l, "Forget everything").key("memory-forget-all").on_press(|s: &mut State| s.people_panel.confirming_clear = Some("all"))));
            }
            Some(scope) => {
                let what = if scope == "all" { "Every memory, every folder, forgotten. ".to_owned() } else { format!("Everything remembered for {folder_name}, forgotten. ") };
                forget_card = forget_card.child(
                    memory_form_row(&l)
                        // MemoryScreen.tsx:555-575: the words, Yes, forget after them, and Cancel's `margin-left: auto`
                        // (shell.css:11272-11273; this row is not `--start`) taking it to the row's end.
                        .child(inline_note(&format!("{what}You can restore them from Recently forgotten for 7 days.")).key("memory-forget-confirm"))
                        .child(crate::look::controls::button(&l, "Yes, forget", crate::look::controls::Tone::Active, false).key("memory-forget-yes").on_press(move |s: &mut State| {
                            s.people_panel.confirming_clear = None;
                            let folder = if scope == "all" { None } else { current_workspace_id(s) };
                            if scope != "all" && folder.is_none() {
                                return;
                            }
                            let result = s.data.as_ref().ok_or("No native data folder".into()).and_then(|store| people::clear_memories(store, folder.as_deref()).map(|_| ()));
                            memory_done(s, result);
                        }))
                        .child(el().grow(1.0))
                        .child(crate::look::controls::ghost_button(&l, "Cancel").key("memory-forget-cancel").on_press(|s: &mut State| s.people_panel.confirming_clear = None)),
                );
            }
        }
        out = out.child(forget_card);
    }
    (header, out)
}


/// The memory section's box: (max width, gap under, padding down, padding across, radius), shell.css:26086-26094.
const MEMORY_SECTION: (f32, f32, f32, f32, f32) = (680.0, 20.0, 14.0, 16.0, crate::look::shape::MEMORY_SECTION_CARD);
/// `.lc-memory__meta` as the later rule draws it (shell.css:26111–26116): the interface face at 12,
/// inheriting the body's unitless leading (shell.css:24–30).
const MEMORY_META: rune::TextStyle = rune::TextStyle { size: type_::PEOPLE_MEMORY_META_PX, weight: 400.0, ..type_::BODY }
    .lh(type_::PEOPLE_MEMORY_META_PX * type_::LEADING);
/// `MAX_ABOUT_YOU` (shared/about-you.ts:17): the store keeps no more, so the box takes no more.
const ABOUT_YOU_MAX: usize = locust_core::about_you::MAX_NOTE;
/// A memory box's `maxLength={300}` (MemoryScreen.tsx:199, 515).
const MEMORY_MAX: usize = 300;
/// `.lc-settings__lede`'s `max-width: 62ch` (shell.css:12327).
const LEDE_MEASURE_CH: f32 = 62.0;

/// A string's `.length` as the renderer counts it: UTF-16 units.
fn utf16_len(words: &str) -> usize {
    words.encode_utf16().count()
}

/// Bound a teammate input in UTF-16, as the HTML maxLength is measured. Chromium makes
/// the selected range available for a replacement (NewTeammateDialog.tsx:792–797,984–991).
fn use_max_length(edit: &mut TextEdit, limit: usize) -> &mut TextEdit {
    *edit = std::mem::take(edit).max_utf16(limit);
    edit
}

/// A textarea's `maxLength`: Chromium bounds each insert by the room left (`TextEdit::html_input_max_length`). The limit
/// rides on the box being edited, so a box filled or reset elsewhere takes it at its next keystroke.
fn bounded(edit: &mut TextEdit, limit: usize) -> &mut TextEdit {
    *edit = std::mem::take(edit).html_input_max_length(limit);
    edit
}
/// `BOT_SIZE.memoryAuthor` (botSizes.ts:47).
const MEMORY_AUTHOR: f32 = 18.0;

/// `.lc-memory__text`: no size of its own, so the screen's body (`--lc-text-body`, shell.css:28).
fn memory_text(l: &crate::look::controls::Look) -> rune::TextStyle {
    let size = l.t.px("text-body");
    rune::TextStyle { size, weight: 400.0, ..l.ty.body }.lh(size * type_::LEADING)
}

/// `.lc-memory__was` (shell.css:3739-3743): the description size with inherited leading.
fn memory_was(l: &crate::look::controls::Look) -> rune::TextStyle {
    let size = l.t.px("text-description");
    rune::TextStyle { size, weight: 400.0, ..l.ty.body }.lh(size * type_::LEADING)
}

/// `.lc-input:where(textarea)` (shell.css:10821-10844): 7 down and 11 across, 18 a line, the control size, radius-button,
/// the card edge on the raised ground.
fn memory_textarea(l: &crate::look::controls::Look, edit: &TextEdit) -> El {
    text_input(edit, rune::TextStyle { size: l.t.px("text-control"), weight: 400.0, line_height: 0.0, ..l.ty.body }.lh(18.0))
        .w_full()
        .py(7.0)
        .px(11.0)
        .radius(l.t.px("radius-button"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c("border-card"))
        // .lc-input:focus-visible (shell.css:10846–10860): a one-point inset edge and a three-point outer glow.
        .focus_within_ring(1.0, -1.0, l.c("focus-edge"))
        .focus_within_glow(3.0, l.c("focus-glow"))
        .color(l.c("text-primary"))
}

/// A textarea's height at `rows` (`rows` lines of 18, 7 above and below, the 1px edge).
fn textarea_rows(rows: u8) -> f32 {
    f32::from(rows) * 18.0 + 2.0 * 7.0 + 2.0
}

/// `.lc-memorylist` (shell.css:3688-3692): a column, space-2 apart.
fn memory_list(l: &crate::look::controls::Look, key: &str) -> El {
    col().key(key.to_owned()).w_full().gap(l.t.px("space-2"))
}

/// `.lc-memoryform__row` (shell.css:3889-3894): wraps, centred, space-2 apart.
fn memory_form_row(l: &crate::look::controls::Look) -> El {
    row().w_full().flex_wrap().center_y().gap(l.t.px("space-2"))
}

/// `.lc-memory.is-proposed` (shell.css:3709-3711): a suggestion's edge is dashed.
fn memory_edge_dashed(memory: &Value) -> bool {
    memory["status"] == "proposed"
}

/// `.lc-memory.is-off .lc-memory__text` (shell.css:3704-3707): a switched-off memory's words are struck through.
fn memory_struck(memory: &Value) -> bool {
    memory["enabled"] == false
}

/// `.lc-memory` (shell.css:3694-3702): a card -- the card edge, radius-card, raised, padded space-3, space-3 between
/// its parts -- with a dashed edge for a suggestion. (CSS draws `dashed` at the browser's own dash; Rune needs one: 3
/// on, 3 off, as a 1px dashed edge is drawn.)
fn memory_card(l: &crate::look::controls::Look, dashed: bool) -> El {
    let card = row()
        .w_full()
        .items_start()
        .gap(l.t.px("space-3"))
        .padding(l.t.px("space-3"))
        .radius(l.t.px("radius-card"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c("border-card"))
        .border_layout();
    if dashed { card.border_dash(3.0, 3.0) } else { card }
}

/// `LengthLeft` (MemoryScreen.tsx:653-661, `.lc-memorycount` shell.css:22378-22389): said from 240, 4 under the box,
/// at the right, mono at the label size, amber when full.
fn length_left(length: usize, l: &crate::look::controls::Look) -> Option<El> {
    if length < 240 {
        return None;
    }
    let (words, ink) = if length >= 300 { ("300 of 300: a memory is one or two sentences".to_owned(), l.c("amber")) } else { (format!("{length} of 300"), l.c("text-muted")) };
    Some(row().w_full().mt(4.0).justify_end().child(text(words).key("memory-count").font(rune::TextStyle { size: l.t.px("text-mono-label"), weight: 400.0, line_height: 0.0, ..l.ty.mono }).color(ink)))
}

/// `.lc-segmented` (shell.css:3608-3645): a track padded 2, radius 9, inset with a hairline; its segments 24 high, radius 7,
/// space-5 across, muted 500, the chosen one primary on the thumb with its shadow.
fn segmented(l: &crate::look::controls::Look, name: &str, track_key: &str, key: &str, choices: &[(&'static str, &'static str)], chosen: &str, pick: fn(&mut State, &'static str)) -> El {
    let mut track = row()
        .key(track_key.to_owned())
        // shell.css:3608–3615: the inline-flex track hugs its choices instead of filling the card.
        .self_start()
        .role("radiogroup")
        .label(name.to_owned())
        .gap(2.0)
        .padding(2.0)
        .radius(crate::look::shape::SEGMENTED_CONTROL_TRACK)
        .fill(l.c("segment-track"))
        .box_shadow(rune::Shadow { spread: 1.0, inset: true, color: l.c("border-hairline"), ..rune::Shadow::default() })
        .center_y();
    for &(value, label) in choices {
        let on = value == chosen;
        let mut segment = row()
            .key(format!("{key}-{value}"))
            .role("radio")
            .label(label.to_owned())
            .checked(on)
            .focusable(true)
            .min_w(34.0)
            .h(24.0)
            .px(l.t.px("space-5"))
            .center()
            .radius(crate::look::shape::SEGMENTED_CONTROL_CHOICE)
            .child(text(label.to_owned()).font(rune::TextStyle { size: l.t.px("text-description"), weight: 500.0, line_height: 0.0, ..l.ty.body }).color(if on { l.c("text-primary") } else { l.c("text-muted") }));
        segment = if on { l.t.shadows("segment-thumb-shadow").into_iter().fold(segment.fill(l.c("segment-thumb")), El::box_shadow) } else { segment.hover(l.c("hover-surface")) };
        // M1 and M2: the segments' shared fade and press (look::press, as settings_components::segmented_choice).
        segment = crate::look::press::hover_fade(segment, crate::look::press::Fade::SEGMENT);
        segment = crate::look::press::pressed_scale(segment, crate::look::motion::SEGMENT_PRESS_SCALE);
        track = track.child(segment.on_press(move |s: &mut State| pick(s, value)));
    }
    track
}

/// `.lc-memory__suggested` (shell.css:3847-3854): the spark, 14, in a 32 slot, 3 down, where a kept memory's switch is.
fn memory_mark(l: &crate::look::controls::Look) -> El {
    row().w(32.0).mt(3.0).justify_center().a11y_hidden().child(crate::look::controls::glyph(l, &crate::look::icons::SPARK, 14.0, Some(l.c("text-muted"))))
}

/// A memory's words, `lead` (what a suggestion asks, `.lc-memory__change`, muted) before them when there is one.
fn memory_words(l: &crate::look::controls::Look, key: String, lead: Option<(String, &str)>, words: &str, ink: rune::Color, struck: bool) -> El {
    let mut body = text(words.to_owned()).key(key).font(memory_text(l)).color(ink).shrink().min_w(0.0).wrap_anywhere();
    if struck {
        body = body.strike(0, words.len(), None);
    }
    match lead {
        None => body.w_full(),
        Some((lead_key, lead)) => row().w_full().flex_wrap().child(text(lead.to_owned()).key(lead_key).font(memory_text(l)).color(l.c("text-muted"))).child(body),
    }
}

/// A teammate's suggestion for About you, in Waiting for you (MemoryScreen.tsx:333-358).
fn suggestion_row(suggestion: &Value, l: &crate::look::controls::Look) -> El {
    let id = suggestion["id"].clone();
    let key = id.as_str().unwrap_or("").to_owned();
    let when = crate::memory_card::when_short(suggestion["at"].as_str().unwrap_or(""));
    let by = suggestion["by"].as_str().map(str::to_owned).or_else(|| suggestion["by"]["name"].as_str().map(str::to_owned)).unwrap_or_default();
    let answer = |add: bool| {
        let id = id.clone();
        move |s: &mut State| {
            let all = s.people_panel.team["settings"]["aboutYouSuggestions"].as_array().cloned().unwrap_or_default();
            // MemoryScreen.tsx:400–403: once answered, this suggestion is no longer in the list.
            let Some(line) = all.iter().find(|r| r["id"] == id).and_then(|r| r["text"].as_str()) else { return };
            let line = line.to_owned();
            let result = s.data.as_ref().ok_or("No native data folder".into()).and_then(|store| people::answer_about_you(store, id.as_str().unwrap_or(""), add));
            if result.is_ok(){
                // A note half written in the box gets the line too: saving it later must not take the line out again.
                if add && note_is_a_draft(&s.people_panel) {
                    s.people_panel.note = field(&locust_core::about_you::with_suggestion(&s.people_panel.note.text, &line));
                }
                crate::settings_panel::local_focus_choice(s,"aboutYou");
                crate::settings_panel::local_focus_choice(s,"aboutYouSuggestions");
            }
            memory_done(s, result);
        }
    };
    memory_card(l, true)
        .key(format!("memory-suggestion-{key}"))
        .child(memory_mark(l))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(l.t.px("space-1"))
                .mt((32.0 - memory_text(l).line_px())/2.0)
                .child(memory_words(l, format!("memory-suggestion-text-{key}"), Some((format!("memory-suggestion-lead-{key}"), "Suggested for About you: ")), suggestion["text"].as_str().unwrap_or(""), l.c("text-primary"), false))
                .child(text(format!("{by} · {when}")).font(MEMORY_META).color(l.c("text-muted")).w_full().wrap()),
        )
        .child(
            row()
                .gap(l.t.px("space-2")).center_y()
                .child(crate::look::controls::button(l, "Add to About you", crate::look::controls::Tone::Active, false).h(32.0).key(format!("memory-suggestion-add-{key}")).on_press(answer(true)))
                .child(crate::look::controls::ghost_button(l, "Dismiss").key(format!("memory-suggestion-dismiss-{key}")).on_press(answer(false))),
        )
}

#[cfg(test)]
thread_local! { static MEMORY_ROW_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// One memory as MemoryScreen's `row` draws it (MemoryScreen.tsx:165-326): the switch (or a suggestion's mark), the body
/// -- the words, edited in place, the lines under them, the meta with the writer's face and the conversation -- and the
/// answers at the row's right.
fn memory_row(s: &State, memory: &Value, id_texts: &[(&str, &str)], l: &crate::look::controls::Look) -> El {
    #[cfg(test)]
    MEMORY_ROW_BUILDS.with(|n| n.set(n.get() + 1));
    let panel = &s.people_panel;
    let id = memory["memoryId"].as_str().unwrap_or("").to_owned();
    let body_text = memory["text"].as_str().unwrap_or("").to_owned();
    let is_proposed = memory["status"] == "proposed";
    let enabled = memory["enabled"] != false;
    let editing = panel.memory_editing.as_deref() == Some(id.as_str());
    let muted = l.c("text-muted");
    let ink = if enabled { l.c("text-primary") } else { muted };
    let struck = memory_struck(memory);
    let lead = if is_proposed {
        memory_mark(l).key(format!("memory-suggested-{id}"))
    } else {
        let id_toggle = id.clone();
        // `.lc-memory__switch` (shell.css:3820-3833): 32 by 18, 1 down.
        crate::look::controls::switch(l, enabled, if enabled { "Switch this memory off" } else { "Switch this memory on" }, false)
            .key(format!("memory-switch-{id}"))
            .help(if enabled { "On: teammates read this" } else { "Off: kept, but not read" })
            .mt(1.0)
            .on_press(move |s: &mut State| action(s, &id_toggle, "toggle"))
    };
    let was = |words: String| text(words).font(memory_was(l)).color(muted).w_full().wrap();
    let words_key = format!("memory-words-{id}");
    let change_key = format!("memory-change-{id}");
    let mut body = col().key(format!("memory-body-{id}")).grow(1.0).shrink().min_w(0.0).gap(l.t.px("space-1"));
    if editing {
        let id_for_key = id.clone();
        let id_for_grip = id.clone();
        body = body.child(rune::resize_textarea_vertical(
            memory_textarea(l, &panel.memory_edit)
                .key(format!("memory-edit-{id}"))
                .label("Memory text")
                .on_edit(|s: &mut State| bounded(&mut s.people_panel.memory_edit, MEMORY_MAX))
                .on_input_key(move |s: &mut State, event: &KeyEvent, _: &mut Tx| match event.key {
                    Key::Escape => {
                        cancel_memory_edit(s, &id_for_key);
                        true
                    }
                    Key::Enter if !event.mods.shift => {
                        save_memory_edit(s, &id_for_key);
                        true
                    }
                    _ => false,
                }),
            &panel.memory_edit,
            rune::VerticalTextarea {
                // MemoryScreen.tsx:193–201 and shell.css:3776–3779,10838–10844.
                initial_height: textarea_rows(2),
                min_height: 34.0,
                handle_key: format!("memory-resize-{id}"),
            },
            move |s: &mut State| (s.people_panel.memory_editing.as_deref() == Some(id_for_grip.as_str()))
                .then_some(&mut s.people_panel.memory_edit),
        ));
        if let Some(count) = length_left(utf16_len(&panel.memory_edit.text), l) {
            body = body.child(count);
        }
    } else if let Some(merges) = memory["merges"].as_array() {
        body = body.child(memory_words(l, words_key, Some((change_key, "Wants to merge these into one: ")), &body_text, ink, struck));
        for mid in merges {
            let old = mid.as_str().and_then(|target| id_texts.iter().find(|(k, _)| *k == target).map(|(_, t)| *t)).unwrap_or("no longer kept");
            body = body.child(was(format!("Now: {old}")));
        }
    } else if memory["forgets"].as_str().is_some() {
        body = body.child(memory_words(l, words_key, Some((change_key, "Wants to forget this: ")), &body_text, ink, struck));
        if let Some(reason) = memory["reason"].as_str() {
            body = body.child(was(format!("Why: {}", locust_core::memory_tidy::readable_reason(reason, id_texts))));
        }
    } else if let Some(replaces) = memory["replaces"].as_str() {
        let old = id_texts.iter().find(|(k, _)| *k == replaces).map(|(_, t)| *t).unwrap_or("no longer kept");
        body = body.child(memory_words(l, words_key, Some((change_key, "Wants to change this to: ")), &body_text, ink, struck)).child(was(format!("Now: {old}")));
    } else {
        body = body.child(memory_words(l, words_key, None, &body_text, ink, struck));
    }
    if !is_proposed && !editing {
        let tracking = panel.memories["briefTrackingSince"].as_str();
        if let Some(days) = people::days_unused(memory, tracking, chrono::Utc::now()) {
            body = body.child(was(format!("No teammate has been given this in {days} days.")).key(format!("memory-unused-{id}")));
        }
    }
    if !editing && let Some(files) = panel.changed_since.get(&id).filter(|f| !f.is_empty()) {
        body = body.child(was(format!("May be out of date: {}.", locust_core::memory_file::out_of_date(files))).key(format!("memory-stale-{id}")).color(l.c("amber-text")));
    }
    if !editing
        && let Some(previous) = memory["previousText"].as_str()
        && previous != body_text
    {
        let id_back = id.clone();
        let prev_owned = previous.to_owned();
        body = body.child(
            row()
                .w_full()
                .gap(4.0)
                .center_y()
                .flex_wrap()
                .child(text(format!("Was: {previous}")).font(memory_was(l)).color(muted).shrink().min_w(0.0).wrap())
                .child(link_words(l, format!("memory-put-back-{id}"), "Put it back", memory_was(l)).on_press(move |s: &mut State| {
                    let result = s.data.as_ref().ok_or("No native data folder".into()).and_then(|store| people::change_memory(store, &id_back, "edit", Some(&prev_owned)));
                    memory_done(s, result);
                })),
        );
    }
    body = body.child(memory_meta(s, memory, &id, l));
    // `.lc-memory__actions` (shell.css:3770-3774): at the row's right, space-1 apart; the yes is `lc-button is-active`,
    // the rest `lc-ghostbutton` (MemoryScreen.tsx:295-325).
    let mut actions = row().key(format!("memory-actions-{id}"))
        .gap(l.t.px(if is_proposed {"space-2"}else{"space-1"}));
    if is_proposed { actions=actions.center_y(); }
    if is_proposed {
        let (keep_label, drop_label) = if memory.get("merges").is_some_and(|v| !v.is_null()) {
            ("Merge them", "Keep them apart")
        } else if memory.get("forgets").is_some_and(|v| !v.is_null()) {
            ("Forget it", "Keep it")
        } else if memory.get("replaces").is_some_and(|v| !v.is_null()) {
            ("Keep the change", "Keep the old one")
        } else {
            ("Keep", "Forget")
        };
        let (id_keep, id_drop) = (id.clone(), id.clone());
        actions = actions
            .child(crate::look::controls::button(l, keep_label, crate::look::controls::Tone::Active, false).h(32.0).key(format!("memory-keep-{id}")).on_press(move |s: &mut State| action(s, &id_keep, "keep")))
            .child(crate::look::controls::ghost_button(l, drop_label).key(format!("memory-drop-{id}")).on_press(move |s: &mut State| action(s, &id_drop, "remove")));
    } else if editing {
        let empty = panel.memory_edit.text.trim().is_empty();
        let (id_save, id_cancel) = (id.clone(), id.clone());
        actions = actions
            .child(crate::look::controls::button(l, "Save", crate::look::controls::Tone::Active, empty).key(format!("memory-save-{id}")).on_press(move |s: &mut State| save_memory_edit(s, &id_save)))
            .child(crate::look::controls::ghost_button(l, "Cancel").key(format!("memory-cancel-{id}")).on_press(move |s: &mut State| cancel_memory_edit(s, &id_cancel)));
    } else {
        let (id_edit, id_remove, words_now) = (id.clone(), id.clone(), body_text.clone());
        actions = actions
            .child(crate::look::controls::ghost_button(l, "Edit").key(format!("memory-edit-button-{id}")).on_press(move |s: &mut State| {
                s.people_panel.memory_edit = field(&words_now);
                s.people_panel.memory_edit.begin_textarea_resize();
                s.people_panel.memory_editing = Some(id_edit.clone());
            }))
            .child(crate::look::controls::ghost_button(l, "Remove").key(format!("memory-remove-{id}")).on_press(move |s: &mut State| action(s, &id_remove, "remove")));
    }
    // Electron aligns the row at the top (shell.css:3694–3698) and
    // gives actions 2px apart (:3770–3774). Job232 corrects its optical
    // mismatch: the first written line aligns to the 32px action seat.
    let body=if is_proposed {body.mt((32.0-memory_text(l).line_px())/2.0)} else {body};
    memory_card(l, memory_edge_dashed(memory)).key(format!("memory-{id}")).child(lead).child(body).child(actions)
}

/// `.lc-linkbutton` (shell.css:4029): words in lime, underlined, pressed like a button.
fn link_words(l: &crate::look::controls::Look, key: String, words: &str, font: rune::TextStyle) -> El {
    text(words.to_owned()).key(key).font(font).color(l.c("lime")).spans(vec![rune::Span::new(0, words.len()).underline(l.c("lime"))]).role("button").label(words.to_owned()).focusable(true)
}

/// A memory's meta (MemoryScreen.tsx:273-292): the writer -- with a teammate's face before the name -- where it
/// applies, when it last changed, and the conversation it came from.
fn memory_meta(s: &State, memory: &Value, id: &str, l: &crate::look::controls::Look) -> El {
    let muted = l.c("text-muted");
    let writer = memory.get("updatedBy").filter(|v| v.is_object()).unwrap_or(&memory["by"]);
    let author = writer["teammateId"].as_str().and_then(|tid| s.teammates.iter().find(|t| t.id == tid));
    let name = author.map(|t| t.name.clone()).or_else(|| writer["name"].as_str().map(str::to_owned)).unwrap_or_default();
    let ws_name = memory["workspaceName"].as_str().unwrap_or("");
    let scope_part = if memory["scope"] == "global" {
        if ws_name.is_empty() { "everywhere".to_owned() } else { format!("everywhere, from {ws_name}") }
    } else {
        ws_name.to_owned()
    };
    let when_part = match memory["updatedAt"].as_str() {
        Some(at) => {
            let short = crate::memory_card::when_short(at);
            if short.is_empty() { String::new() } else { format!("changed {short}") }
        }
        None => crate::memory_card::when_short(memory["createdAt"].as_str().unwrap_or("")),
    };
    let said: Vec<String> = [name, scope_part, when_part].into_iter().filter(|part| !part.is_empty()).collect();
    // `.lc-memory__meta` (3751-3762, 26111-26116): wraps, centred, 2 apart; `.lc-memory__author` (3764-3768).
    let mut meta = row().key(format!("memory-meta-{id}")).w_full().flex_wrap().center_y().gap(2.0);
    let line = text(said.join(" · ")).font(MEMORY_META).color(muted).shrink().min_w(0.0).wrap();
    meta = match author {
        Some(mate) => meta.child(
            row()
                .gap(l.t.px("space-1"))
                .center_y()
                .shrink()
                .min_w(0.0)
                .child(crate::look::faces::worn_face(s, &format!("memory-{id}"), &mate.id, &mate.name, s.looks.get(&mate.id), MEMORY_AUTHOR, l).key(format!("memory-author-{id}")))
                .child(line),
        ),
        None => meta.child(line),
    };
    if let Some(mission) = memory["missionId"].as_str() {
        let mission = mission.to_owned();
        meta = meta.child(text(" · ").font(MEMORY_META).color(muted)).child(link_words(l, format!("memory-open-{id}"), "Open the conversation", MEMORY_META).on_press_tx(move |s: &mut State, tx: &mut Tx| {
            crate::peer_thread::open_mission_by_id(s, mission.clone(), tx);
        }));
    }
    meta
}

/// Cancel only the editor the originating control was drawn for (MemoryScreen.tsx:201–210,306–314).
fn cancel_memory_edit(s: &mut State, id: &str) {
    if s.people_panel.memory_editing.as_deref() == Some(id) {
        s.people_panel.memory_editing = None;
    }
}

/// Save of a memory edited in its row (MemoryScreen.tsx:146–152): its new words, kept, not a proposal.
fn save_memory_edit(s: &mut State, id: &str) {
    if s.people_panel.memory_editing.as_deref() != Some(id) {
        return;
    }
    let words = s.people_panel.memory_edit.text.clone();
    if words.trim().is_empty() {
        return;
    }
    let result = s.data.as_ref().ok_or("No native data folder".into()).and_then(|store| people::change_memory(store, id, "edit", Some(&words)));
    if result.is_ok() {
        s.people_panel.memory_editing = None;
    }
    memory_done(s, result);
}

/// MemoryScreen's line under a forgotten memory: who forgot it, the day, and where it applied.
fn forgotten_meta(held: &Value) -> String {
    let by = held["forgottenBy"]["name"].as_str().unwrap_or("you");
    let day = held["forgottenAt"]
        .as_str()
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .map(|at| format!(" · {}", at.with_timezone(&chrono::Local).format("%b %-d")))
        .unwrap_or_default();
    let place = if held["memory"]["scope"] == "global" { "everywhere".to_owned() } else { held["memory"]["workspaceName"].as_str().unwrap_or("").to_owned() };
    format!("forgotten by {by}{day}{}", if place.is_empty() { String::new() } else { format!(" · {place}") })
}

fn current_workspace_id(s: &State) -> Option<String> {
    s.home
        .folder_path
        .as_deref()
        .map(std::path::Path::new)
        .map(people::workspace_id)
}

/// Share your team (`TeamCard.tsx`): a dialog over the window that holds the keyboard (`useModal(box, onClose)`), drawn by
/// `view` above everything else as the other dialogs are.
pub(super) fn share_card_dialog(s: &State, p: &Palette) -> El {
    // A column that gives way in height, so the `.lc-dialog` inside it is no taller than the window (shell.css:10708).
    col().w_full().max_w(640.0).shrink().min_h(0.0).key("team-card-dialog")
        .child(share_card_view(s, p)).modal(true, close_share_card)
}

// TeamCard.tsx:92–96. This describes the public PNG metadata, not the private roster.
const TEAM_CARD_CLAIM: &str = "The image carries each teammate’s name, role, look and model, the instructions they work by and the first messages they offer, and their routines in this folder, so anyone with Locust can add the team from it with Add team from image. Routines arrive paused, and a path on this computer becomes something they fill in. Nothing else goes with it: no conversations, memories, folders, limits, schedules or keys, and not a model of your own.";
const TEAM_CARD_FAILURE: &str = "The team card could not be saved. Nothing was written.";
// Electron shell.css:12–15,22284–22292: 560px includes its padding and border.
// shell.css:22259–22264,22284–22292: the enclosing share dialog fits the entire artwork.
const TEAM_CARD_DIALOG_WIDTH: f32 = 640.0;
const TEAM_CARD_WIDTH: f32 = 560.0;

fn open_share_card(s: &mut State) {
    let mates = s.people_panel.team["teammates"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let routines = s.data.as_ref().and_then(|store| locust_core::routines::list(store).ok())
        .and_then(|mut list| list["routines"].take().as_array().cloned()).unwrap_or_default();
    let workspace = current_workspace_id(s);
    let routines = locust_core::team_card::team_card_routines(mates, &routines, workspace.as_deref(), &s.connector_names);
    let mut payload = locust_core::team_card::team_card_of(mates);
    if !routines.is_empty() {
        payload["routines"] = Value::Array(routines.into_iter()
            .map(|item| json!({"teammate": item.teammate, "routine": item.routine})).collect());
    }
    s.people_panel.share_card_generation = s.people_panel.share_card_generation.wrapping_add(1);
    s.people_panel.share_card_busy = false;
    s.people_panel.share_card_payload = payload;
    s.people_panel.share_card_said = None;
    s.people_panel.share_card_open = true;
}

fn close_share_card(s: &mut State) {
    s.people_panel.share_card_open = false;
}

#[derive(Clone)]
struct ShareCardPicture {
    payload: Value,
    dark: bool,
    terminal_faces: bool,
    plush: bool,
    models: Vec<Option<String>>,
    looks: std::collections::HashMap<String, native::FaceLook>,
    pet_sheets: crate::pet_faces::PetSheets,
}

fn share_face_id(i: usize) -> String { format!("tm_share_{i}") }

fn share_card_picture(s: &State, payload: &Value, dark: bool) -> ShareCardPicture {
    let models = payload["teammates"].as_array().into_iter().flatten().map(|mate| {
        let runtime = mate["route"]["runtime"].as_str()?;
        let model = mate["route"]["model"].as_str()?;
        (!model.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("own-")))
            .then(|| locust_core::teammate_tooltip::route_model_name(runtime, model))
    }).collect();
    // Stable synthetic seats give the existing face parser the public avatar, never the actual teammate id.
    let face_records: Vec<Value> = payload["teammates"].as_array().into_iter().flatten().enumerate().map(|(i, mate)| {
        let mut mate = mate.clone();
        mate["teammateId"] = json!(share_face_id(i));
        mate["createdAt"] = json!("2026-01-01T00:00:00Z");
        mate
    }).collect();
    let looks = locust_core::native::parse_looks(&json!({"schemaVersion": 1, "teammates": face_records}).to_string());
    ShareCardPicture {
        payload: payload.clone(),
        dark,
        terminal_faces: s.settings_panel.settings.terminal_faces,
        plush: crate::look::faces::plush_on(),
        models,
        looks,
        pet_sheets: Default::default(),
    }
}

fn share_card_view(s: &State, p: &Palette) -> El {
    use crate::look::controls::{Look, Tone, button, dialog, primary_button};
    let l = Look::of(p);
    let payload = &s.people_panel.share_card_payload;
    let picture = share_card_picture(s, payload, p.dark);
    let generation = s.people_panel.share_card_generation;
    let mut body = col().w_full().gap(l.t.px("space-4"))
        .child(share_card_art(s, &picture, &l).self_center())
        .child(text(TEAM_CARD_CLAIM).key("team-card-claim").font(type_::BODY).color(l.c("text-muted")).wrap());
    if let Some(said) = &s.people_panel.share_card_said {
        body = body.child(text(said.clone()).key("team-card-said").font(type_::BODY)
            .color(l.c("text-secondary")).role("status").pretty_lines());
    }
    let busy = s.people_panel.share_card_busy;
    let mut save = primary_button(&l, "Save image", busy).key("team-card-save");
    if !busy {
        save = save.on_press_tx(move |s: &mut State, tx: &mut Tx| start_share_save(s, tx, generation, picture.clone()));
    }
    let foot = row().w_full().justify_end().gap(l.t.px("space-3"))
        .child(button(&l, "Close", Tone::Neutral, false).key("team-card-footer-close").on_press(close_share_card))
        .child(save);
    crate::window_glass::frosted_surface(s, p.dark, dialog(&crate::window_glass::dialog_look(s, p.dark), "Share your team", None, body, foot, |close| close.key("team-card-close").on_press(close_share_card)))
        .key("team-card-frame").max_w(TEAM_CARD_DIALOG_WIDTH)
}

fn share_card_art(s: &State, picture: &ShareCardPicture, l: &crate::look::controls::Look) -> El {
    let mates = picture.payload["teammates"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    // TeamCard.tsx:24–48, shell.css:22301–22360. These children inherit the
    // body’s unitless line height at their own font sizes.
    let leading = l.t.raw("leading-prose").parse::<f32>().unwrap_or(type_::LEADING);
    let line_box = |style: rune::TextStyle| style.lh(style.size * leading);
    let brand = line_box(l.ty.title);
    let name_style = line_box(rune::TextStyle { weight: 600.0, ..l.ty.control });
    let role_style = line_box(l.ty.body);
    let mono_caption = line_box(l.ty.mono);
    let foot_style = line_box(rune::TextStyle {
        size: mono_caption.size, ..l.ty.body
    });
    let mut grid = col().w_full().gap(l.t.px("space-6"));
    for (r, pair) in mates.chunks(2).enumerate() {
        let mut line = row().w_full().gap(l.t.px("space-7"));
        for (c, mate) in pair.iter().enumerate() {
            let id = share_face_id(r * 2 + c);
            let name = mate["name"].as_str().unwrap_or("");
            let role = mate["role"].as_str().unwrap_or("");
            let role = if role == "Custom" {
                mate["roleTitle"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or(role)
            } else { role };
            // TeamCard.tsx:34 passes the avatar to the pet-aware TeammateBot.
            let slot = format!("team-share-face-{id}");
            let face = crate::look::faces::worn_face(s, &slot, &id, name, picture.looks.get(&id), 44.0, l);
            let mut identity = col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(name.to_owned()).font(name_style).color(l.c("text-primary")).wrap())
                .child(text(role.to_owned()).font(role_style).color(l.c("text-secondary")).wrap());
            if let Some(model) = picture.models.get(r * 2 + c).and_then(Option::as_ref)
                && let Some(runtime) = mate["route"]["runtime"].as_str() {
                let mut route = row().center_y().gap(l.t.px("space-2")).key(format!("team-share-model-{id}"));
                if let Some(mark) = crate::look::controls::agent_mark(l, runtime, 11.0, l.c("text-muted")) {
                    route = route.child(mark);
                }
                route = route.child(text(model.clone())
                    .font(mono_caption).color(l.c("text-muted")).truncate());
                identity = identity.child(route);
            }
            line = line.child(row().grow(1.0).min_w(0.0).center_y().gap(l.t.px("space-5")).child(face).child(identity));
        }
        if pair.len() == 1 {
            line = line.child(el().grow(1.0));
        }
        grid = grid.child(line);
    }

    let count = mates.len();
    col().w(TEAM_CARD_WIDTH).key("team-share-preview").gap(l.t.px("space-6")).padding(l.t.px("space-7"))
        .fill(l.c("bg-raised")).border(1.0, l.c("border-card")).border_layout()
        .radius(crate::look::shape::PEOPLE_PANEL_SHARE_CARD_BOX_EL)
        .child(row().w_full().items_baseline()
            .child(text("LOCUST").font(brand).color(l.c("text-primary")))
            .child(rune::spacer())
            .child(text(format!("{count} {}", if count == 1 { "teammate" } else { "teammates" }))
                .font(mono_caption).color(l.c("text-muted"))))
        .child(grid)
        .child(col().w_full().pt(l.t.px("space-5")).border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
            .child(text("To add this team, open this image in Locust with Add team from image.")
                .font(foot_style).color(l.c("text-muted")).wrap()))
}

#[cfg(test)]
type ShareCardDraw = std::sync::Arc<dyn Fn(&ShareCardPicture, &std::path::Path) -> std::io::Result<()> + Send + Sync>;

// The renderer/worker still writes and imports actual PNG bytes in a headless
// integration. Only stand in for screen capture if this Linux host has no GPU,
// like the 1×1 capture fixture in a-team-travels-as-a-picture.test.ts:26–32.
// A workstation (including the macOS gate) always uses the real art renderer.
#[cfg(all(test, target_os = "linux"))]
pub(super) fn supply_capture_if_unavailable_for_test(s: &mut State) {
    if let Err(reason) = rune::render::Gpu::try_new(rune::render::Gpu::instance(), None) {
        eprintln!("No Rune capture device for the headless team-card integration: {reason}");
        s.people_panel.share_card_draw = Some(std::sync::Arc::new(|_, path| {
            image::RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 0, 255]))
                .save(path).map_err(std::io::Error::other)
        }));
    }
}

fn start_share_save(s: &mut State, tx: &mut Tx, generation: u64, mut picture: ShareCardPicture) {
    if !s.people_panel.share_card_open || s.people_panel.share_card_generation != generation || s.people_panel.share_card_busy {
        return;
    }
    picture.pet_sheets = s.pet_faces.snapshot(picture.looks.values().filter_map(|look| look.pet.as_ref()));
    s.people_panel.share_card_busy = true;
    s.people_panel.share_card_said = None;
    let options = rune::FileDialogOptions {
        title: "Save your team as an image".into(),
        directory: rune::dirs::AppDirs::new("com.locust.app").and_then(|dirs| dirs.downloads().map(std::path::Path::to_owned)),
        file_name: Some("Locust team.png".into()),
        ..Default::default()
    }.filter("PNG image", &["png"]);
    #[cfg(test)]
    let draw = s.people_panel.share_card_draw.clone().unwrap_or_else(|| std::sync::Arc::new(draw_share_card));
    #[cfg(not(test))]
    let draw = draw_share_card;
    tx.save_file(options, move |s: &mut State, answer, _tx| match answer {
        Ok(Some(path)) => {
            let job = s.people_panel.share_card_job.sibling();
            job.request((path, picture.clone()), move |(path, picture)| {
                let draw = |picture: &ShareCardPicture, target: &std::path::Path| draw(picture, target);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| write_share_card(&path, &picture, draw)));
                let said = match result {
                    Ok(Ok(())) => format!("Saved to {}. Anyone with Locust can add this team from it.", path.display()),
                    _ => TEAM_CARD_FAILURE.to_owned(),
                };
                (generation, said)
            });
            s.people_panel.share_card_exports.push(job);
        }
        result => {
            if s.people_panel.share_card_open && s.people_panel.share_card_generation == generation {
                s.people_panel.share_card_busy = false;
                if result.is_err() {
                    s.people_panel.share_card_said = Some(TEAM_CARD_FAILURE.to_owned());
                }
            }
        }
    });
}

fn poll_share_card(s: &mut State) -> bool {
    let mut changed = false;
    let panel = &mut s.people_panel;
    let generation_open = panel.share_card_open.then_some(panel.share_card_generation);
    let (busy, receipt) = (&mut panel.share_card_busy, &mut panel.share_card_said);
    panel.share_card_exports.retain(|job| {
        let Some((generation, said)) = job.take() else { return true; };
        if generation_open == Some(generation) {
            *busy = false;
            *receipt = Some(said);
            changed = true;
        }
        false
    });
    changed
}

fn write_share_card(path: &std::path::Path, picture: &ShareCardPicture,
    draw: impl FnOnce(&ShareCardPicture, &std::path::Path) -> std::io::Result<()>,
) -> Result<(), ()> {
    let scratch = std::env::temp_dir().join(format!("locust-card-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    let mut create = std::fs::DirBuilder::new();
    #[cfg(unix)] {
        use std::os::unix::fs::DirBuilderExt;
        create.mode(0o700);
    }
    create.create(&scratch).map_err(|_| ())?;
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let scratch = Scratch(scratch);
    let untagged = scratch.0.join("card.png");
    (|| {
        draw(picture, &untagged).map_err(|_| ())?;
        let png = std::fs::read(&untagged).map_err(|_| ())?;
        let png = locust_core::png_text::with_text_chunk(&png, locust_core::team_card::TEAM_CARD_KEYWORD, &picture.payload.to_string())
            .map_err(|_| ())?;
        // Whole or not at all: a card already there is replaced only by a finished one.
        let beside = path.with_file_name(format!(".locust-card-{}-{}.tmp", std::process::id(), locust_core::invariants::unique_nanos()));
        std::fs::write(&beside, png).and_then(|()| std::fs::rename(&beside, path)).map_err(|_| {
            let _ = std::fs::remove_file(&beside);
        })
    })()
}

// Layout of the actual exported image, shared with the dialog's card art.
fn share_card_frame(picture: &ShareCardPicture) -> (rune::Runtime<(ShareCardPicture, State)>, f32) {
    let _family = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    struct Plush(bool);
    impl Drop for Plush {
        fn drop(&mut self) { crate::look::faces::set_plush(self.0); }
    }
    let _plush = Plush(crate::look::faces::plush_on());
    crate::look::faces::set_plush(picture.plush);
    let mut face_state = State::default();
    face_state.settings_panel.settings.terminal_faces = picture.terminal_faces;
    face_state.reduced_motion.set(true);
    face_state.pet_faces.restore_snapshot(picture.pet_sheets.clone());
    let mut rt = rune::Runtime::with_text((picture.clone(), face_state),
        // The Rune root always fills its viewport. Measure the art as its
        // natural-height child, just as Electron measures the card inside its frame.
        |(picture, state), _| col().w_full().child(share_card_art(state, picture,
            &crate::look::controls::Look::new(picture.dark)).shrink_weight(0.0)),
        (TEAM_CARD_WIDTH, 2048.0), rune::Env::new(picture.dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    // The app window and Electron composite this translucent artwork in sRGB.
    rt.set_srgb_blend(true);
    rt.set_font_smoothing(crate::look::type_::SMOOTHING);
    // Photograph the laid-out card, not the tall measuring viewport. Electron
    // rounds that element's own rectangle (TeamCard.tsx:63–70, main/index.ts:5215–5224).
    rt.frame(0.0);
    let height = rt.elements().iter().find(|e| e.key.as_deref() == Some("team-share-preview"))
        .expect("team card export lays out its art").rect[3].round();
    rt.set_viewport((TEAM_CARD_WIDTH, height), 1.0);
    rt.frame(0.0);
    (rt, height)
}

// Paint the same art tree as the dialog, not the old Core-only coloured-square stand-in.
fn draw_share_card(picture: &ShareCardPicture, path: &std::path::Path) -> std::io::Result<()> {
    use rune::render::{Gpu, Offscreen, Renderer, OFFSCREEN_FORMAT};
    let (mut rt, height) = share_card_frame(picture);
    let gpu = Gpu::try_new(Gpu::instance(), None).map_err(std::io::Error::other)?;
    let (w, h) = (TEAM_CARD_WIDTH as u32, height as u32);
    let srgb = rt.srgb_blend();
    let format = if srgb { OFFSCREEN_FORMAT.remove_srgb_suffix() } else { OFFSCREEN_FORMAT };
    let mut renderer = Renderer::new(&gpu.device, format);
    renderer.set_srgb_blend(srgb);
    let target = Offscreen::with_format(&gpu.device, w, h, format);
    // Electron photographs the fully painted card (main/index.ts:5224), including
    // the bots’ image-backed bodies below the vector faces. Upload those too.
    renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
    renderer.prepare(&gpu.device, &gpu.queue, &mut rt.text.atlas, &rt.instances, (w, h));
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    renderer.draw(&mut encoder, &target.view, rt.clear_color());
    target.copy(&mut encoder);
    renderer.submit(&gpu.queue, encoder);
    rune::render::write_png(path, w, h, &target.read(&gpu.device))
}

struct TeamImport {
    scope: ReadScope,
    notice_scope: ReadScope,
    visit: u64,
    from_home: bool,
    revision: u64,
    job: Latest<TeamImportAnswer>,
}
struct TeamImportAnswer {
    notice: Option<String>,
    accepted: bool,
    profile: Option<TeamActivity>,
    roster: Option<(Value,Vec<Teammate>)>,
}
// A confirmed import is not repeated if a subsequent profile read is
// refused or if its answer is too old. The receipt still says what was added.
fn read_import_profile(store:&store::Store, scope:ReadScope, team_revision:u64, routine_revision:u64,
    rule_revision:u64,note_at_press:String,notice:Option<String>)->TeamImportAnswer {
    let read=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
        let loaded=people::team(store);
        let roster=loaded.as_ref().ok().and_then(|team|
            native::parse_roster(&team.to_string()).ok().map(|members|(team.clone(),members)));
        let answer=read_profile_with_team(store,ReadKind::Full,scope.folder.as_deref(),Some(loaded));
        (roster,answer)
    }));
    let (roster,answer)=match read {
        Ok((roster,answer))=>(roster,Ok(answer)),
        Err(_)=>(None,Err("The saved team and memory could not be read.".into())),
    };
    TeamImportAnswer {notice,accepted:true,roster,profile:Some(TeamActivity {
        scope,kind:ReadKind::Full,routine_revision,rule_revision,team_revision,note_at_press,answer
    })}
}
pub(super) fn team_import_busy(s:&State)->bool {
    s.people_panel.team_import_picking || s.people_panel.team_import.is_some()
}
/// App.tsx:7962–7990: the picture chooser returns before adding the team and
/// reading the new roster. Keep the known roster and only one accepted import.
pub(super) fn import_team_from_image(s: &mut State, tx: &mut Tx) {
    if team_import_busy(s) { return; }
    s.people_panel.team_notice = None;
    s.people_panel.team_import_picking = true;
    let scope = ReadScope::current(s);
    let store = s.data.clone();
    let from_home = crate::home_panel::workroom_home(s);
    let visit = s.page_visit;
    let ws = current_workspace_id(s);
    let options = rune::FileDialogOptions {
        title: "Add team from image".into(),
        ..Default::default()
    }.filter("PNG image", &["png"]);
    tx.open_file(options, move |s: &mut State, answer, _tx| {
        s.people_panel.team_import_picking = false;
        let Ok(Some(path)) = answer else { return };
        let (Some(store),Some(scope)) = (store,scope) else { return };
        // A chooser issued for a different data folder or project must not
        // write there on behalf of the newly shown project.
        if ReadScope::current(s).as_ref() != Some(&scope) {
            s.people_panel.team_notice = Some("The project changed while you were choosing, so no one was added. Choose the image again.".into());
            return;
        }
        let team_revision = s.people_panel.team_revision;
        let routine_revision = s.routines.read_revision;
        let rule_revision = s.people_panel.rule_removals.revision;
        let note_at_press = s.people_panel.note.text.clone();
        let asked = scope.clone();
        let job = s.waiting.sibling().own_workers();
        #[cfg(test)]
        let hold = s.people_panel.import_hold.take();
        #[cfg(test)]
        let read_hold = s.people_panel.import_read_hold.take();
        #[cfg(test)]
        let after_read_hold = s.people_panel.import_after_read_hold.take();
        // An accepted import owns its store, not the window's later screen.
        job.request(path,move |path| {
            let failed = |why| TeamImportAnswer {notice:Some(why),accepted:false,profile:None,roster:None};
            let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[cfg(test)]
                if let Some(hold)=hold {hold();}
                locust_core::team_card::import_team_card_file(&store,&store,ws.as_deref(),&path)
            }));
            let result=match result {
                Ok(Ok(result))=>result,
                Ok(Err(why))=>return failed(why),
                Err(_)=>return failed("That image could not be read as a Locust team card.".into())
            };
            let notice=team_notice_words(&result);
            #[cfg(test)]
            if let Some(hold)=read_hold {hold();}
            // Same read supplies both the shared roster and Team pane.
            let answer=read_import_profile(&store,asked,team_revision,routine_revision,rule_revision,note_at_press,notice);
            #[cfg(test)]
            if let Some(hold)=after_read_hold {hold();}
            answer
        });
        s.people_panel.team_import = Some(TeamImport {notice_scope:scope.clone(),scope,visit,from_home,revision:team_revision,job});
    });
}
pub(super) fn poll_team_import(s:&mut State)->bool {
    let Some(pending)=&s.people_panel.team_import else {return false;};
    let Some(answer)=pending.job.take() else {return false;};
    let mut pending=s.people_panel.team_import.take().unwrap();
    let Some(current)=ReadScope::current(s) else {return true;};
    if current.root!=pending.scope.root || current.electron!=pending.scope.electron {return true;}
    let same_scope=current==pending.scope && s.people_panel.team_revision==pending.revision;
    if answer.accepted {
        s.home.first_launch_done=true;
        if same_scope {
            // Cancel stale readers, not their wakers. An unreadable answer
            // keeps the known team rather than replacing it with an empty list.
            s.people_panel.month_job.cancel();
            s.people_panel.read_kind=None;
            s.people_panel.month_read=Some(std::time::Instant::now());
            if let Some(profile)=answer.profile { land_profile(s,profile); }
            if let Some((loaded,team))=answer.roster {
                s.team.cancel();
                apply_team_loaded(s,team,loaded);
            }
        } else {
            // Our import is confirmed, but newer profile/folder facts win.
            // Re-read once on this same lane, never import again or start
            // a parallel roster reader with the same data.
            let store=s.data.clone().expect("the current scope has a store");
            pending.scope=current.clone();
            pending.revision=s.people_panel.team_revision;
            let (scope,team_revision)=(pending.scope.clone(),pending.revision);
            let routine_revision=s.routines.read_revision;
            let rule_revision=s.people_panel.rule_removals.revision;
            let note_at_press=s.people_panel.note.text.clone();
            pending.job.request((),move|()|read_import_profile(&store,scope,team_revision,
                routine_revision,rule_revision,note_at_press,answer.notice));
            s.people_panel.team_import=Some(pending);
            return true;
        }
    }
    if current==pending.notice_scope && let Some(notice)=answer.notice {
        if pending.from_home && s.page_visit==pending.visit && crate::pages::is(s,crate::pages::Page::Home) {
            crate::pages::show(s,crate::pages::Page::Team);
            s.people_panel.tried_rule=RuleTrial::default();
            s.people_panel.form_open=false;
            s.people_panel.removing=None;
            s.people_panel.tab=0;
            s.people_panel.memory_tab=false;
        }
        s.people_panel.team_notice=Some(notice);
    }
    true
}
#[cfg(test)]
pub(super) fn wait_for_team_import_test(s:&mut State) {
    let until=std::time::Instant::now()+Duration::from_secs(30);
    while s.people_panel.team_import.is_some() {
        poll_team_import(s);
        assert!(std::time::Instant::now()<until,"the team import never answered");
        std::thread::yield_now();
    }
}

/// What adding a team from an image did, in App.tsx's words (8036-8052): who was added, who could not be, whose
/// instructions to read first, which routines came paused and which were not brought. Nothing when no one was added or
/// skipped (8036), as Electron says nothing then.
fn team_notice_words(res: &locust_core::team_card::TeamCardImportResult) -> Option<String> {
    if res.added.is_empty() && res.skipped.is_empty() { return None; }
    let added = if res.added.is_empty() { "No one was added.".to_owned() } else { format!("Added {} from the team card.", res.added.join(", ")) };
    let skipped = if res.skipped.is_empty() { String::new() } else if res.skipped_why.len() == res.skipped.len() {
        res.skipped.iter().zip(&res.skipped_why)
            .map(|(who, why)| format!(" {who} could not be added: {}.", why.trim_end_matches('.'))).collect()
    } else {
        format!(" {} could not be added: the card's details for them did not read.", res.skipped.join(", "))
    };
    let instructed = if res.instructed.is_empty() { String::new() } else {
        format!(" {} came with instructions: read them in Edit teammate first.", res.instructed.join(", "))
    };
    let routines = match res.routines.as_slice() {
        [] => String::new(),
        [one] => format!(" {one} came too, paused: it runs only when you start it, read-only."),
        many => format!(" {} routines came too, paused: {}. They run only when you start them, read-only.", many.len(), many.join(", ")),
    };
    let left = if res.routines_left.is_empty() { String::new() } else { format!(" Not brought: {}.", res.routines_left.join(", ")) };
    Some(format!("{added}{skipped}{instructed}{routines}{left}"))
}

/// An interview's first turn runs in Ask, as a review starts, so it changes nothing (Electron: `startMission(
/// interviewPrompt(...), { as: asReviewer(...) })`, pinned by a-new-teammate-interviews-you.test.tsx).
pub(super) fn interview_origin() -> native::Origin {
    native::Origin { mode: Some(locust_core::approval::Mode::Ask), ..Default::default() }
}

#[cfg(test)]
#[path = "memory_screen_tests.rs"]
mod memory_screen_tests;

#[cfg(test)]
mod interview_tests {
    // case: starts the interview in Ask for its first turn, as a review starts, so it changes nothing
    // Electron: apps/desktop/src/renderer/src/a-new-teammate-interviews-you.test.tsx:82
    #[test]
    fn an_interview_starts_in_ask_so_it_changes_nothing() {
        assert_eq!(super::interview_origin().mode, Some(locust_core::approval::Mode::Ask));
        assert_eq!(super::interview_origin().started_by, None);
    }
}

#[cfg(test)]
mod saved_rules_tests {
    use super::*;
    use locust_core::approval_rules::{ApprovalRule, RuleEffect, RuleKind};
    use rune::{Env, Runtime};

    fn sample_rules(count: usize) -> Vec<ApprovalRule> {
        (0..count)
            .map(|i| ApprovalRule {
                rule_id: format!("rule_{i}"),
                effect: RuleEffect::Allow,
                kind: RuleKind::Command,
                pattern: format!("echo {i}"),
                teammate_id: None,
                folder: None,
                created_at: "2026-09-29T12:00:00.000Z".into(),
                uses: None,
                last_used_at: None,
            })
            .collect()
    }

    fn draw(confirming: bool, count: usize) -> Vec<String> {
        let mut s = State::default();
        crate::pages::show(&mut s, crate::pages::Page::Team);
        s.people_panel.tab = 2;
        s.people_panel.rules = sample_rules(count);
        s.people_panel.confirming_remove_all = confirming;
        let mut rt = Runtime::new(
            s,
            |s, _| view(s, &Palette::new(true)),
            (800.0, 900.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.elements().into_iter().filter_map(|e| e.text).collect()
    }

    // every-saved-rule-can-go-at-once.test.tsx
    #[test]
    fn offers_to_start_over_and_nothing_more_until_pressed() {
        let texts = draw(false, 3);
        let joined = texts.join("\n");
        assert!(texts.iter().any(|t| t == "Remove all rules"), "{joined}");
        assert!(!joined.contains("Every card asks again"), "{joined}");
        assert!(!joined.contains("Keep them"), "{joined}");
    }

    // every-saved-rule-can-go-at-once.test.tsx
    #[test]
    fn then_says_how_many_go_and_that_every_card_asks_again_with_a_way_back() {
        let texts = draw(true, 3);
        let joined = texts.join("\n");
        assert!(
            joined.contains("Remove all 3 saved rules? Every card asks again afterwards."),
            "{joined}"
        );
        assert!(texts.iter().any(|t| t == "Remove all"), "{joined}");
        assert!(texts.iter().any(|t| t == "Keep them"), "{joined}");

        let one = draw(true, 1).join("\n");
        assert!(one.contains("Remove the 1 saved rule?"), "{one}");
    }
}

#[cfg(test)]
mod renderer_defaults_tests {
    use super::*;
    fn form(team: Value, initial: Option<&str>) -> State {
        let mut s = State::default();
        s.people_panel.team = json!({"teammates": team});
        edit(&mut s, initial);
        s
    }
    fn wren() -> Value {
        json!({"teammateId":"tm_wren", "name":"Wren", "hue":"lime", "role":"Code & Migrations", "createdAt":"2026-09-23T05:00:00.000Z", "avatar":{"headwear":0,"accessory":0,"mouth":0}})
    }
    fn render(s: State) -> rune::Runtime<State> {
        let mut rt = rune::Runtime::new(s, |s, _| edit_form(s, &Palette::new(true)), (1100.0, 1800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0); rt
    }
    fn texts(rt: &rune::Runtime<State>) -> String {
        rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
    }
    #[test]
    fn is_where_the_dialog_opens_and_an_edit_keeps_the_colour_it_has() {
        let fresh = form(json!([{"hue":"lime"}]), None);
        assert_eq!(fresh.people_panel.entry["hue"], "blue");
        let fresh = render(fresh);
        assert_eq!(crate::look_picker::tests::checked_in(&fresh, "team-hues"), vec!["Blue".to_owned()]);
        let rose = json!({"teammateId":"tm_rose", "name":"Rosa", "hue":"rose", "role":"Custom", "createdAt":"2026-09-23T05:00:00.000Z", "avatar":{"headwear":0,"accessory":0,"mouth":0}});
        let edit = render(form(json!([{"hue":"lime"}, rose]), Some("tm_rose")));
        assert_eq!(crate::look_picker::tests::checked_in(&edit, "team-hues"), vec!["Rose".to_owned()]);
    }
    #[test]
    fn says_when_it_is_taken_and_will_not_save_it() {
        let mut s = form(json!([wren(), {"teammateId":"other", "name":"wren"}]), Some("tm_wren"));
        assert_eq!(form_name_clash(&s).as_deref(), Some("wren"));
        // Guard the action as well as disabling the rendered button.
        save(&mut s);
        assert!(s.people_panel.error.is_empty());
        let rt = render(s);
        assert!(texts(&rt).contains("Another teammate is already called wren."));
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("team-save")));
    }
    #[test]
    fn says_nothing_about_a_name_nobody_else_has() {
        let s = form(json!([wren(), {"teammateId":"other", "name":"Booty"}]), Some("tm_wren"));
        assert!(form_name_clash(&s).is_none());
        assert!(!texts(&render(s)).contains("already called"));
    }
    #[test]
    fn is_said_the_same_way_on_home_and_the_team_screen() {
        // These Electron source assertions pin absent user-facing words, rather than React structure.
        for source in [include_str!("people_panel.rs"), include_str!("home_panel.rs")] {
            let production = source.split("#[cfg(test)]").next().unwrap();
            for forbidden in ["runs on the model you pick", "not run yet · runs on", "route set by their first mission"] {
                assert!(!production.contains(forbidden));
            }
        }
    }
    #[test]
    fn names_the_way_in_not_a_drop_that_does_not_exist() {
        let mut s = State::default();
        s.people_panel.team = json!({"teammates":[]});
        let mut rt = rune::Runtime::new(s, |s, _| share_card_view(s, &Palette::new(true)), (1100.0, 780.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let words = texts(&rt);
        assert!(!words.contains("dropped into Locust"));
        assert!(words.contains("can add the team from it with Add team from image"), "{words}");
    }
}


#[cfg(test)]
mod renderer_work_age_tests {
    use super::ago_label_at;

    fn age(iso: &str) -> Option<String> {
        ago_label_at(iso, chrono::DateTime::parse_from_rfc3339("2026-09-03T12:00:00.000Z").unwrap().with_timezone(&chrono::Utc))
    }

    #[test]
    fn reads_in_the_largest_unit_that_fits() {
        assert_eq!(age("2026-09-03T11:58:00.000Z").as_deref(), Some("2 minutes ago"));
        assert_eq!(age("2026-09-03T09:00:00.000Z").as_deref(), Some("3 hours ago"));
        assert_eq!(age("2026-09-01T12:00:00.000Z").as_deref(), Some("2 days ago"));
        assert_eq!(age("2026-08-20T12:00:00.000Z").as_deref(), Some("2 weeks ago"));
    }
    #[test]
    fn singularises_honestly() {
        assert_eq!(age("2026-09-03T11:00:00.000Z").as_deref(), Some("1 hour ago"));
        assert_eq!(age("2026-09-02T12:00:00.000Z").as_deref(), Some("1 day ago"));
    }
    #[test]
    fn calls_anything_under_a_minute_just_now_including_a_clock_that_ran_ahead() {
        assert_eq!(age("2026-09-03T11:59:30.000Z").as_deref(), Some("just now"));
        assert_eq!(age("2026-09-03T12:00:30.000Z").as_deref(), Some("just now"));
    }
    #[test]
    fn says_nothing_for_a_timestamp_it_cannot_read() {
        assert_eq!(age("not a date"), None);
    }
}

#[cfg(test)]
mod renderer_work_surface_tests {
    use super::*;
    #[test]
    fn team_cards_use_recorded_ids_and_report_only_their_own_usage() {
        let mut s=State::default();
        s.people_panel.team=serde_json::json!({"teammates":[{"teammateId":"tm_atlas","name":"Atlas","role":"Code & Migrations"}],
            "missionOwners":{"m1":"tm_atlas","m2":"tm_other"}});
        for (id,title,input,output) in [("m1","OWN-WORK",100,10),("m2","OTHER-PRIVATE",999,99)] {
            s.recent.push(ConversationRow {id:id.into(),title:title.into(),teammate:"Atlas".into(),started_by:"native".into(),state:"completed".into(),updated:"2026-09-03T10:00:00.000Z".into()});
            s.ledger_summaries.insert(id.into(),ledger::Summary {mission_id:id.into(),title:title.into(),updated:"2026-09-03T10:00:00.000Z".into(),
                cost:Some(locust_core::benchmark::RunCost {input_tokens:Some(input),output_tokens:Some(output),..Default::default()}),..Default::default()});
        }
        let mut rt=rune::Runtime::new(s,|s,_| view(s,&Palette::new(true)),(1200.0,1800.0),rune::Env::new(true,1.0));
        rt.frame(0.0);
        let shown=rt.elements().into_iter().filter_map(|e|e.text).collect::<Vec<_>>().join("\n");
        assert!(shown.contains("OWN-WORK"),"{shown}");
        assert!(!shown.contains("OTHER-PRIVATE"),"{shown}");
        // Screens.tsx:805–812: cost belongs here only as this-month money; no per-card token count.
        assert!(!shown.contains("100 in · 10 out"),"{shown}");
        assert!(!shown.contains("999"),"{shown}");
    }
}

#[cfg(test)]
mod renderer_month_tests {
    use super::*;
    fn state(limit: Option<f64>) -> State {
        let mut s = State::default();
        crate::pages::show(&mut s, crate::pages::Page::Team);
        s.people_panel.team = json!({"teammates":[{"teammateId":"tm_wren","name":"Wren","hue":"lime","role":"Code & Migrations","createdAt":"2026-09-01T00:00:00.000Z","monthlyLimitUsd":limit}],"missionOwners":{}});
        s
    }
    fn shown(mut s: State) -> String {
        // App.tsx:11610-11624 (3f8b2e0b2) mounts the teammate dialog at the shell, so draw the whole window on Team.
        crate::pages::show(&mut s, crate::pages::Page::Team);
        let mut rt = rune::Runtime::new(s, crate::view, (1200.,1800.), rune::Env::new(true,1.));
        rt.frame(0.);
        rt.elements().into_iter().filter_map(|e|e.text).collect::<Vec<_>>().join("\n")
    }
    #[test]
    fn is_in_the_dialog_filled_with_the_limit_already_set() {
        let mut s=state(Some(5.));
        edit(&mut s,Some("tm_wren"));
        assert_eq!(s.people_panel.limit.text,"5.00");
        let at=chrono::Local::now().to_rfc3339();
        s.people_panel.team["missionOwners"]["m"]=json!("tm_wren");
        s.people_panel.month_turns.push(turn(&at,"m",Some(3.2)));
        let text=shown(s);
        assert!(text.contains("Monthly limit"),"{text}");
        assert!(text.contains("$3.20 spent this month so far."),"{text}");
    }
    fn turn(at: &str, conversation: &str, usd: Option<f64>) -> locust_core::usage::UsageTurn {
        locust_core::usage::UsageTurn {at:at.into(),conversation:conversation.into(),runtime:"opencode".into(),model:"own-test/model".into(),usd,premium_requests:None,plan:false,input_tokens:Some(1),output_tokens:None,cache_read_tokens:None,cache_write_tokens:None}
    }
    #[test]
    fn month_cards_use_the_calendar_month_and_recorded_owner_and_show_unpriced_separately() {
        let mut s=state(Some(5.));
        let at=chrono::Local::now().to_rfc3339();
        s.people_panel.team["missionOwners"]=json!({"m":"tm_wren","other":"tm_atlas"});
        s.people_panel.month_turns=vec![turn(&at,"m",Some(5.02)),turn(&at,"m",None),turn(&at,"other",Some(999.)),turn("2000-01-01T00:00:00Z","m",Some(999.))];
        let text=shown(s);
        assert!(text.contains("Limit reached"),"{text}"); assert!(text.contains("$5.02 of $5.00"),"{text}");
        assert!(text.contains("1 run with no price"),"{text}"); assert!(!text.contains("999"),"{text}");
        assert!(shown(state(Some(5.))).contains("$0.00 of $5.00"));
        assert!(!shown(state(None)).contains("This month"));
    }
    #[test]
    fn month_card_names_this_month_when_it_has_money_and_omits_an_empty_month() {
        let mut s=state(None);
        s.people_panel.team["missionOwners"]["m"]=json!("tm_wren");
        s.people_panel.month_turns.push(turn(&chrono::Local::now().to_rfc3339(),"m",Some(3.2)));
        let text=shown(s); assert!(text.contains("This month")); assert!(text.contains("$3.20"));
        assert!(!shown(state(None)).contains("This month"));
    }
    #[test]
    fn invalid_limits_cannot_save_and_clearing_removes_only_the_limit() {
        let mut s=state(Some(5.)); edit(&mut s,Some("tm_wren"));
        s.people_panel.limit=field("five"); assert!(build_entry_from_form(&s).is_none());
        s.people_panel.limit=field(""); let entry=build_entry_from_form(&s).unwrap();
        assert!(entry.get("monthlyLimitUsd").is_none()); assert_eq!(entry["name"],"Wren");
        s.people_panel.limit=field("8"); assert_eq!(build_entry_from_form(&s).unwrap()["monthlyLimitUsd"],8.);
    }
    #[test]
    fn still_says_what_it_cost_from_the_money_the_host_read_without_events() {
        let missions=[ledger::Summary {mission_id:"m".into(),cost:Some(locust_core::benchmark::RunCost{usd:Some(0.75),..Default::default()}),..Default::default()}];
        let owners=std::collections::HashMap::from([("m".into(),"tm_wren".into())]);
        let work=locust_core::teammate_work::teammate_work("tm_wren",&missions,&owners,|m|m.title.clone());
        assert_eq!(work.cost.unwrap().usd,Some(0.75));
        assert!(locust_core::teammate_work::teammate_work("tm_wren",&[],&owners,|m|m.title.clone()).cost.is_none());
    }
    #[test]
    fn unreadable_months_are_reported_instead_of_claiming_zero_spent() {
        let mut s=state(Some(5.)); s.people_panel.month_error=Some("ledger unavailable".into());
        let text=shown(s); assert!(text.contains("This month's spending could not be read: ledger unavailable")); assert!(!text.contains("$0.00 of $5.00"));
    }
}

#[cfg(test)]
mod renderer_model_tests {
    use super::*;
    fn form(own: Option<Value>, picker: bool, levels: &[&str]) -> State {
        let mut s = State::default();
        crate::team_scene(&mut s);
        s.engine = None; // Seed the reported catalog; no CLI discovery in a unit test.
        s.teammates[0].runtime = Some("claude".into());
        s.teammates[0].model = Some("sonnet".into());
        s.teammates[0].runs_in = "accept-edits".into();
        let mut wren = json!({"teammateId":"tm_wren","name":"Wren","hue":"lime","role":"Code & Migrations","createdAt":"2026-09-05T05:00:00.000Z","avatar":{"shape":"classic","eyes":"dots","antenna":"single","mouth":"smile"}});
        if let Some(own) = own { wren["route"] = own; }
        s.people_panel.team = json!({"teammates":[wren]});
        edit(&mut s, Some("tm_wren"));
        if picker { s.engine = Some(Kind::Native); }
        s.models.insert(LEDGER_TARGET.into(), vec![engine::Models { teammate:None,runtime:"codex".into(),model:None,effort:None,
            models:vec![engine::Model {id:"gpt-6-luna".into(),name:"GPT-6 Luna".into(),efforts:levels.iter().map(|s|s.to_string()).collect()}] }]);
        s
    }
    const LEVELS: &[&str] = &["low","medium","high","xhigh"];
    fn own(effort: Option<&str>) -> Value {
        let mut r = json!({"runtime":"codex","model":"gpt-6-luna","mode":"ask"});
        if let Some(e) = effort { r["effort"] = json!(e); } r
    }
    fn render(s: State) -> rune::Runtime<State> {
        let mut rt = rune::Runtime::new(s, |s,_| edit_form(s,&Palette::new(true)), (1100.,2200.),rune::Env::new(true,1.));
        rt.frame(0.); rt
    }
    fn texts(rt: &rune::Runtime<State>) -> String { rt.elements().into_iter().filter_map(|e|e.text).collect::<Vec<_>>().join("\n") }
    #[test]
    fn names_the_model_the_teammate_runs_on_and_offers_the_chats_own_picker() {
        let mut s = form(Some(own(Some("low"))),true,LEVELS);
        s.models.insert(LEDGER_TARGET.into(), vec![]); // Electron's empty picker catalog.
        let rt = render(s);
        assert!(texts(&rt).contains("Codex / GPT-6 Luna"));
        assert!(rt.find("team-model-change").is_some());
        assert!(!texts(&rt).contains("Whichever route is active when a mission starts"));
    }
    #[test]
    fn says_a_teammate_with_none_of_its_own_takes_the_chat_boxs_until_one_is_picked() {
        let mut s = form(None,true,LEVELS);
        edit(&mut s, None); // No initial teammate, as in the Electron creation case.
        s.models.insert(LEDGER_TARGET.into(), vec![]);
        let rt = render(s);
        assert!(texts(&rt).contains("the chat box's, until you pick one"));
        assert!(texts(&rt).contains("Claude Code / sonnet"));
        assert!(build_entry_from_form(&rt.state).unwrap().get("route").is_none());
    }
    #[test]
    fn offers_nothing_to_press_when_there_is_no_picker_to_open() {
        let rt = render(form(None,false,LEVELS));
        assert!(rt.find("team-model-change").is_none());
    }
    // apps/desktop/src/renderer/src/a-teammate-has-a-model-of-its-own.test.tsx:87–92
    // case: states the teammate’s own level on the composer’s slider, with this model’s stops
    #[test]
    fn the_teammate_form_mounts_the_composer_slider_at_its_own_third_of_four_stops() {
        fn slider(node: &Value) -> Option<&Value> {
            if node["key"] == "effort-scale" { return Some(node); }
            node["children"].as_array()?.iter().find_map(slider)
        }
        let rt = render(form(Some(own(Some("high"))),true,LEVELS));
        let tree = rt.accessibility_json();
        let control = slider(&tree).expect("the teammate form mounts the composer slider");
        assert_eq!(control["role"], "slider");
        assert_eq!(control["name"], "Reasoning effort");
        assert_eq!(control["value"], "High");
        assert_eq!(control["range"], json!([2.0, 0.0, 3.0, 1.0]));
        assert_eq!(rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("effort-notch-"))).count(), 4);
    }
    #[test]
    fn states_the_teammates_own_level_with_this_models_stops() {
        let rt = render(form(Some(own(Some("high"))),true,LEVELS));
        for i in 0..4 { assert!(rt.find(&format!("effort-notch-passed-{i}")).or_else(|| rt.find(&format!("effort-notch-{i}"))).is_some()); }
        assert!(rt.find("effort-notch-4").is_none() && rt.find("effort-notch-passed-4").is_none());
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("effort-now") && e.text.as_deref() == Some("High")));
    }
    #[test]
    fn says_the_models_default_when_the_teammate_has_no_level_of_its_own() {
        let rt = render(form(Some(own(None)),true,LEVELS));
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("effort-now") && e.text.as_deref() == Some("Medium")));
    }
    #[test]
    fn is_not_offered_for_a_model_that_reports_no_levels() {
        let rt = render(form(Some(own(None)),true,&[]));
        assert!(rt.find("team-effort").is_none());
    }
    fn click(rt: &mut rune::Runtime<State>, key: &str) {
        let (x,y)=rt.find(key).unwrap_or_else(||panic!("missing {key}"));
        rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.1);
    }
    #[test]
    fn picking_a_model_and_effort_updates_only_the_form_and_saves_the_exact_route() {
        let mut s = form(None,true,LEVELS);
        s.people_panel.model_open = true;
        let before = s.picks.clone();
        let mut rt = render(s);
        click(&mut rt,"model-codex-gpt-6-luna");
        assert_eq!(rt.state.picks,before);
        assert_eq!(rt.state.teammates[0].runtime.as_deref(),Some("claude"));
        assert!(!rt.state.people_panel.model_open);
        let (x, y) = rt.find("effort-notch-2").expect("High on the effort slider");
        let (start, _) = rt.find("effort-notch-passed-1").expect("the default Medium");
        rt.pointer_down(start, y);
        rt.frame(0.016);
        rt.pointer_move(x, y);
        rt.frame(0.016);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        let saved = build_entry_from_form(&rt.state).unwrap();
        assert_eq!(saved["route"]["runtime"],"codex");
        assert_eq!(saved["route"]["model"],"gpt-6-luna");
        assert_eq!(saved["route"]["effort"],"high");
        assert_eq!(saved["route"]["mode"],"accept-edits");
    }
    #[test]
    fn a_different_model_clears_the_previous_level_and_the_same_model_keeps_it() {
        let mut s = form(Some(own(Some("high"))),true,LEVELS);
        pick_model(&mut s, TurnPick {model:"gpt-6-luna".into(), runtime:Some("codex".into()), effort:None, account:Some(None)});
        assert_eq!(build_entry_from_form(&s).unwrap()["route"]["effort"],"high");
        pick_model(&mut s, TurnPick {model:"sonnet".into(), runtime:Some("claude".into()), effort:Some("high".into()), account:Some(None)});
        let saved = build_entry_from_form(&s).unwrap();
        assert!(saved["route"].get("effort").is_none());
        assert_eq!(saved["route"]["runtime"],"claude");
        assert_eq!(saved["route"]["mode"],"ask");
    }

    /// Lane check (26 Nov): NewTeammateDialog's fallback is the first mode the new route offers (modesFor), not Ask by
    /// name: an ACP agent runs only Approve each, so a teammate on Ask moved to one lands on Approve each.
    #[test]
    fn a_mode_the_new_route_cannot_run_falls_back_to_the_first_it_offers() {
        let mut s = form(Some(own(None)),true,LEVELS);
        pick_model(&mut s, TurnPick {model:"some-agent".into(), runtime:Some("acp".into()), effort:None, account:Some(None)});
        assert_eq!(s.people_panel.fields[6].text,"approve-each");
    }

    #[test]
    fn a_new_team_without_a_composer_route_can_still_pick_its_first_model() {
        let mut s = form(None,true,LEVELS);
        s.teammates.clear();
        s.demo = true; // Change uses the seeded catalog without launching discovery.
        edit(&mut s, None);
        let mut rt = render(s);
        assert!(texts(&rt).contains("The chat box’s, when they start"));
        assert!(build_entry_from_form(&rt.state).unwrap().get("route").is_none());
        click(&mut rt,"team-model-change");
        assert!(rt.state.people_panel.model_open);
        click(&mut rt,"model-codex-gpt-6-luna");
        let saved = build_entry_from_form(&rt.state).unwrap();
        assert_eq!(saved["route"]["runtime"],"codex");
        assert_eq!(saved["route"]["model"],"gpt-6-luna");
        assert!(rt.state.picks.is_empty());
    }

    #[test]
    fn choosing_an_account_on_an_inherited_route_saves_that_route_without_changing_the_chat() {
        let mut s = form(None,true,LEVELS);
        set_form_account(&mut s, Some("account_work".into()));
        let saved = build_entry_from_form(&s).unwrap();
        assert_eq!(saved["route"]["runtime"],"claude");
        assert_eq!(saved["route"]["model"],"sonnet");
        assert_eq!(saved["route"]["account"],"account_work");
        assert!(s.picks.is_empty());
        assert!(s.teammates[0].account.is_none());
    }

}

#[cfg(test)]
#[path = "people_folder_persistence_tests.rs"]
mod people_folder_persistence_tests;

#[cfg(test)]
mod renderer_folder_tests {
    use super::*;
    fn form(folder: Option<&str>, host: bool, mode: &str) -> State {
        let mut s = State::default();
        crate::team_scene(&mut s);
        s.engine = None;
        s.composer_mode = Some(mode.into());
        let mut wren = json!({"teammateId":"tm_wren", "name":"Wren", "hue":"lime", "role":"Code & Migrations", "createdAt":"2026-09-05T05:00:00.000Z"});
        if let Some(folder) = folder { wren["folder"] = json!(folder); }
        s.people_panel.team = json!({"teammates":[wren]});
        edit(&mut s, Some("tm_wren"));
        s.engine = host.then_some(Kind::Native);
        s.home.folder_path = Some("/home/dev/project".into());
        s
    }
    fn render(s: State) -> rune::Runtime<State> {
        let mut rt = rune::Runtime::new(s, |s,_| edit_form(s,&Palette::new(true)), (1100.,2400.),rune::Env::new(true,1.));
        rt.frame(0.); rt
    }
    fn texts(rt: &rune::Runtime<State>) -> String { rt.elements().into_iter().filter_map(|e|e.text).collect::<Vec<_>>().join("\n") }
    #[test]
    fn editing_a_teammate_who_is_gone_opens_no_empty_form() {
        let mut s = form(None, true, "auto");
        s.people_panel.form_open = false;
        open_edit(&mut s, "tm_gone");
        assert!(!s.people_panel.form_open);
        assert!(crate::pages::is(&s, crate::pages::Page::Team));
    }
    // case: is named in the dialog, and reads as the project folder when it has none
    #[test]
    fn is_named_in_the_dialog_and_reads_as_the_project_folder_when_it_has_none() {
        let rt = render(form(None,true,"auto"));
        assert!(rt.find("team-folder-row").is_some());
        assert!(texts(&rt).lines().any(|l|l == "Works in"));
        assert!(texts(&rt).contains("The project folder"));
        assert!(texts(&rt).contains("Choose folder"));
        assert!(rt.find("team-folder-reset").is_none());
    }
    // case: says why the folder is worth setting, in the person's terms
    #[test]
    fn says_why_the_folder_is_worth_setting_in_the_persons_terms() {
        let rt = render(form(None,true,"auto"));
        assert!(texts(&rt).contains("MCP server"));
        assert!(texts(&rt).contains("History and memory stay with the project"));
    }
    // case: does not promise a permission the next mission will not have
    #[test]
    fn does_not_promise_a_permission_the_next_mission_will_not_have() {
        for (mode, words) in [("auto","may edit anything on this machine"),("ask","every write refused"),("accept-edits","may change files in this workspace"),("approve-each","asks before every command"),("plan","changes nothing")] {
            let rt = render(form(None,true,mode));
            assert!(texts(&rt).contains(words),"{mode}");
            if mode == "auto" { assert!(!texts(&rt).contains("every write refused")); }
        }
    }
    // case: is absent while a teammate is being created, because there is nothing to write it onto
    #[test]
    fn is_absent_while_a_teammate_is_being_created_or_without_a_host_chooser() {
        let mut s = form(None,true,"auto"); edit(&mut s,None);
        assert!(render(s).find("team-folder-row").is_none());
        assert!(render(form(None,false,"auto")).find("team-folder-row").is_none());
    }
    #[test]
    fn permissions_use_the_inherited_composer_mode_then_the_teammates_own_mode() {
        let mut s = form(None,true,"auto");
        assert_eq!(s.people_panel.fields[6].text,"ask");
        assert!(texts(&render(s)).contains("may edit anything on this machine"));
        s = form(None,true,"auto");
        s.people_panel.entry["route"] = json!({"runtime":"codex","model":"account-default","mode":"ask"});
        let rt = render(s);
        assert!(texts(&rt).contains("every write refused"));
        assert!(!texts(&rt).contains("may edit anything on this machine"));
    }

}

#[cfg(test)]
mod memory_proposal_tests {
    use super::*;
    use rune::{Env, Runtime};

    fn kept(id: &str, text: &str) -> Value {
        json!({
            "memoryId": id,
            "text": text,
            "scope": "workspace",
            "workspaceId": "ws_shop",
            "workspaceName": "shop",
            "by": { "name": "Yurt" },
            "createdAt": "2026-09-01T10:00:00.000Z",
            "status": "kept",
            "enabled": true,
            "name": "deploy-day"
        })
    }

    fn memory_window_state(memories: Vec<Value>, mode: &str) -> State {
        let mut s = State::default();
        crate::pages::show(&mut s, crate::pages::Page::Team);
        s.people_panel.tab = 1;
        s.people_panel.memory_tab = true;
        s.people_panel.memory_mode = mode.to_owned();
        s.people_panel.memories = json!({ "memories": memories, "forgotten": [] });
        s.home.folder_path = Some("/tmp/shop".into());
        s
    }

    fn render(memories: Vec<Value>, mode: &str) -> Runtime<State> {
        let mut rt = Runtime::new(
            memory_window_state(memories, mode),
            |s, _| memory_screen(s, &Palette::new(true)),
            (900.0, 2000.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt
    }

    fn texts(rt: &Runtime<State>) -> Vec<String> {
        rt.elements().into_iter().filter_map(|e| e.text).collect()
    }

    #[inline(never)]
    fn job257_memory_many_rows() -> Box<Runtime<State>> {
        let rows = (0..400).map(|i| {
            let mut memory = kept(&format!("mem_{i}"), &format!("A made-up note {i}"));
            memory["scope"] = json!("global");
            memory
        }).collect();
        Box::new(render(rows, "auto"))
    }

    #[test]
    fn job257_typing_about_you_reuses_static_memory_rows_and_new_words_land() {
        let mut rt = job257_memory_many_rows();
        let first = rt.elements().into_iter()
            .find(|el| el.key.as_deref() == Some("memory-words-mem_0")).unwrap();
        let (x, y) = rt.find("about-you").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.05);
        MEMORY_ROW_BUILDS.with(|n| n.set(0));
        rt.key(rune::Key::Text("A made-up draft".into()).into());
        rt.frame(0.05);
        assert_eq!(rt.state.people_panel.note.text, "A made-up draft");
        assert_eq!(MEMORY_ROW_BUILDS.with(|n| n.get()), 0, "a draft edit formerly rebuilt 400 static memory rows");
        let after = rt.elements().into_iter()
            .find(|el| el.key.as_deref() == Some("memory-words-mem_0")).unwrap();
        assert_eq!(first.text, after.text);
        assert_eq!(first.rect, after.rect);
        rt.update(|s, _| { s.people_panel.memories["memories"][0]["text"] = json!("New saved words"); });
        rt.frame(0.05);
        assert!(MEMORY_ROW_BUILDS.with(|n| n.get()) > 0);
        assert_eq!(rt.elements().into_iter().find(|el| el.key.as_deref() == Some("memory-words-mem_0") && !el.exiting).unwrap().text.as_deref(), Some("New saved words"));
    }

    // case: MemoryScreen.tsx:124–129,373–391, shell.css:11256–11260 — a declined operation sits between the notice and Waiting for you.
    #[test]
    fn a_memory_refusal_draws_in_red_before_the_waiting_section() {
        for dark in [false, true] {
            let mut proposed = kept("mem_waiting", "Check the tests before committing.");
            proposed["status"] = json!("proposed");
            let mut s = memory_window_state(vec![proposed], "ask");
            s.people_panel.memory_notice = Some("A teammate suggested a memory.".into());
            s.people_panel.error = "An unrelated Team error.".into();
            let mut rt = Runtime::new(s, |s, cx| view(s, &Palette::new(cx.system_dark())), (900.0, 1400.0), Env::new(dark, 1.0));
            rt.frame(0.0);
            assert!(rt.find("memory-error").is_none());
            click_memory(&mut rt, "memory-keep-mem_waiting");
            let elements = rt.elements();
            let node = |key: &str| {
                elements.iter().find(|el| el.key.as_deref() == Some(key) && !el.exiting).unwrap()
            };
            let error = node("memory-error");
            let notice = node("memory-notice");
            let waiting = node("memory-waiting");
            assert_eq!(error.text.as_deref(), Some("Native data folder could not be determined."));
            assert_eq!(error.text_color, Some(crate::look::tokens(dark).color("red-text")));
            assert_eq!(error.parent, notice.parent);
            assert_eq!(error.parent, waiting.parent);
            assert!(notice.rect[1] < error.rect[1] && error.rect[1] < waiting.rect[1]);
        }
    }

    // case: MemoryScreen.tsx:609–614,637–643 — a declined About you edit stays with the About you form.
    #[test]
    fn an_about_you_refusal_does_not_duplicate_itself_above_the_form() {
        let mut rt = render(Vec::new(), "auto");
        rt.update(|s, _| s.people_panel.note = field("Some context"));
        click_memory(&mut rt, "about-you-save");
        let words = texts(&rt);
        assert_eq!(words.iter().filter(|w| w.as_str() == "No native data folder").count(), 1);
        assert!(rt.find("memory-error").is_none());
        assert!(rt.state.people_panel.error.is_empty(), "a Memory refusal must not leak to Team");
        let e = rt.elements().into_iter().find(|el| el.key.as_deref() == Some("about-you-status")).unwrap();
        assert_eq!(e.text.as_deref(), Some("No native data folder"));
        assert_eq!(e.text_color, Some(crate::look::tokens(true).color("amber-text")));
    }

    // case: shell.css:10846–10860 — Memory's .lc-input has a soft focused edge and a separate outer glow.
    #[test]
    fn the_memory_textarea_paints_its_focus_edge_and_glow() {
        for dark in [false, true] {
            let s = memory_window_state(Vec::new(), "auto");
            let mut rt = Runtime::new(s, |s, cx| view(s, &Palette::new(cx.system_dark())), (900.0, 1400.0), Env::new(dark, 1.0));
            rt.frame(0.0);
            click_memory(&mut rt, "about-you");
            let box_ = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("about-you")).unwrap();
            assert!(box_.focused);
            let t = crate::look::tokens(dark);
            for (token, width, spread) in [("focus-edge", 1.0, 0.0), ("focus-glow", 3.0, 3.0)] {
                let ink = t.color(token).premul(1.0);
                let [x, y, w, h] = box_.rect.map(f32::round);
                let rect = [x - spread, y - spread, w + 2.0 * spread, h + 2.0 * spread];
                assert!(rt.instances.iter().any(|i| (i.params[0] - width).abs() < 0.01
                    && i.border.iter().zip(ink).all(|(a, b)| (a - b).abs() < 0.001)
                    && i.rect.iter().zip(rect).all(|(a, b)| (a - b).abs() < 1.51)), "missing {token}");
            }
        }
    }

    // case: MemoryScreen.tsx:624–629 and shell.css:10838–10844 — About you has four rows.
    #[test]
    fn about_you_shows_four_rows_at_the_textarea_rule_height() {
        let rt = render(Vec::new(), "auto");
        let field = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("about-you")).unwrap();
        let css = include_str!("../../../desktop/src/renderer/src/shell.css");
        let area = css.split_once(".lc-input:where(textarea) {").unwrap().1.split_once('}').unwrap().0;
        let value = |s: &str| area.split_once(s).unwrap().1.split_once("px").unwrap().0.trim().parse::<f32>().unwrap();
        let line_height = value("line-height:");
        let pad = value("padding:");
        let rule = css.split_once("\n.lc-input {").unwrap().1.split_once('}').unwrap().0;
        let edge: f32 = rule.split_once("border:").unwrap().1.split_once("px").unwrap().0.trim().parse().unwrap();
        assert!((field.rect[3] - (4.0 * line_height + 2.0 * (pad + edge))).abs() < 0.5, "{:?}", field.rect);
    }

    // case: shell.css:3608–3615 — the track uses its choices' intrinsic width.
    #[test]
    fn the_memory_mode_track_hugs_its_choices_without_filling_the_card() {
        let rt = render(Vec::new(), "auto");
        let els = rt.elements();
        let bounds = |key| els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect;
        let card = bounds("memory-mode");
        let track = bounds("memory-mode-choice");
        let first = bounds("memory-mode-auto");
        let last = bounds("memory-mode-off");
        let css = include_str!("../../../desktop/src/renderer/src/shell.css");
        let rule = css.split_once("\n.lc-segmented {").unwrap().1.split_once('}').unwrap().0;
        assert!(rule.contains("display: inline-flex"));
        let padding: f32 = rule.split_once("padding:").unwrap().1.split_once("px").unwrap().0.trim().parse().unwrap();
        assert!(track[2] < card[2] && (first[0] - track[0] - padding).abs() < 0.5);
        assert!((track[0] + track[2] - last[0] - last[2] - padding).abs() < 0.5);
    }

    // a-proposed-change-says-what-it-changes.test.tsx
    #[test]
    fn a_proposed_rewrite_shows_new_words_old_words_and_keep_the_change_or_old_one() {
        let k = kept("mem_kept", "Deploys go out on Fridays.");
        let mut rewrite = k.clone();
        rewrite["memoryId"] = json!("mem_change");
        rewrite["text"] = json!("Deploys go out on Thursdays.");
        rewrite["status"] = json!("proposed");
        rewrite["replaces"] = json!("mem_kept");
        let rt = render(vec![k, rewrite], "ask");
        let all = texts(&rt);
        let joined = all.join("\n");
        assert!(all.iter().any(|t| t == "Wants to change this to: "), "{joined}");
        assert!(all.iter().any(|t| t == "Deploys go out on Thursdays."), "{joined}");
        assert!(all.iter().any(|t| t == "Now: Deploys go out on Fridays."), "{joined}");
        assert!(all.iter().any(|t| t == "Keep the change"), "{joined}");
        assert!(all.iter().any(|t| t == "Keep the old one"), "{joined}");
    }

    // a-proposed-change-says-what-it-changes.test.tsx
    #[test]
    fn a_proposed_forget_says_so_with_forget_it_and_keep_it() {
        let k = kept("mem_kept", "Deploys go out on Fridays.");
        let mut forget = k.clone();
        forget["memoryId"] = json!("mem_forget");
        forget["status"] = json!("proposed");
        forget["forgets"] = json!("mem_kept");
        let rt = render(vec![k, forget], "ask");
        let all = texts(&rt);
        let joined = all.join("\n");
        assert!(all.iter().any(|t| t == "Wants to forget this: "), "{joined}");
        assert!(all.iter().any(|t| t == "Deploys go out on Fridays."), "{joined}");
        assert!(all.iter().any(|t| t == "Forget it"), "{joined}");
        assert!(all.iter().any(|t| t == "Keep it"), "{joined}");
    }

    // a-proposed-change-says-what-it-changes.test.tsx
    #[test]
    fn a_new_proposed_memory_uses_keep_and_forget() {
        let mut fresh = kept("mem_new", "Tests run with pnpm test.");
        fresh["status"] = json!("proposed");
        let rt = render(vec![fresh], "ask");
        let all = texts(&rt);
        let joined = all.join("\n");
        assert!(all.iter().any(|t| t == "Keep"), "{joined}");
        assert!(all.iter().any(|t| t == "Forget"), "{joined}");
        assert!(!joined.contains("Wants to "), "{joined}");
    }

    // case: a merge: the one sentence, every memory it replaces, Merge them / Keep them apart
    #[test]
    fn a_merge_suggestion_lists_every_memory_it_replaces_with_merge_them_and_keep_them_apart() {
        let a = kept("mem_a", "Deploys go out on Thursdays.");
        let b = kept("mem_b", "We deploy every Thursday.");
        let merge = json!({
            "memoryId": "mem_m",
            "text": "Deploys go out every Thursday.",
            "status": "proposed",
            "merges": ["mem_a", "mem_b"],
            "by": { "name": "Wren" },
            "scope": "workspace",
            "workspaceName": "shop",
            "createdAt": "2026-09-01T10:00:00.000Z"
        });
        let rt = render(vec![a, b, merge], "auto");
        let all = texts(&rt);
        let joined = all.join("\n");
        assert!(all.iter().any(|t| t == "Wants to merge these into one: "), "{joined}");
        assert!(all.iter().any(|t| t == "Deploys go out every Thursday."), "{joined}");
        assert!(all.iter().any(|t| t == "Now: Deploys go out on Thursdays."), "{joined}");
        assert!(all.iter().any(|t| t == "Now: We deploy every Thursday."), "{joined}");
        assert!(all.iter().any(|t| t == "Merge them"), "{joined}");
        assert!(all.iter().any(|t| t == "Keep them apart"), "{joined}");
    }

    // case: a retirement says why -- in words, not the ids the model cited
    #[test]
    fn a_retirement_suggestion_says_why_without_citing_model_ids() {
        use locust_core::{memory_tidy::TidySuggestion, store::Store};
        struct Temp(std::path::PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
        }
        let root = Temp(std::env::temp_dir().join(format!(
            "locust-tidy-retire-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()
        )));
        let folder = root.0.join("shop");
        std::fs::create_dir_all(&folder).unwrap();
        let open_store = || Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
        let mut c = kept("mem_c", "The API is on port 3000.");
        let workspace = people::workspace_id(&folder);
        c["workspaceId"] = json!(workspace);

        for accept in [false, true] {
            let store = open_store();
            store.save_json("memories.json", &json!({"schemaVersion": 1, "memories": [c]})).unwrap();
            let (count, refused) = people::propose_tidy_from(
                &store, &workspace, json!({"name": "Wren"}), Some("mission_tidy"),
                &[TidySuggestion::Retire {
                    id: "mem_c".into(),
                    reason: "the API moved to 3001 (mem_a)".into(),
                }],
            ).unwrap();
            assert_eq!(count, 1);
            assert!(refused.is_empty());
            let render_saved = || {
                let mut state = memory_window_state(vec![], "auto");
                state.data = Some(open_store());
                state.home.folder_path = Some(folder.to_string_lossy().into_owned());
                open(&mut state);
                wait_for_profile_test(&mut state);
                let mut rt = Runtime::new(
                    state, |s, _| memory_screen(s, &Palette::new(true)),
                    (900., 2000.), Env::new(true, 1.),
                );
                rt.frame(0.);
                rt
            };
            let mut rt = render_saved();
            let all = texts(&rt);
            let joined = all.join("\n");
            assert!(all.iter().any(|t| t == "Wants to forget this: "), "{joined}");
            assert!(all.iter().any(|t| t == "Why: the API moved to 3001"), "{joined}");
            assert!(!joined.contains("mem_a"), "{joined}");
            assert!(all.iter().any(|t| t == "Keep it"), "{joined}");
            assert!(all.iter().any(|t| t == "Forget it"), "{joined}");
            let before = people::memories(&open_store()).unwrap();
            assert_eq!(before["memories"][0], c, "the original still stands before a click");
            let proposal = before["memories"][1]["memoryId"].as_str().unwrap();
            let button = if accept { "keep" } else { "drop" };
            click_memory(&mut rt, &format!("memory-{button}-{proposal}"));
            assert!(rt.find("memory-waiting").is_none());
            drop(rt);

            let after = people::memories(&open_store()).unwrap();
            let reopened = render_saved();
            assert!(reopened.find("memory-waiting").is_none());
            assert_eq!(reopened.find("memory-restore-mem_c").is_some(), accept);
            if accept {
                assert_eq!(after["memories"], json!([]));
                assert_eq!(after["forgotten"][0]["memory"], c);
                assert_eq!(after["forgotten"][0]["forgottenBy"]["name"], "Wren");
            } else {
                assert_eq!(after["memories"], json!([c]));
                assert!(after["forgotten"].as_array().is_none_or(Vec::is_empty));
            }
        }
    }

    fn tidy_window(rows: Vec<Value>, mode: &str, offer: bool) -> Runtime<State> {
        let mut rt = Runtime::new(
            memory_window_state(rows, mode),
            super::super::view,
            (1320.0, 1450.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.update(|s, _| {
            let workspace = current_workspace_id(s).unwrap();
            for m in s.people_panel.memories["memories"].as_array_mut().unwrap() {
                m["workspaceId"] = json!(workspace);
            }
            if offer {
                s.engine = Some(Kind::Native);
                apply_team(s, vec![Teammate {
                    id: "tm_wren".into(), name: "Wren".into(), role: "Custom".into(),
                    runtime: Some("codex".into()), model: Some("synthetic-model".into()),
                    account: None, busy: false, runs_in: "ask".into(),
                    folder: s.home.folder_path.clone(),
                }]);
            }
        });
        rt.frame(0.05);
        rt
    }

    fn click_memory(rt: &mut Runtime<State>, key: &str) {
        // Let reflow and press motion land before reading the next button's hit box.
        for _ in 0..12 {
            rt.frame(0.05);
        }
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..12 {
            rt.frame(0.05);
        }
    }

    // case: once there is something to tidy, memory is on, and a teammate can be asked
    #[test]
    fn tidy_button_opens_the_teammate_menu_only_when_offered() {
        let a = kept("mem_a", "Deploys go out on Thursdays.");
        let b = kept("mem_b", "We deploy every Thursday.");
        let mut rt = tidy_window(vec![a.clone(), b.clone()], "auto", true);
        let before = rt.state.people_panel.memories.clone();
        assert!(texts(&rt).join("\n").contains("suggests merges and retirements; nothing changes until you keep it"));
        click_memory(&mut rt, "memory-tidy");
        let menu = texts(&rt).join("\n");
        assert!(menu.contains("Ask Wren"), "{menu}");
        // App.tsx:7966 `title: 'Tidy up with'`, which ContextMenu.tsx:320 says and does not draw:
        // `aria-label={state.title}`.
        assert_eq!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some("row-menu")).and_then(|e| e.label).as_deref(), Some("Tidy up with"));
        assert_eq!(rt.state.people_panel.memories, before);
        assert!(rt.state.flight.is_none(), "opening the chooser must not send");
        click_memory(&mut rt, "memory-tidy");
        // App.tsx:7957-7958: `if (rowMenu?.anchor === anchor) { setRowMenu(undefined)`.
        assert!(rt.state.row_menu.is_none(), "the second press closes the chooser");
        assert!(rt.find("row-menu").is_none(), "the closed chooser is not live");

        assert!(tidy_window(vec![a.clone()], "auto", true).find("memory-tidy").is_none());
        assert!(tidy_window(vec![a.clone(), b.clone()], "off", true).find("memory-tidy").is_none());
        assert!(tidy_window(vec![a.clone(), b.clone()], "auto", false).find("memory-tidy").is_none());

        let mut empty_team = tidy_window(vec![a.clone(), b.clone()], "auto", true);
        empty_team.update(|s, _| s.teammates.clear());
        empty_team.frame(0.05);
        click_memory(&mut empty_team, "memory-tidy");
        let menu = texts(&empty_team).join("\n");
        assert!(menu.contains("Add a teammate first"), "{menu}");
        assert!(menu.contains("A tidy pass is a teammate reading the memories."), "{menu}");

        let mut elsewhere = tidy_window(vec![a, b], "auto", true);
        elsewhere.update(|s, _| s.people_panel.memories["memories"][1]["workspaceId"] = json!("ws_other"));
        elsewhere.frame(0.05);
        assert!(elsewhere.find("memory-tidy").is_none());
    }

    // App.tsx:7961-7964: `x: box.left, y: box.bottom + 4`, the box being getBoundingClientRect's, so where the page is
    // scrolled to counts. It floats: nothing under the button moves.
    #[test]
    fn the_tidy_menu_hangs_from_its_button_wherever_the_page_is_scrolled_to() {
        let rows = (0..40).map(|i| kept(&format!("mem_{i}"), &format!("Deploy note {i}."))).collect();
        let mut rt = tidy_window(rows, "auto", true);
        let place = |rt: &Runtime<State>, key: &str| rt.elements().into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}")).rect;
        for _ in 0..12 { rt.frame(0.05); }
        let top = place(&rt, "memory-tidy");
        rt.wheel(top[0] - 40.0, top[1] + 200.0, -40.0);
        for _ in 0..12 { rt.frame(0.05); }
        let button = place(&rt, "memory-tidy");
        assert!((top[1] - button[1] - 40.0).abs() < 1.0, "the page scrolled: {top:?} {button:?}");
        let list = place(&rt, "memory-here-list");
        click_memory(&mut rt, "memory-tidy");
        let menu = rt.state.row_menu.as_ref().expect("the menu opened");
        assert!((menu.x - button[0]).abs() < 1.0 && (menu.y - (button[1] + button[3] + 4.0)).abs() < 1.0, "{} {} under {button:?}", menu.x, menu.y);
        assert_eq!(place(&rt, "memory-here-list"), list, "the memories stay where they were");
    }

    // App.tsx tidyMemory and the merge from a-tidy-pass-only-suggests.test.ts.
    #[test]
    fn asking_wren_starts_a_tidy_turn_and_only_merge_them_changes_kept_memory() {
        // Other window tests can install a process-wide browser host. Give this
        // fake Codex turn a fresh process so it never inherits that host.
        const ISOLATED: &str = "LOCUST_TEST_TIDY_PASS_IN_CHILD";
        if std::env::var_os(ISOLATED).is_none() {
            let test = "people_panel::memory_proposal_tests::asking_wren_starts_a_tidy_turn_and_only_merge_them_changes_kept_memory";
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture"])
                .env(ISOLATED, "1")
                .output()
                .expect("start the tidy window in its own process");
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed; 0 failed"),
                "tidy window child failed:\n{stdout}{}",
                String::from_utf8_lossy(&output.stderr),
            );
            return;
        }

        const PROMPT: &str = r#"Tidy this folder's team memory. Read .locust/memory.md -- every memory is listed there, with its id in square brackets at the end of its line.
Suggest at most 10 changes, and only ones you are sure of:
- merge two or more memories that say the same thing, as one sentence;
- retire a memory that is stale, superseded by another, or no longer true, and say why in plain words -- one marked "may be out of date" names a file that changed after it was written, so check that file, and one marked "not given to a teammate in N days" may no longer matter;
- rewrite a memory that is unclear or contradicts another, as the corrected sentence.
Change nothing yourself: every suggestion waits for the person, who keeps it or not. The ids are for the block only; the person reads your reasons, so write them without ids.
Say in a sentence or two what you found, then end your reply with a block in this form, one suggestion per line, each id exactly as the file shows it:

<locust-tidy>
merge mem_a mem_b :: the one sentence that replaces them
retire mem_c :: why it no longer holds
rewrite mem_d :: the corrected sentence
</locust-tidy>

Write the block in your reply itself -- not in a code block, a command or a file. If nothing needs tidying, say so and leave the block out."#;
        const FAKE: &str = r#"
import json, sys
def emit(**message):
    print(json.dumps(dict(jsonrpc='2.0', **message)), flush=True)
def notify(method, **params):
    emit(method=method, params=dict(threadId='thread_tidy', **params))
for line in sys.stdin:
    msg = json.loads(line)
    method, p = msg.get('method'), msg.get('params', {})
    if 'id' not in msg:
        continue
    if method == 'thread/start':
        emit(id=msg['id'], result={'thread': {'id': 'thread_tidy'}})
    elif method == 'turn/start':
        assert p['model'] == 'synthetic-model', p
        assert sys.argv[1] in p['input'][0]['text'], p
        emit(id=msg['id'], result={'turn': {'id':'turn_tidy', 'status':'inProgress'}})
        notify('turn/started', turn={'id':'turn_tidy'})
        reply = 'Two records say the same thing.\n<locust-tidy>\nmerge mem_a mem_b :: Deploys go out every Thursday.\n</locust-tidy>'
        notify('item/agentMessage/delta', itemId='answer', delta=reply)
        notify('item/completed', item={'id':'answer', 'type':'agentMessage', 'text':reply})
        notify('turn/completed', turn={'id':'turn_tidy', 'status':'completed'})
    elif method == 'initialize' or method == 'config/read':
        emit(id=msg['id'], result={'config': {}})
    else:
        raise AssertionError(msg)
"#;
        struct Temp(std::path::PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = Temp(std::env::temp_dir().join(format!(
            "locust-tidy-button-{}-{}",
            std::process::id(), locust_core::invariants::unique_nanos()
        )));
        let folder = root.0.join("shop");
        std::fs::create_dir_all(&folder).unwrap();
        let folder = folder.canonicalize().unwrap();
        let other_folder = root.0.join("wrens-usual-folder");
        std::fs::create_dir_all(&other_folder).unwrap();
        let store = locust_core::store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
        let _hook = native::hooks::install(
            store.clone(),
            Some(("python3".into(), vec!["-c".into(), FAKE.into(), PROMPT.into()])),
        );
        let mut a = kept("mem_a", "Deploys go out on Thursdays.");
        let mut b = kept("mem_b", "We deploy every Thursday.");
        let workspace_id = people::workspace_id(&folder);
        a["workspaceId"] = json!(workspace_id);
        b["workspaceId"] = json!(workspace_id);
        let initial = json!({"schemaVersion":1,"memories":[a,b]});
        store.save_json("memories.json", &initial).unwrap();
        store.save_json("teammates.json", &json!({
            "schemaVersion": 1,
            "teammates": [{"teammateId":"tm_wren","name":"Wren","role":"Custom"}],
            "missionOwners": {},
            "settings": {"memoryMode":"auto"}
        })).unwrap();
        let mut rt = tidy_window(vec![a.clone(), b.clone()], "auto", true);
        rt.update(|s, _| {
            s.data = Some(store.clone());
            s.engine = Some(Kind::Native);
            s.home.folder_path = Some(folder.to_string_lossy().into_owned());
            s.people_panel.memories = initial.clone();
            let wren = s.teammates.iter_mut().find(|t| t.id == "tm_wren").unwrap();
            wren.folder = Some(other_folder.to_string_lossy().into_owned());
            let mut mira = wren.clone();
            mira.id = "tm_mira".into();
            mira.name = "Mira".into();
            mira.model = Some("not-wrens-model".into());
            s.teammates.insert(0, mira);
            s.selected = 0;
            s.conversations.insert("tm_wren".into(), Conversation {
                conversation_id: Some("wren-already-has-a-thread".into()),
                ..Default::default()
            });
        });
        rt.frame(0.05);
        assert_eq!(rt.state.teammates[rt.state.selected].id, "tm_mira");
        click_memory(&mut rt, "memory-tidy");
        assert_eq!(people::memories(&store).unwrap()["memories"], json!([a,b]));
        // A row of the window's one menu (App.tsx:7961-7972), which ContextMenu.tsx knows by its words.
        click_memory(&mut rt, "row-menu-item-ask-wren");
        let flight = rt.state.flight.as_ref().expect("Ask Wren must start a turn");
        assert_eq!(flight.teammate_id, "tm_wren");
        assert_eq!(rt.state.teammates[rt.state.selected].id, "tm_wren");
        assert_eq!(flight.conversation_id, None, "tidy starts a fresh conversation");
        assert!(!crate::pages::is(&rt.state, crate::pages::Page::Team));

        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        let proposal_id = loop {
            let file = people::memories(&store).unwrap();
            let rows = file["memories"].as_array().unwrap();
            if let Some(proposal) = rows.iter().find(|row| row["status"] == "proposed") {
                assert_eq!(proposal["merges"], json!(["mem_a","mem_b"]));
                assert_eq!(proposal["text"], "Deploys go out every Thursday.");
                assert_eq!(proposal["by"]["name"], "Wren");
                let kept: Vec<_> = rows.iter().filter(|row| row["status"] == "kept")
                    .map(|row| row["text"].as_str().unwrap()).collect();
                assert_eq!(kept, ["Deploys go out on Thursdays.", "We deploy every Thursday."]);
                break proposal["memoryId"].as_str().unwrap().to_owned();
            }
            // The native engine writes proposals in its worker. Window poll
            // would install a browser host into this test process.
            if let Some(started) = rt.state.sending.take() {
                started.expect("start the fake Codex tidy turn");
            }
            assert!(std::time::Instant::now() < deadline, "Wren never proposed the merge");
            std::thread::sleep(Duration::from_millis(15));
        };
        rt.update(|s, _| { open(s); wait_for_profile_test(s); });
        rt.frame(0.3);
        let key = format!("memory-keep-{proposal_id}");
        assert!(texts(&rt).iter().any(|words| words == "Merge them"));
        click_memory(&mut rt, &key);
        let file = people::memories(&store).unwrap();
        let kept: Vec<_> = file["memories"].as_array().unwrap().iter()
            .filter(|row| row["status"] == "kept").map(|row| row["text"].as_str().unwrap()).collect();
        assert_eq!(kept, ["Deploys go out every Thursday."]);
    }

    // case: says so outright past ${String(TIDY_NUDGE_AT)} memories
    #[test]
    fn tidy_button_only_nudges_past_sixty_memories() {
        let at_limit: Vec<Value> = (0..60)
            .map(|i| kept(&format!("mem_{i}"), &format!("Note number {i}.")))
            .collect();
        assert!(!texts(&tidy_window(at_limit.clone(), "auto", true)).join("\n").contains("memories here."));
        let mut past_limit = at_limit;
        past_limit.push(kept("mem_extra", "One more note."));
        assert!(texts(&tidy_window(past_limit, "auto", true)).join("\n").contains("61 memories here."));
    }

    // case: the card names the merge and the retirement for what they ask
    #[test]
    fn tidy_reply_card_names_both_pending_actions() {
        let a = kept("mem_a", "Deploys go out on Thursdays.");
        let b = kept("mem_b", "We deploy every Thursday.");
        let c = kept("mem_c", "The API is on port 3000.");
        let mut merge = kept("mem_m", "Deploys go out every Thursday.");
        merge["status"] = json!("proposed");
        merge["merges"] = json!(["mem_a", "mem_b"]);
        merge["by"] = json!({"name":"Wren"});
        merge["missionId"] = json!("mission_tidy");
        let mut retire = kept("mem_r", "The API is on port 3000.");
        retire["status"] = json!("proposed");
        retire["forgets"] = json!("mem_c");
        retire["by"] = json!({"name":"Wren"});
        retire["missionId"] = json!("mission_tidy");
        let mut s = State::default();
        s.people_panel.memories = json!({"memories":[a,b,c,merge,retire]});
        let mut rt = Runtime::new(
            s,
            |s, _| crate::memory_card::view(s, Some("mission_tidy"), &Palette::new(true))
                .expect("the tidy turn has a memory card"),
            (900.0, 320.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(texts(&rt).join("\n").contains(
            "Wren wants to forget 1 thing and wants to merge 1 set of memories — answer it on the Memory screen"
        ));
    }

    // case: the notice counts the suggestions and says which could not be made
    #[test]
    fn tidy_notice_counts_pending_suggestions_and_explains_refusals() {
        let mut waiting = kept("mem_m", "Deploys go out every Thursday.");
        waiting["status"] = json!("proposed");
        let mut rt = render(vec![waiting], "auto");
        rt.update(|s, _| heard_memory_changed(s, &people::MemoryChanged {
            by: "Wren".into(),
            proposed_tidy: 2,
            tidy_refused: vec!["A suggestion to forget a memory named one this folder does not keep.".into()],
            ..Default::default()
        }));
        rt.frame(0.05);
        assert!(texts(&rt).join("\n").contains(
            "Wren suggested 2 changes to memory, waiting below. 1 could not be made: A suggestion to forget a memory named one this folder does not keep."
        ));
    }

    // a-tidy-pass-is-answered-in-one-press.test.tsx
    #[test]
    fn keep_all_is_offered_for_two_or_more_waiting_and_suggestions_wear_mark_not_switch() {
        let a = kept("mem_a", "Deploys go out on Thursdays.");
        let b = kept("mem_b", "We deploy every Thursday.");
        let c = kept("mem_c", "The API is on port 3000.");
        let merge = json!({
            "memoryId": "mem_m",
            "text": "Deploys go out every Thursday.",
            "status": "proposed",
            "merges": ["mem_a", "mem_b"],
            "by": { "name": "Wren" },
            "scope": "workspace",
            "workspaceName": "shop",
            "createdAt": "2026-09-01T10:00:00.000Z"
        });
        let retire = json!({
            "memoryId": "mem_r",
            "text": "The API is on port 3000.",
            "status": "proposed",
            "forgets": "mem_c",
            "reason": "the API moved to 3001",
            "by": { "name": "Wren" },
            "scope": "workspace",
            "workspaceName": "shop",
            "createdAt": "2026-09-01T10:00:00.000Z"
        });

        let one = render(vec![a.clone(), b.clone(), c.clone(), merge.clone()], "auto");
        assert!(!texts(&one).join("\n").contains("Keep all"));

        let two = render(vec![a, b, c, merge, retire], "auto");
        let joined = texts(&two).join("\n");
        assert!(texts(&two).iter().any(|t| t == "Keep all 2"), "{joined}");
        assert!(joined.contains("Anything you keep can be put back."), "{joined}");

        let switches = two.elements().into_iter().filter(|e| e.role == "switch").count();
        assert_eq!(switches, 3, "only kept memories wear switches");
        assert!(two.find("memory-suggested-mem_m").is_some());
        assert!(two.find("memory-suggested-mem_r").is_some());
    }

    // a-memory-shows-what-it-said-before.test.tsx
    #[test]
    fn a_rewritten_memory_shows_what_it_said_before_when_it_changed_and_put_it_back() {
        let mut rewritten = kept("mem_1", "Orb suite: 31/31 passing.");
        rewritten["previousText"] = json!("Orb suite: 29/31, two flaky.");
        rewritten["updatedAt"] = json!("2026-09-24T05:00:00.000Z");
        let rt = render(vec![rewritten], "auto");
        let all = texts(&rt);
        let joined = all.join("\n");
        assert!(all.iter().any(|t| t == "Was: Orb suite: 29/31, two flaky."), "{joined}");
        assert!(all.iter().any(|t| t == "Put it back"), "{joined}");
        let expected_when = format!("changed {}", crate::memory_card::when_short("2026-09-24T05:00:00.000Z"));
        assert!(joined.contains(&expected_when), "expected {expected_when} in {joined}");

        let plain = render(vec![kept("mem_1", "Orb suite: 31/31 passing.")], "auto");
        let plain_joined = texts(&plain).join("\n");
        assert!(!plain_joined.contains("Was: "), "{plain_joined}");
        assert!(!plain_joined.contains("Put it back"), "{plain_joined}");
        assert!(!plain_joined.contains("changed "), "{plain_joined}");
    }

    // MemoryScreen.tsx draws "Was:" only when the earlier words differ from the ones kept now.
    #[test]
    fn a_memory_put_back_to_its_old_words_shows_nothing_extra() {
        let mut same = kept("mem_1", "Orb suite: 31/31 passing.");
        same["previousText"] = json!("Orb suite: 31/31 passing.");
        let joined = texts(&render(vec![same], "auto")).join("\n");
        assert!(!joined.contains("Was: "), "{joined}");
        assert!(!joined.contains("Put it back"), "{joined}");
    }

    // a-tidy-pass-is-answered-in-one-press.test.tsx: the press itself keeps every waiting memory.
    #[test]
    fn keep_all_pressed_keeps_every_waiting_memory() {
        let root = std::env::temp_dir().join(format!(
            "locust-keep-all-{}-{}",
            std::process::id(),
            locust_core::invariants::unique_nanos()
        ));
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let waiting = |id: &str, text: &str| {
            let mut m = kept(id, text);
            m["status"] = json!("proposed");
            m["name"] = json!(id);
            m
        };
        let rows = vec![waiting("mem_a", "Deploys go out on Fridays."), waiting("mem_b", "Tests run before a push.")];
        store
            .save_json("memories.json", &json!({ "schemaVersion": 1, "memories": rows.clone() }))
            .unwrap();
        let mut rt = render(rows, "ask");
        rt.update(|s, _| s.data = Some(store.clone()));
        rt.frame(0.0);
        let (x, y) = rt.find("memory-keep-all").expect("Keep all 2 is offered");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.1);
        let file = people::memories(&store).unwrap();
        let statuses: Vec<&str> = file["memories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["status"].as_str().unwrap_or("kept"))
            .collect();
        assert_eq!(statuses.len(), 2, "{file}");
        assert!(statuses.iter().all(|s| *s != "proposed"), "{file}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
#[cfg(test)]
#[path = "memory_screen_round_tests.rs"]
mod memory_screen_round_tests;
#[cfg(test)]
#[path = "memory_screen_ported_tests.rs"]
mod memory_screen_ported_tests;
#[cfg(test)]
#[path = "memory_screen_team2_tests.rs"]
mod memory_screen_team2_tests;

#[cfg(test)]
#[path = "team_screen_team2_tests.rs"]
mod team_screen_team2_tests;

#[cfg(test)]
#[path = "mode_registers_tests.rs"]
mod mode_registers_tests;

#[cfg(test)]
#[path = "titles_as_drawn_tests.rs"]
mod titles_as_drawn_tests;

#[cfg(test)]
#[path = "a_teammate_named_like_an_agent_tests.rs"]
mod a_teammate_named_like_an_agent_tests;

#[cfg(test)]
#[path = "proposed_change_tests.rs"]
mod proposed_change_tests;

#[cfg(test)]
#[path = "team_card_words_tests.rs"]
mod team_card_words_tests;

#[cfg(test)]
#[path = "team_last_run_tests.rs"]
mod team_last_run_tests;

#[cfg(test)]
#[path = "first_hour_teammate_model_tests.rs"]
mod first_hour_teammate_model_tests;

#[cfg(test)]
#[path = "new_teammate_dialog_ported_tests.rs"]
mod new_teammate_dialog_ported_tests;

#[cfg(test)]
#[path = "try_saved_rule_tests.rs"]
mod try_saved_rule_tests;

#[cfg(test)]
#[path = "saved_approval_settings_tests.rs"]
mod saved_approval_settings_tests;

#[cfg(test)]
#[path = "team_screen_port_tests.rs"]
mod team_screen_port_tests;

#[cfg(test)]
#[path = "saved_rule_length_tests.rs"]
mod saved_rule_length_tests;

#[cfg(test)]
mod teammate_redraw_tests {
    use super::*;
    use rune::{ElementInfo, Env, Runtime};

    fn form(dark: bool, setup: impl FnOnce(&mut State)) -> Runtime<State> {
        let mut state = State::default();
        crate::team_scene(&mut state);
        state.people_panel.team = json!({"teammates": []});
        edit(&mut state, None);
        state.people_panel.fields[0] = field("Ada");
        setup(&mut state);
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let mut rt = Runtime::with_text(state, |s, cx| {
            col().w_full().h_full().items_start().child(edit_form(s, &Palette::new(cx.system_dark())))
        }, (900.0, 2500.0), Env::new(dark, 1.0), fonts);
        rt.frame(0.0);
        rt
    }

    fn node(rt: &Runtime<State>, key: &str) -> ElementInfo {
        rt.elements().into_iter().find(|n| !n.exiting && n.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no drawn {key}"))
    }

    fn click(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no clickable {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    fn land_lessons(rt: &mut Runtime<State>) {
        rt.update(|s, _| { wait_for_lessons_test(s); });
        rt.frame(0.05);
    }

    // case: App.tsx:11744 supplies saved lessons to NewTeammateDialog.tsx:1010–1016.
    #[test]
    fn job131_teammate_form_draws_from_the_loaded_lessons() {
        let root = std::env::temp_dir().join(format!("draw-lessons-{}", locust_core::invariants::unique_nanos()));
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let team = json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren","role":"Coding"}]});
        store.save_json("teammates.json", &team).unwrap();
        let lesson = locust_core::tune_lesson_store::add(&store, locust_core::tune_lesson_store::NewTuneLesson {
            teammate_id: "tm_wren", compare_id: "cmp_wren",
            lesson: &locust_core::tune::TuneLessonDraft {
                when: "reviewing patches".into(), r#do: "check the callers".into(), because: "the tune found an omitted caller".into(),
                confidence: locust_core::tune::TuneLessonConfidence::Low,
            },
        }).unwrap();
        let key = format!("team-lesson-remove-{}", lesson.lesson_id);
        let mut rt = Box::new(form(true, |s| {
            s.data = Some(store.clone());
            s.people_panel.team = team;
            crate::pages::show(s, crate::pages::Page::Team);
            edit(s, Some("tm_wren"));
        }));
        land_lessons(&mut rt);
        node(&rt, &key);
        assert_eq!(rt.state.people_panel.lessons.reads, 1);
        assert!(locust_core::tune_lesson_store::remove(&store, &lesson.lesson_id).is_ok());
        for _ in 0..3 {
            rt.update(|_, _| {});
            rt.frame(0.05);
            assert!(rt.elements().iter().any(|n| !n.exiting && n.key.as_deref() == Some(key.as_str())),
                "drawing must not reread tune lessons before refresh");
            assert_eq!(rt.state.people_panel.lessons.reads, 1);
        }
        rt.update(|s, _| { poll(s); });
        land_lessons(&mut rt);
        assert!(!rt.elements().iter().any(|n| !n.exiting && n.key.as_deref() == Some(key.as_str())),
            "an external Remove is seen on poll");
        assert_eq!(rt.state.people_panel.lessons.reads, 2);
        rt.update(|s, _| { poll(s); });
        land_lessons(&mut rt);
        assert_eq!(rt.state.people_panel.lessons.reads, 2, "a stable poll does not read again");
        let _ = std::fs::remove_dir_all(root);
    }

    /// A lesson's Remove takes its row away at the press, before the list is read again.
    #[test]
    fn a_removed_lesson_leaves_the_form_before_the_lessons_are_read_again() {
        use std::sync::{Arc, Mutex, mpsc};
        let root = std::env::temp_dir().join(format!("removed-lesson-{}", locust_core::invariants::unique_nanos()));
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let team = json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren","role":"Coding"}]});
        store.save_json("teammates.json", &team).unwrap();
        // The store keeps one lesson per comparison.
        let keys = [("cmp_patches", "reviewing patches"), ("cmp_tests", "writing tests")].map(|(compare_id, when)| {
            let lesson = locust_core::tune_lesson_store::add(&store, locust_core::tune_lesson_store::NewTuneLesson {
                teammate_id: "tm_wren", compare_id,
                lesson: &locust_core::tune::TuneLessonDraft {
                    when: when.into(), r#do: "check the callers".into(), because: "a prior tune".into(),
                    confidence: locust_core::tune::TuneLessonConfidence::Low,
                },
            }).unwrap();
            format!("team-lesson-remove-{}", lesson.lesson_id)
        });
        let mut rt = Box::new(form(true, |s| {
            s.data = Some(store.clone());
            s.people_panel.team = team;
            crate::pages::show(s, crate::pages::Page::Team);
            edit(s, Some("tm_wren"));
        }));
        land_lessons(&mut rt);
        let (release, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        rt.update(|s, _| s.people_panel.lesson_gate = Some(Arc::new(move || {
            let _ = held.lock().unwrap().recv_timeout(Duration::from_secs(30));
        })));
        // The successful removal takes its own row away. The profile
        // reload (team, memories, roster and routines) may still be held.
        let (profile_release, profile_held) = mpsc::channel::<()>();
        let profile_held = Mutex::new(profile_held);
        let (profile_entered, profile_started) = mpsc::channel();
        rt.state.people_panel.read_gate = Some(Arc::new(move || {
            let _ = profile_entered.send(());
            let _ = profile_held.lock().unwrap().recv_timeout(Duration::from_secs(30));
        }));
        click(&mut rt, &keys[0]);
        rt.frame(0.05);
        assert!(matches!(rt.state.people_panel.read_kind, Some(ReadKind::Full)), "the press must hand the full profile reload to its worker");
        profile_started.recv_timeout(Duration::from_secs(30)).unwrap();
        let shown = |rt: &Runtime<State>, key: &str| rt.elements().iter().any(|n| !n.exiting && n.key.as_deref() == Some(key));
        assert!(rt.state.people_panel.lesson_job.is_pending(), "the new read is still held");
        assert!(!shown(&rt, &keys[0]) && shown(&rt, &keys[1]), "only the removed lesson's row goes");
        drop(release);
        drop(profile_release);
        rt.state.people_panel.read_gate = None;
        wait_for_profile_test(&mut rt.state);
        rt.state.people_panel.lesson_gate = None;
        land_lessons(&mut rt);
        assert!(!shown(&rt, &keys[0]) && shown(&rt, &keys[1]));
        let _ = std::fs::remove_dir_all(root);
    }

    // App.tsx:11744 and NewTeammateDialog.tsx:1010–1016 consume held lesson
    // data. A delayed or unreadable update never replaces a known list.
    #[test]
    fn job217_edit_lessons_poll_keeps_drawn_rows_while_held_and_unknown() {
        use std::sync::{Arc, Mutex, mpsc};
        let root = std::env::temp_dir().join(format!("held-lessons-{}", locust_core::invariants::unique_nanos()));
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let team = json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren","role":"Coding"},{"teammateId":"tm_fern","name":"Fern","role":"Coding"}]});
        store.save_json("teammates.json", &team).unwrap();
        let lesson = locust_core::tune_lesson_store::add(&store, locust_core::tune_lesson_store::NewTuneLesson {
            teammate_id: "tm_wren", compare_id: "cmp_wren",
            lesson: &locust_core::tune::TuneLessonDraft {
                when: "reviewing patches".into(), r#do: "check the callers".into(), because: "a prior tune".into(),
                confidence: locust_core::tune::TuneLessonConfidence::Low,
            },
        }).unwrap();
        let key = format!("team-lesson-remove-{}", lesson.lesson_id);
        let mut rt = Box::new(form(true, |s| {
            s.data = Some(store.clone());
            s.people_panel.team = team;
            crate::pages::show(s, crate::pages::Page::Team);
            edit(s, Some("tm_wren"));
        }));
        land_lessons(&mut rt);
        node(&rt, &key);
        let (entered, started) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        let caller = std::thread::current().id();
        // Corruption is an unknown answer, not a successful empty list.
        std::fs::write(store.root().join("tune-lessons.json"), b"broken").unwrap();
        rt.update(|s, _| {
            s.people_panel.lesson_gate = Some(Arc::new(move || {
                assert_ne!(caller, std::thread::current().id());
                entered.send(()).unwrap();
                held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            }));
            refresh_edit_lessons(s);
        });
        started.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.invalidate();
        rt.frame(0.05);
        node(&rt, &key);
        release.send(()).unwrap();
        rt.state.people_panel.lesson_gate = None;
        land_lessons(&mut rt);
        node(&rt, &key);
        rt.update(|s, _| edit(s, Some("tm_fern")));
        land_lessons(&mut rt);
        assert!(!rt.elements().iter().any(|n| !n.exiting && n.key.as_deref() == Some(key.as_str())));
        let _ = std::fs::remove_dir_all(root);
    }

    // case: NewTeammateDialog.tsx:509–511; shell.css:11248–11254 — the first note has 1.5 leading.
    #[test]
    fn the_first_teammate_note_uses_the_electron_line_height() {
        let css = include_str!("../../../desktop/src/renderer/src/shell.css");
        // The shared default precedes this dialog rule; do not match the suffix
        // of a more specific selector that only sets an inset.
        let rule = css.split_once("\n.lc-dialog__note {").unwrap().1.split_once('}').unwrap().0;
        let leading: f32 = rule.split_once("line-height: ").unwrap().1.split_once(';').unwrap().0.parse().unwrap();
        assert_eq!(leading, 1.5);
        assert!(rule.contains("text-wrap: pretty;"));
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            let rt = form(dark, |_| {});
            let note = node(&rt, "team-dialog-note");
            assert!(note.text.as_deref().unwrap().ends_with("It grants no new access."));
            assert!((note.rect[3] - 13.0 * leading).abs() < 0.05,
                "the wide note takes one measured 13px x 1.5 line: {note:?}");
        }
    }

    // case: NewTeammateDialog.tsx:517–532; shell.css:10846–10862 — Name stays one line and takes the soft focus edge.
    #[test]
    fn the_name_field_refuses_line_breaks_and_uses_the_shared_neutral_focus() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            let mut rt = form(dark, |s| s.people_panel.fields[0] = field(""));
            click(&mut rt, "person-field-0");
            assert!(node(&rt, "person-field-0").focused);
            rt.paste("Ada\nLovelace");
            rt.frame(0.0);
            let name = &rt.state.people_panel.fields[0].text;
            assert!(name.starts_with("Ada") && !name.contains('\n'), "single-line Name paste: {name:?}");
            rt.paste("a".repeat(45));
            rt.frame(0.0);
            assert_eq!(rt.state.people_panel.fields[0].text.encode_utf16().count(), 40, "browser maxLength");
            let l = crate::look::controls::Look::new(dark);
            for (width, token) in [(1.0, "focus-edge"), (3.0, "focus-glow")] {
                assert!(rt.instances.iter().any(|i| i.fill == [0.0; 4] && i.params[0] == width && i.border == l.c(token).premul(1.0)),
                    "focused Name paints the {token} in dark={dark}");
            }
        }
    }

    // case: NewTeammateDialog.tsx:580–589; accountName in renderer/src/agentAccounts.ts:28.
    #[test]
    fn model_change_expands_in_place_then_cancel_preserves_the_draft_and_other_picker() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let mut rt = form(true, |s| {
            s.engine = Some(Kind::Native);
            s.demo = true;
            s.people_panel.route_changed = true;
            s.people_panel.fields[3] = field("claude");
            s.people_panel.fields[4] = field("sonnet");
            s.people_panel.account = Some("account_gone".into());
        });
        assert_eq!(node(&rt, "team-model-account").text.as_deref(), Some("Removed account · "));
        assert_eq!(node(&rt, "team-model-change").expanded, Some(false));
        click(&mut rt, "team-model-change");
        assert_eq!(node(&rt, "team-model-change").expanded, Some(true));
        assert!(rt.find("model-menu").is_some(), "the row mounts its inline picker beneath it");
        rt.update(|s, _| s.model_menu = Some("another-owner".into()));
        click(&mut rt, "team-model-change");
        assert_eq!(node(&rt, "team-model-change").expanded, Some(false));
        assert!(rt.find("model-menu").is_none());
        assert_eq!(rt.state.model_menu.as_deref(), Some("another-owner"), "Cancel did not open or replace another picker's request");
        assert_eq!(rt.state.people_panel.account.as_deref(), Some("account_gone"));
    }

    // case: NewTeammateDialog.tsx:378–384,1104–1116 — the closed form cannot accept a queued Create press.
    #[test]
    fn a_create_press_on_the_closed_teammate_draft_never_reaches_the_store() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let mut rt = form(true, |s| s.data = None);
        let (x, y) = rt.find("team-save").expect("valid draft draws the real Create button");
        rt.pointer_down(x, y);
        rt.state.people_panel.form_open = false;
        rt.pointer_up(x, y);
        rt.frame(0.0);
        // This fixture's missing store reliably returns an error if a stale press tries to save.
        assert!(rt.state.people_panel.error.is_empty(), "the closed draft reached the missing store");
    }

    // case: shell.css:10753–10783; tokens.css:599–602 — the real closing control's hover and pressed wash.
    #[test]
    fn the_teammate_close_paints_its_motion_then_goes_idle() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            // Isolate the same production builder, so the animated preview bot cannot obscure control wake counts.
            let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            let mut rt = Runtime::with_text(State::default(), |_, cx| col().padding(10.0).items_start()
                .child(teammate_dialog_close(&crate::look::controls::Look::new(cx.system_dark()))),
                (120.0, 100.0), Env::new(dark, 1.0), fonts);
            rt.frame(0.0);
            assert!(!rt.frame(0.0), "close is initially at rest");
            let (x, y) = rt.find("team-dialog-close").unwrap();
            rt.pointer_move(x, y);
            rt.frame(0.0);
            assert!(rt.frame(0.04), "close needs a halfway hover frame");
            let half = node(&rt, "team-dialog-close").hover;
            assert!(half > 0.0 && half < 1.0, "interpolated hover: {half}");
            rt.frame(0.15);
            assert_eq!(node(&rt, "team-dialog-close").hover, 1.0);
            assert!(!rt.frame(0.0), "finished hover is at rest");
            rt.pointer_down(x, y);
            rt.frame(0.0);
            assert!(node(&rt, "team-dialog-close").press > 0.0);
            rt.pointer_up(x + 80.0, y + 60.0);
            rt.frame(0.0);
            assert!(rt.frame(0.04), "release needs a halfway frame");
            rt.frame(0.2);
            let close = node(&rt, "team-dialog-close");
            assert_eq!((close.hover, close.press), (0.0, 0.0));
            assert!(!rt.frame(0.0), "finished release and exit request no frames");
        }
    }
}

#[cfg(test)]
#[path = "job101_memory_screen_tests.rs"]
mod job101_memory_screen_tests;

#[cfg(test)]
#[path = "share_team_card_tests.rs"]
mod share_team_card_tests;

#[cfg(test)]
#[path = "job170_chrome_tests.rs"]
mod job170_chrome_tests;

#[cfg(test)]
#[path = "people_panel_sign_ins_tests.rs"]
mod people_panel_sign_ins_tests;

#[cfg(test)]
#[path = "people_read_job216_tests.rs"]
mod people_read_job216_tests;
