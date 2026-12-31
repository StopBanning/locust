use super::*;
use serde_json::{Value, json};
use rune::TextStyle;
use std::path::PathBuf;
pub(super) struct InputDraft {
    pub key: TextEdit,
    pub label: TextEdit,
    pub kind: String,
    pub required: bool,
    pub options: TextEdit,
    pub default_val: TextEdit,
}

pub(super) struct RunDialogState {
    pub routine_id: String,
    pub routine_name: String,
    pub routine: Value,
    pub inputs: Vec<locust_core::routine_inputs::RoutineInput>,
    pub values: Vec<TextEdit>,
    pub error: String,
    /// Identity of the request that owns this particular open dialog.
    pending: Option<std::sync::Arc<()>>,
}

pub(super) struct ImportPreviewState {
    pub preview: locust_core::routine_io::RoutineImportPreview,
    /// Who it is given to: empty until the person chooses (RoutineImportDialog asks, never guesses).
    pub teammate_id: String,
    pub error: String,
    /// A starter routine Locust ships, added rather than imported (0.615).
    pub from_template: bool,
}

pub(super) struct ExportDialogState {
    pub routine: Value,
    pub paths: Vec<String>,
}

#[derive(Clone, PartialEq)]
struct ShelfScope {
    root: PathBuf,
    electron: PathBuf,
    recent: Vec<locust_core::engine::ConversationRow>,
}
impl ShelfScope {
    fn current(s: &State) -> Option<Self> {
        let store = s.data.as_ref()?;
        let recent = locust_core::routine_draft::savable_conversations(&s.recent, locust_core::routine_draft::SAVABLE_SHOWN)
            .into_iter().cloned().collect();
        Some(Self { root: store.root().to_owned(), electron: store.electron().to_owned(), recent })
    }
}
pub(super) struct ShelfRead {
    scope: ShelfScope,
    revision: u64,
    read: TeamRoutineRead,
    savable: Option<Vec<SavableRow>>,
}
#[derive(Clone, PartialEq, Eq)]
enum WriteTarget {
    Save(u64),
    Remove(String),
}
enum WriteAction {
    Save(Value, u64),
    Remove(String),
}
/// Exactly the editable contents at the press, not cursor/focus state.
#[derive(PartialEq)]
struct EditorAtSave {
    entry: Value,
    fields: Vec<String>,
    once_time: String,
    steps: Vec<String>,
    schedule: Value,
    reads_only: Option<bool>,
    inputs: Vec<(String, String, String, bool, String, String)>,
}
impl EditorAtSave {
    fn capture(panel: &Panel) -> Self {
        Self {
            entry: panel.entry.clone(),
            fields: panel.fields.iter().map(|field| field.text.clone()).collect(),
            once_time: panel.once_time.text.clone(),
            steps: panel.steps.iter().map(|step| step.text.clone()).collect(),
            // Accessors may update the last-valid schedule cache during
            // focus synchronization without changing the person's text.
            schedule: schedule_for_save(panel),
            reads_only: panel.reads_only,
            inputs: panel.input_rows.iter().map(|row| (row.key.text.clone(), row.label.text.clone(),
                row.kind.clone(), row.required, row.options.text.clone(), row.default_val.text.clone())).collect(),
        }
    }
}
pub(super) struct WriteReceipt {
    scope: ShelfScope,
    target: WriteTarget,
    result: Result<(ShelfRead, Option<String>), String>,
}
pub(super) struct Panel {
    /// Process open time for closed-miss accounting (Electron `appOpenedAt`).
    pub opened_at: chrono::DateTime<chrono::Local>,
    pub reviewed: Option<String>,
    recovery_open: std::collections::HashSet<(String, String)>,
    recovery_busy: std::collections::HashSet<(String, String)>,
    recovery_error: std::collections::HashMap<(String, String), String>,
    pub file: Value,
    folder_receipt: Option<(PathBuf, PathBuf, Vec<locust_core::folders::KnownFolder>)>,
    label_read: Option<(FolderLabelScope, Latest<FolderLabels>)>,
    labels: Option<FolderLabels>,
    pub(super) read_revision: u64,
    pub(super) shelf_job: Latest<ShelfRead>,
    pub(super) write_job: Latest<WriteReceipt>,
    pub(super) copy_open_job: Latest<Result<(), String>>,
    copy_open_root: Option<(PathBuf, PathBuf)>,
    write_pending: Option<(ShelfScope, WriteTarget, u64, u64, Option<EditorAtSave>)>,
    editor_generation: u64,
    /// Changes when step slots shift within the current editor, independently of a Save receipt.
    step_slots_generation: u64,
    refresh_after_write: bool,
    #[cfg(test)]
    write_gate: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    #[cfg(test)]
    write_read_gate: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    #[cfg(test)]
    shelf_gate: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    #[cfg(test)]
    shelf_offer_gate: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    pub entry: Value,
    pub choose_runner: bool,
    /// The new shelf draft asks with the same Select as RoutineDialog.tsx:394–412.
    new_runner_prompt: bool,
    pub fields: Vec<TextEdit>,
    /// The time seat of a Once date/time entry; fields[1] is its date.
    once_time: TextEdit,
    pub steps: Vec<TextEdit>,
    pub schedule: Value,
    pub error: String,
    /// The runner and its host, made once a data folder is known (`createRoutineRunner` in Electron's main).
    pub engine: Option<Engine>,
    /// The last thing each routine's run said (its relay notices), and whether it needs the person.
    pub notices: std::collections::HashMap<String, (String, bool)>,
    /// Which routine each started turn belongs to, so a notice finds its card.
    pub missions: std::collections::HashMap<String, String>,
    /// What the last Keep, Discard or Run came to, when it was not a refusal.
    pub said: String,
    /// Discard confirms only the copy and surface where the first press was made.
    armed_discard: Option<(DiscardTarget, DiscardTime)>,
    #[cfg(test)]
    pub(super) discard_test_ms: u64,
    /// The routine whose Remove was pressed once and now asks "Remove for good?", and when (ArmedButton).
    pub armed_remove: Option<(String, std::time::Instant)>,
    /// The routine the Board's card opened, marked so the list brings it into view (AutomationsScreen `focusRoutineId`).
    pub focus: Option<String>,
    pub cadence: Cadence,
    pub io: locust_core::routine_io::RoutineIO,
    pub input_rows: Vec<InputDraft>,
    pub run_dialog: Option<RunDialogState>,
    pending_input_runs: usize,
    #[cfg(test)]
    run_inputs_stand_in: Option<std::sync::Arc<dyn Fn(&str, &Value) -> Result<(), String> + Send + Sync>>,
    pub import_preview: Option<ImportPreviewState>,
    pub export_dialog: Option<ExportDialogState>,
    pub templates_open: bool,
    /// The routine opened in the editor was a chain with a checker (RoutineDialog `canHandOff`, read from the hand-offs it
    /// opened with): its step choices show even for one teammate on their own.
    pub opened_as_chain: bool,
    pub hook_state: Option<(String, locust_core::routine_hooks::RoutineHookState)>,
    pub hook_copied: bool,
    pub hook_busy: bool,
    pub hook_pending: std::sync::Arc<std::sync::Mutex<Option<(String, locust_core::routine_hooks::RoutineHookState)>>>,
    /// What a run of the routine open in the editor may do (RoutineDialog, 0.530): Some(true) only reads, Some(false)
    /// changes files, None when its mode is not known (a routine not saved yet), and then nothing is said about it.
    pub reads_only: Option<bool>,
    /// The same, as saved: a choice left where it was keeps the saved mode exactly.
    pub saved_reads_only: Option<bool>,
    /// The check command of the folder the routine runs in (Settings > Project folder), read when the editor opens;
    /// None when the folder has none, and then "Keep going until the check passes" cannot be chosen.
    pub check_command: Option<String>,
    /// The finished conversations an empty shelf offers to save (savableConversations.ts), read when the shelf loads.
    pub savable: Vec<SavableRow>,
    /// How a finished conversation is read back from the ledger; tests hand it their own turns.
    pub read_saved: fn(&str) -> Option<locust_core::routine_draft::Saved>,
    /// Opens the save-as-routine editor from the shelf's offer row; None when the screen cannot open the dialog.
    pub save_from_shelf: Option<fn(&mut State, &str)>,
    /// The editor holds a draft from a conversation with more turns than a routine can hold.
    pub truncated: bool,
    /// True when the editor is drawn for a remote browser session: the hook link stays on this computer.
    pub remote_browser: bool,
}
/// A finished conversation on the shelf: its row, and what reading it back gave (None when it could not be read).
#[derive(Clone)]
pub(super) struct SavableRow {
    pub row: locust_core::engine::ConversationRow,
    pub saved: Option<locust_core::routine_draft::Saved>,
}
/// How often the window looks: the schedule (Electron: once a minute), the watched folders (`POLL_MS`), and the
/// ends of the steps it follows. Tests set them to zero rather than waiting.
#[derive(Clone, Copy)]
pub(super) struct Cadence {
    pub tick: Duration,
    pub watch: Duration,
    pub ended: Duration,
}
impl Default for Cadence {
    fn default() -> Self {
        Self { tick: Duration::from_secs(60), watch: Duration::from_millis(locust_core::routine_files::POLL_MS as u64), ended: Duration::from_secs(1) }
    }
}
/// What a background run, decision or settle came to.
enum Answer {
    Said(String),
    Refused(String),
    /// The background look at the schedule failed. Nobody pressed anything, so it never replaces what a press was told.
    Behind(String),
    RunInputs { request: std::sync::Arc<()>, result: Result<(), String> },
    Recovery { key: (String, String), error: Option<String> },
}
pub(super) struct Engine {
    pub runner: std::sync::Arc<locust_core::routine_runner::RoutineRunner>,
    pub host: std::sync::Arc<locust_core::routine_host::LiveHost>,
    busy: std::sync::Arc<std::sync::atomic::AtomicBool>,
    answers: std::sync::Arc<std::sync::Mutex<Vec<Answer>>>,
    last_tick: Option<std::time::Instant>,
    last_watch: Option<std::time::Instant>,
    last_ended: Option<std::time::Instant>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            opened_at: chrono::Local::now(),
            reviewed: None,
            recovery_open: Default::default(),
            recovery_busy: Default::default(),
            recovery_error: Default::default(),
            file: Value::Null,
            folder_receipt: None,
            label_read: None,
            labels: None,
            read_revision: 0,
            shelf_job: Latest::default(),
            write_job: Latest::default().own_workers(),
            copy_open_job: Latest::default().own_workers(),
            copy_open_root: None,
            write_pending: None,
            editor_generation: 0,
            step_slots_generation: 0,
            refresh_after_write: false,
            #[cfg(test)]
            write_gate: None,
            #[cfg(test)]
            write_read_gate: None,
            #[cfg(test)]
            shelf_gate: None,
            #[cfg(test)]
            shelf_offer_gate: None,
            entry: Value::Null,
            choose_runner: false,
            new_runner_prompt: false,
            fields: Vec::new(),
            once_time: field(""),
            steps: Vec::new(),
            schedule: Value::Null,
            error: String::new(),
            engine: None,
            notices: Default::default(),
            missions: Default::default(),
            said: String::new(),
            armed_discard: None,
            #[cfg(test)]
            discard_test_ms: 0,
            armed_remove: None,
            focus: None,
            cadence: Cadence::default(),
            io: locust_core::routine_io::RoutineIO::new(),
            input_rows: Vec::new(),
            run_dialog: None,
            pending_input_runs: 0,
            #[cfg(test)]
            run_inputs_stand_in: None,
            import_preview: None,
            export_dialog: None,
            templates_open: false,
            opened_as_chain: false,
            hook_state: None,
            hook_copied: false,
            hook_busy: false,
            hook_pending: Default::default(),
            reads_only: None,
            saved_reads_only: None,
            check_command: None,
            savable: Vec::new(),
            read_saved: locust_core::routine_draft::read_saved,
            save_from_shelf: Some(save_conversation_from_shelf),
            truncated: false,
            remote_browser: false,
        }
    }
}
fn limited_field(t: &str, units: usize) -> TextEdit {
    field(t).html_input_max_length(units)
}

fn step_field(t: &str) -> TextEdit {
    let mut e = field(t);
    e.begin_textarea_resize();
    e
}
fn field(t: &str) -> TextEdit {
    let mut e = TextEdit::default();
    e.replace_text(t);
    e
}
// Team reads the same saved file as Routines (Screens.tsx:850–895), not transient run notices.
pub(super) fn reload_file(s: &mut State) {
    reload(s);
}

// Team mounts only the saved routine cards (Screens.tsx:850–895). Its
// profile worker uses the same file/read and guarded landing, without
// consulting every offer in the separate Routines shelf.
pub(super) struct TeamRoutineRead {
    file: Result<Value, String>,
    names: Vec<crate::org::RoutineName>,
    folders: Option<(PathBuf, PathBuf, Vec<locust_core::folders::KnownFolder>)>,
}
pub(super) fn read_for_team(store: &crate::store::Store) -> TeamRoutineRead {
    TeamRoutineRead { file: crate::routines::list(store), names: crate::org::routine_names(store),
        // App.tsx:7460: use the complete remembered list, through the existing shelf/profile worker.
        folders: locust_core::folders::load(store).ok().map(|rows| (store.root().to_owned(), store.electron().to_owned(), rows)) }
}
fn land_folder_receipt(s: &mut State, receipt: Option<(PathBuf, PathBuf, Vec<locust_core::folders::KnownFolder>)>) {
    // A failed read does not replace the last known labels; another profile cannot borrow them.
    if let Some((root, electron, rows)) = receipt {
        if s.data.as_ref().is_some_and(|store| store.root() == root && store.electron() == electron) {
            s.routines.folder_receipt = Some((root, electron, rows));
        }
    }
}
pub(super) fn land_team_read(s: &mut State, revision: u64, read: TeamRoutineRead) {
    if s.routines.read_revision != revision { return; }
    land_folder_receipt(s, read.folders);
    land_file(s, read.file, Some(read.names));
}
fn land_file(s: &mut State, result: Result<Value, String>, names: Option<Vec<crate::org::RoutineName>>) {
    s.routines.read_revision = s.routines.read_revision.wrapping_add(1);
    match result {
        Ok(v) => {
            s.routines.file = v;
            if let Some(names) = names { s.org.routines = names; }
            if s.routines.armed_discard.as_ref().is_some_and(|(target, _)| !target.still_waiting(s)) {
                s.routines.armed_discard = None;
            }
            if s.routines.armed_remove.as_ref().is_some_and(|(id, _)| !can_remove(s, id)) {
                s.routines.armed_remove = None;
            }
        }
        Err(e) => s.routines.error = e,
    }
}
fn reload(s: &mut State) {
    let result = s.data.as_ref().ok_or("No native data folder".into()).and_then(crate::routines::list);
    let known = result.is_ok();
    land_file(s, result, None);
    s.routines.shelf_job.cancel();
    if known {
        // The sidebar, the header and the Board name routines from the same file: keep them with it.
        if let Some(store) = &s.data {
            s.org.routines = crate::org::routine_names(store);
        }
        // Only Routines draws these offers. A Team reload should not read
        // finished conversations that it will not draw.
        if crate::pages::is(s, crate::pages::Page::Routines) {
            request_shelf_refresh(s);
        }
    }
}

/// Routine-run updates already arrive through poll. Read the file and the
/// bounded set of offer ledgers away from the window, without a new timer.
fn request_shelf_refresh(s: &mut State) {
    if s.routines.write_pending.is_some() {
        s.routines.refresh_after_write = true;
        return;
    }
    let Some(scope) = ShelfScope::current(s) else { return; };
    let store = s.data.as_ref().unwrap().clone();
    let panel = &mut s.routines;
    panel.read_revision = panel.read_revision.wrapping_add(1);
    let revision = panel.read_revision;
    let read_saved = panel.read_saved;
    #[cfg(test)]
    let gate = panel.shelf_gate.clone();
    #[cfg(test)]
    let offer_gate = panel.shelf_offer_gate.clone();
    panel.shelf_job.request(scope, move |scope| {
        #[cfg(test)]
        if let Some(gate) = gate { gate(); }
        read_shelf(&store, scope, revision, read_saved, || {
            #[cfg(test)]
            if let Some(gate) = offer_gate { gate(); }
        })
    });
}

fn read_shelf(store: &crate::store::Store, scope: ShelfScope, revision: u64,
    read_saved: fn(&str) -> Option<locust_core::routine_draft::Saved>,
    before_offers: impl FnOnce(),
) -> ShelfRead {
    let read = read_for_team(store);
    let savable = read.file.as_ref().ok().map(|file| {
        if file["routines"].as_array().is_some_and(Vec::is_empty) {
            before_offers();
            scope.recent.iter().map(|row| SavableRow { row: row.clone(), saved: read_saved(&row.id) }).collect()
        } else { Vec::new() }
    });
    ShelfRead { scope, revision, read, savable }
}

fn land_shelf_refresh(s: &mut State) -> bool {
    let Some(answer) = s.routines.shelf_job.take() else { return false; };
    land_shelf_answer(s, answer)
}
fn land_shelf_answer(s: &mut State, answer: ShelfRead) -> bool {
    let Some(scope) = ShelfScope::current(s) else { return false; };
    // A newer explicit edit/read or a changed store owns the page now.
    if answer.revision != s.routines.read_revision || scope.root != answer.scope.root || scope.electron != answer.scope.electron {
        return false;
    }
    if scope.recent != answer.scope.recent && answer.read.file.as_ref().is_ok_and(|file| file["routines"].as_array().is_some_and(Vec::is_empty)) {
        request_shelf_refresh(s);
        return false;
    }
    // A shelf read has no authority over an open editor's own Save answer.
    let editor_error = (!s.routines.fields.is_empty()).then(|| s.routines.error.clone());
    land_folder_receipt(s, answer.read.folders);
    land_file(s, answer.read.file, Some(answer.read.names));
    if let Some(error) = editor_error { s.routines.error = error; }
    if let Some(savable) = answer.savable { s.routines.savable = savable; }
    true
}

/// App.tsx:6973–7000 and 7125–7131 send a write to the host; the
/// previous cards remain drawn until its response and reload. No new timer
/// or cancellation of an admitted mutation. The receipt identifies its own
/// editor and Store, independently of anything opened while it was held.
fn request_write(s: &mut State, action: WriteAction) {
    if s.routines.write_pending.is_some() { return; }
    let Some(scope) = ShelfScope::current(s) else {
        s.routines.error = "No native data folder".into();
        return;
    };
    let store = s.data.as_ref().unwrap().clone();
    let target = match &action {
        WriteAction::Save(_, opening) => WriteTarget::Save(*opening),
        WriteAction::Remove(id) => WriteTarget::Remove(id.clone()),
    };
    let hooks = engine(s).and_then(|engine| (engine.host.store().root() == store.root()).then(|| engine.host.hooks().clone()));
    let panel = &mut s.routines;
    panel.error.clear();
    let editor = matches!(target, WriteTarget::Save(_)).then(|| EditorAtSave::capture(panel));
    panel.write_pending = Some((scope.clone(), target.clone(), s.page_visit, panel.editor_generation, editor));
    panel.refresh_after_write = false;
    panel.shelf_job.cancel();
    panel.read_revision = panel.read_revision.wrapping_add(1);
    let revision = panel.read_revision;
    let read_saved = panel.read_saved;
    #[cfg(test)]
    let gate = panel.write_gate.clone();
    #[cfg(test)]
    let read_gate = panel.write_read_gate.clone();
    panel.write_job.request((scope, action), move |(scope, action)| {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            if let Some(gate) = gate { gate(); }
            match action {
                WriteAction::Save(entry, _) => crate::routines::save_with_receipt(&store, entry).map(|saved| saved["routineId"].as_str().map(str::to_owned)),
                WriteAction::Remove(id) => crate::routines::remove(&store, &id).map(|()| None),
            }
        })).unwrap_or_else(|_| Err("That routine change could not be confirmed. Check the list before trying again.".into()));
        // The same worker reads the shelf after the write. An unreadable
        // reload is unknown even if the write itself was acknowledged.
        let result = result.map(|saved_id| {
            // Same post-write hook sync as before, addressed to the store
            // that was actually changed, even if its editor was dismissed.
            // The write is already acknowledged. Faults in hook sync or
            // follow-up reads must not turn it into a repeatable Save.
            if let Some(hooks) = hooks {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| hooks.sync_or_note(store.root())));
            }
            let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[cfg(test)]
                if let Some(gate) = read_gate { gate(); }
                read_shelf(&store, scope.clone(), revision, read_saved, || {})
            })).unwrap_or_else(|_| ShelfRead {
                scope: scope.clone(), revision,
                read: TeamRoutineRead { file: Err("The routine list could not be read.".into()), names: Vec::new(), folders: None },
                savable: None,
            });
            (read, saved_id)
        });
        WriteReceipt { scope, target, result }
    });
}

fn land_write(s: &mut State) -> bool {
    let pending_now = s.routines.write_job.is_pending();
    let receipt = s.routines.write_job.take();
    if receipt.is_none() && pending_now { return false; }
    let Some((origin, target, visit, generation, editor)) = s.routines.write_pending.take() else { return false; };
    let refresh_after_write = std::mem::take(&mut s.routines.refresh_after_write);
    let Some(scope) = ShelfScope::current(s) else { return true; };
    if scope.root != origin.root || scope.electron != origin.electron {
        // A deferred request for the replacement profile belongs to it.
        if refresh_after_write { request_shelf_refresh(s); }
        return true;
    }
    let same_visit = s.page_visit == visit;
    let same_editor = matches!(&target, WriteTarget::Save(opening) if *opening == s.routines.editor_generation)
        && same_visit && !s.routines.fields.is_empty();
    let may_say = same_editor || (matches!(&target, WriteTarget::Remove(_))
        && same_visit && s.routines.fields.is_empty() && s.routines.editor_generation == generation);
    let Some(receipt) = receipt else {
        // The worker could not confirm its write: do not repeat it and do
        // not write a refusal into a replacement editor or another page.
        if may_say {
            s.routines.error = "That routine change could not be confirmed. Check the list before trying again.".into();
        }
        request_shelf_refresh(s);
        return true;
    };
    if receipt.target != target || origin.root != receipt.scope.root || origin.electron != receipt.scope.electron {
        return true;
    }
    match receipt.result {
        Ok((read, saved_id)) => {
            if same_editor {
                let unchanged = editor.as_ref().is_some_and(|before| *before == EditorAtSave::capture(&s.routines));
                if unchanged {
                    close_editor(s);
                    s.routines.hook_state = None;
                } else if let Some(id) = saved_id {
                    // The first Save may have created the routine. Give later
                    // accepted edits the exact saved identity, not a second
                    // new routine inferred from the shelf's last row.
                    s.routines.entry["routineId"] = json!(id);
                    if let Some(before) = editor {
                        s.routines.saved_reads_only = before.reads_only;
                    }
                    s.routines.hook_state = None;
                }
            }
            if may_say { s.routines.error.clear(); }
            // Apply the latest known shelf irrespective of the editor that
            // initiated the write. An old visit cannot supply its error.
            let editor_error = (!may_say).then(|| s.routines.error.clone());
            let landed = land_shelf_answer(s, read);
            if refresh_after_write || (!landed && !s.routines.shelf_job.is_pending()) { request_shelf_refresh(s); }
            if let Some(error) = editor_error { s.routines.error = error; }
        }
        Err(why) => {
            if may_say { s.routines.error = why; }
            request_shelf_refresh(s);
        }
    }
    true
}

#[cfg(test)]
fn wait_for_write_test(s: &mut State) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while s.routines.write_pending.is_some() {
        land_write(s);
        assert!(std::time::Instant::now() < deadline, "routine write did not answer");
        std::thread::yield_now();
    }
    while s.routines.shelf_job.is_pending() {
        assert!(std::time::Instant::now() < deadline, "routine reload did not answer");
        std::thread::yield_now();
    }
    land_shelf_refresh(s);
}

/// The finished conversations an empty shelf offers (savableConversations.ts), each read back for its turns and
/// draft. Only an empty shelf offers them, so only then are they read.
#[cfg(test)]
fn offer_savable(s: &mut State) {
    let empty = s.routines.file["routines"].as_array().is_some_and(Vec::is_empty);
    let read = s.routines.read_saved;
    s.routines.savable = if empty {
        locust_core::routine_draft::savable_conversations(&s.recent, locust_core::routine_draft::SAVABLE_SHOWN)
            .into_iter()
            .map(|row| SavableRow { row: row.clone(), saved: read(&row.id) })
            .collect()
    } else {
        Vec::new()
    };
}
pub(super) fn open(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Routines);
    let _ = engine(s);
    reload(s);
    // The existing shelf reader owns offer ledgers and remembered folder labels.
    // A failed synchronous card read still gets a chance to refresh, without
    // reporting an unknown result as a known-empty shelf.
    if !s.routines.shelf_job.is_pending() {
        request_shelf_refresh(s);
    }
    // The note under the list says whether Locust starts at login, so read it as Settings does.
    #[cfg(not(test))]
    crate::settings_panel::read_login_item(s);
}

/// Save as routine on a finished conversation (App.tsx openSaveRoutine): the editor opens on its draft -- the words
/// the person typed, named from the first -- for the teammate the conversation belongs to, or asking who runs it when
/// it was nobody's. Where it came from is kept with it.
fn save_from_conversation(s: &mut State, mission_id: &str) {
    let Some(shelf) = s.routines.savable.iter().find(|item| item.row.id == mission_id).cloned() else { return };
    let Some(saved) = shelf.saved else { return };
    save_saved(s, saved, &shelf.row.teammate);
}

/// Save as routine from the non-empty shelf's add row (AutomationsScreen `lc-routineadd`): reads the newest
/// finished conversation back and opens the editor on its draft.
fn save_conversation_from_shelf(s: &mut State, mission_id: &str) {
    let teammate = s
        .recent
        .iter()
        .find(|r| r.id == mission_id)
        .map(|r| r.teammate.clone())
        .unwrap_or_default();
    let Some(saved) = (s.routines.read_saved)(mission_id) else { return };
    save_saved(s, saved, &teammate);
}

/// Save conversation as routine from the header: keep the conversation behind the editor.
/// `openSaveRoutine` sets only the dialog (App.tsx:6852–6885,11688–11742).
pub(super) fn save_conversation(s: &mut State, tip: &str) {
    // The header and the sidebar use this route. An offscreen click must
    // not inherit the teammate of the conversation still on screen.
    let teammate = s.recent.iter().find(|row| row.id == tip).map(|row| row.teammate.clone())
        .or_else(|| selected_conversation(s).filter(|(_, c)| c.conversation_id.as_deref() == Some(tip))
            .map(|(t, _)| t.name.clone())).unwrap_or_default();
    let Some(saved) = (s.routines.read_saved)(tip) else { return };
    if saved.draft.is_none() {
        return;
    }
    save_saved(s, saved, &teammate);
}

/// The route a teammate last worked on, as the editor shows it; None before their first conversation.
fn own_route(t: &locust_core::engine::Teammate) -> Option<Value> {
    t.runtime.as_ref().map(|rt| json!({"runtime": rt, "model": t.model.clone().unwrap_or_else(|| "account-default".into()), "mode": t.runs_in}))
}

/// The route the box shows: the selected teammate's, else the account default on Codex, in the box's mode.
fn box_route(s: &State) -> Value {
    let shown = s.teammates.get(s.selected);
    json!({
        "runtime": shown.and_then(|t| t.runtime.clone()).unwrap_or_else(|| "codex".into()),
        "model": shown.and_then(|t| t.model.clone()).unwrap_or_else(|| "account-default".into()),
        "mode": s.composer_mode.clone().or_else(|| shown.map(|t| t.runs_in.clone())).unwrap_or_else(|| "ask".into()),
    })
}

fn save_saved(s: &mut State, saved: locust_core::routine_draft::Saved, row_teammate: &str) {
    let Some(draft) = saved.draft else { return };
    // The conversation's owner, walked back (conversationOwnerOf): a follow-up typed after it was assigned records no
    // owner of its own. Then the name its row shows; else nobody, and the editor asks who runs it.
    let known = |id: &str| s.teammates.iter().any(|t| t.id == id);
    let owner = saved.chain.iter().find_map(|m| s.mission_owners.get(m).filter(|id| known(id)).cloned())
        .or_else(|| s.teammates.iter().find(|t| t.name == row_teammate).map(|t| t.id.clone()))
        .unwrap_or_default();
    // The teammate's own route, else the one this conversation ran on, mode and all: never a guess (App.tsx:6886-6925).
    let route = s.teammates.iter().find(|t| t.id == owner).and_then(own_route).or(saved.route);
    edit(s, json!({"name": draft.name, "steps": draft.steps, "teammateId": owner, "learnedFrom": draft.learned_from, "route": route}));
    s.routines.truncated = draft.truncated;
}

/// "Routines run while Locust is open. Start Locust when you log in: On/Off" (AutomationsScreen.tsx), the word a
/// button to the Startup switch in Settings, General.
pub(super) fn login_note(s: &State, p: &Palette) -> El {
    login_note_on(s, p, locust_core::machine_words::this_platform())
}

/// The note in the words of `platform` (Node's name): "log in" on a Mac, "sign in" elsewhere (`windowWords().logIn`).
pub(super) fn login_note_on(s: &State, p: &Palette, platform: &str) -> El {
    let l = crate::look::controls::Look::of(p);
    let log_in = locust_core::machine_words::machine_words(Some(platform)).log_in;
    let on = s.settings_panel.login_item.open_at_login;
    let size = TextStyle { size: l.t.px("text-description"), weight: 400.0, line_height: 0.0, ..l.ty.body };
    // `.lc-screen__note` (AutomationsScreen.tsx:481-490, shell.css:11614-11621): a 12 clock, then the sentence at 13
    // muted, 16 under the list; On/Off a `.lc-linkbutton` (shell.css:4019-4027), lime and underlined.
    row()
        .key("routines-login-note")
        .gap(l.t.px("space-3"))
        .mt(l.t.px("space-6"))
        .center_y()
        .flex_wrap()
        .child(crate::look::controls::glyph(&l, &crate::look::icons::CLOCK, 12.0, Some(l.c("text-muted"))).key("routines-login-clock"))
        .child(text(format!("Routines run while Locust is open. Start Locust when you {log_in}:")).key("routines-login-words").font(size).color(l.c("text-muted")))
        .child(
            text(if on { "On" } else { "Off" })
                .key("routines-login-switch")
                .font(size)
                .color(l.c("lime"))
                .spans(vec![rune::Span::new(0, if on { 2 } else { 3 }).underline(l.c("lime"))])
                .role("button")
                .focusable(true)
                .on_press(|s: &mut State| {
                    crate::settings_panel::open(s);
                    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
                }),
        )
}

fn edit(s: &mut State, r: Value) {
    // The shelf and the editor share this line: what was refused before is not about the routine now opened.
    s.routines.error.clear();
    s.routines.editor_generation = s.routines.editor_generation.wrapping_add(1);
    s.settings_panel.select.close(ROUTINE_EVERY);
    close_step_owner_picks(s);
    s.routines.truncated = false;
    s.routines.new_runner_prompt = false;
    s.routines.choose_runner = r["teammateId"].as_str().is_none_or(str::is_empty);
    s.routines.steps = r["steps"]
        .as_array()
        .map(|ss| ss.iter().map(|s| step_field(s.as_str().unwrap_or(""))).collect())
        .unwrap_or_default();
    s.routines.schedule = r["schedule"].clone();
    let parameter = r["schedule"]["at"]
        .as_str()
        .or(r["schedule"]["on"].as_str())
        .or(r["schedule"]["folder"].as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| r["schedule"]["hours"].as_u64().unwrap_or(4).to_string());
    let (parameter, once_time) = schedule_edit_seats(&s.routines.schedule, &parameter);
    s.routines.once_time = field(once_time);
    // RoutineDialog.tsx:239–249: keep the stored name, but cap each subsequent edit like the HTML input.
    s.routines.fields = vec![limited_field(r["name"].as_str().unwrap_or(""), 80), field(parameter)];
    s.routines.input_rows = locust_core::routine_inputs::parse_inputs_array(&r["inputs"])
        .unwrap_or_default()
        .into_iter()
        .map(|inp| InputDraft {
            key: limited_field(&inp.key, 32),
            label: limited_field(&inp.label, 80),
            kind: inp.kind.as_str().to_owned(),
            required: inp.required,
            options: field(&inp.choices.as_deref().unwrap_or(&[]).join("\n")),
            default_val: limited_field(inp.default.as_deref().unwrap_or(""), locust_core::routine_inputs::MAX_INPUT_VALUE),
        })
        .collect();
    // What a run may do is read off the mode saved with it (App.tsx: `savedMode ?? route.mode`); Ask and Plan only read.
    s.routines.reads_only = r["route"]["mode"].as_str().map(|m| m == "ask" || m == "plan");
    s.routines.saved_reads_only = s.routines.reads_only;
    s.routines.opened_as_chain = r["handOffs"].as_array().is_some_and(|h| h.iter().any(|e| e["check"] == true));
    s.routines.entry = r.clone();
    read_check(s);
    // The direct Save as routine/Team editor path need not have opened Routines.
    // Obtain the remembered labels through the same guarded worker, not a draw-time read.
    if !s.routines.shelf_job.is_pending()
        && !s.routines.folder_receipt.as_ref().is_some_and(|(root, electron, _)| s.data.as_ref().is_some_and(|store| store.root() == root && store.electron() == electron)) {
        request_shelf_refresh(s);
    }
    s.routines.hook_state = None;
    s.routines.hook_pending = Default::default();
    s.routines.hook_copied = false;
    s.routines.hook_busy = false;
    if r["schedule"]["kind"] == "hook"
        && let Some(id) = r["routineId"].as_str().filter(|id| !id.is_empty())
    {
        read_hook(s, id, false);
    }
}

/// The folder a routine not saved yet will run in: the picked teammate's own, else the one open now (native::folder_for).
fn folder_to_be(s: &State) -> Option<PathBuf> {
    s.teammates.iter().find(|t| s.routines.entry["teammateId"] == t.id.as_str())
        .and_then(|t| t.folder.as_deref()).filter(|own| !own.trim().is_empty()).map(PathBuf::from)
        .or_else(locust_core::native::open_folder)
        .map(|path| path.canonicalize().unwrap_or(path))
}

/// The folder's own check, read as the editor opens and as its teammate changes: the routine's folder, or for one not
/// saved yet the folder it will run in.
fn read_check(s: &mut State) {
    let workspace = s.routines.entry["workspaceId"].as_str().map(str::to_owned)
        .or_else(|| folder_to_be(s).map(|path| locust_core::people::workspace_id(&path)));
    s.routines.check_command = s.data.as_ref().and_then(|store| locust_core::edit_check::check_command_for(store, workspace.as_deref()));
}

fn read_hook(s: &mut State, id: &str, replace: bool) {
    let Some(engine) = engine(s) else { return };
    let hooks = engine.host.hooks().clone();
    // A place of its own for each read: a slow answer about another routine, or a link since replaced, lands where
    // nobody looks.
    let pending = std::sync::Arc::new(std::sync::Mutex::new(None));
    s.routines.hook_pending = pending.clone();
    let id = id.to_owned();
    s.routines.hook_busy = true;
    if replace {
        s.routines.hook_copied = false;
    }
    std::thread::spawn(move || {
        let state = match hooks.state(&id, replace) {
            Ok(st) => st,
            Err(err) => locust_core::routine_hooks::RoutineHookState::message(err),
        };
        *pending.lock().unwrap_or_else(|e| e.into_inner()) = Some((id, state));
    });
}

fn result(s: &mut State, r: Result<(), String>) {
    match r {
        Ok(()) => {
            s.routines.error.clear();
            reload(s);
        }
        Err(e) => s.routines.error = e,
    }
}
/// `.lc-ghostbutton`: the routine row's actions (AutomationsScreen.tsx:347-417), boxed, at the row's far end.
fn ghost(label: &str, p: &Palette) -> El {
    crate::look::controls::ghost_button(&crate::look::controls::Look::of(p), label)
}

fn button(label: &str, p: &Palette) -> El {
    text(label.to_owned())
        .font(type_::BODY)
        .color(p.secondary)
        .padding(6.0)
}
/// This is also checked at the press boundary; host validation remains the
/// persistence guard if a teammate disappears while the editor is open.
fn save_refusal(s: &State) -> Option<String> {
    let panel = &s.routines;
    let owner = panel.entry["teammateId"].as_str().unwrap_or("");
    if !s.teammates.iter().any(|t| t.id == owner) {
        return Some(if s.teammates.is_empty() {
            "A routine runs on a teammate's route, and there are no teammates yet. Add one, then save this again."
        } else { "Choose which teammate runs this routine." }.into());
    }
    if let Some(at) = panel.steps.iter().position(|step| locust_core::hand_off::step_too_long_notice(step.text.trim()).is_some()) {
        return Some(format!("Shorten step {} to save this routine.", at + 1));
    }
    // RoutineDialog.tsx:218–221 refuses an empty name or an empty collection of kept steps.
    if panel.fields.first().is_none_or(|name| name.text.trim().is_empty()) || panel.steps.iter().all(|step| step.text.trim().is_empty()) {
        return Some(String::new());
    }
    // A step that names an input nobody declared is said before Save, not refused after it (RoutineDialog).
    let steps: Vec<String> = panel.steps.iter().map(|e| e.text.clone()).collect();
    let inputs = Value::Array(serialize_input_rows(&panel.input_rows));
    if panel.entry["routineId"].is_string() {
        let old_steps = panel.entry["steps"].as_array().into_iter().flatten()
            .filter_map(Value::as_str).map(ToOwned::to_owned).collect::<Vec<_>>();
        locust_core::routine_inputs::edit_inputs_refusal(&inputs, &steps, panel.entry.get("inputs"), &old_steps)
    } else {
        locust_core::routine_inputs::inputs_refusal(&inputs, Some(&steps))
    }
}

/// The mode a run will be in, as the editor says it (RoutineDialog's `shownMode`): Ask when only reading is chosen,
/// Edit when changing files is chosen over a mode that only read, else the saved mode's own name.
fn shown_mode(s: &State) -> Option<&'static str> {
    let panel = &s.routines;
    let saved = panel.entry["route"]["mode"].as_str()?;
    Some(match (panel.reads_only, panel.saved_reads_only) {
        (Some(true), _) => "Ask",
        (Some(false), Some(true)) => "Edit",
        _ => locust_core::mode_facts::fact(saved).name,
    })
}

/// "What a run may do" (0.530): one choice, Only read or Change files, and every sentence about the folder follows it.
/// Shown only when the routine's mode is known, as RoutineDialog shows it only with a `modeName`.
fn may_do_view(s: &State, p: &Palette) -> Option<El> {
    let reads_only = s.routines.reads_only?;
    let l = crate::window_glass::dialog_look(s, p.dark);
    let mut choice = Vec::new();
    for (only, label, key) in [(true, "Only read", "routine-may-read"), (false, "Change files", "routine-may-change")] {
        let chosen = reads_only == only;
        choice.push(segment(&l, key, label, chosen)
            .on_press(move |s: &mut State| s.routines.reads_only = Some(only)));
    }
    Some(col().gap(8.0).key("routine-may")
        .child(field_label(&l, "What a run may do"))
        .child(segments(&l, "routine-may-track", "What a run may do", choice))
        .child(form_note(&l, change_words(s)).key("routine-may-note")))
}

/// The mode a save writes, only when the choice moved (App.tsx): Only read is Ask, Change files is Accept edits.
fn mode_to_save(now: Option<bool>, was: Option<bool>) -> Option<&'static str> {
    match (now, was) {
        (Some(now), Some(was)) if now != was => Some(if now { "ask" } else { "accept-edits" }),
        _ => None,
    }
}

/// What a run does to the folder, said from the choice above and where it works.
fn change_words(s: &State) -> &'static str {
    if s.routines.reads_only == Some(true) {
        "It reads and answers; nothing in the folder changes."
    } else if s.routines.entry["inCopy"] == true {
        "It changes files in a copy of the folder. When a run finishes, its changes wait under Routines: Keep writes them into the folder, Discard throws them away."
    } else {
        "What a run changes lands in the folder straight away, with nothing to keep or undo first."
    }
}

/// The list itself comes from held presentation state. Only the worker
/// resolves paths; a frame cannot canonicalize a folder or read workspace settings.
#[derive(Clone, PartialEq, Eq)]
struct FolderLabelScope {
    profile: Option<(PathBuf, PathBuf)>,
    remembered: Vec<locust_core::folders::KnownFolder>,
    paths: Vec<String>,
}
struct FolderLabels {
    scope: FolderLabelScope,
    rows: Vec<locust_core::folders::KnownFolder>,
    resolved: std::collections::HashMap<String, String>,
}
fn folder_label_scope(s: &State) -> FolderLabelScope {
    let profile = s.data.as_ref().map(|store| (store.root().to_owned(), store.electron().to_owned()));
    let remembered = s.routines.folder_receipt.as_ref()
        .filter(|(root, electron, _)| profile.as_ref().is_some_and(|(r,e)| r == root && e == electron))
        .map(|(_, _, rows)| rows.clone()).unwrap_or_default();
    let paths = s.home.folder_path.iter().cloned()
        .chain(s.teammates.iter().filter_map(|t| t.folder.clone()))
        .filter(|path| !path.trim().is_empty()).collect();
    FolderLabelScope { profile, remembered, paths }
}
fn read_folder_labels(scope: FolderLabelScope) -> FolderLabels {
    use locust_core::folders::{KnownFolder, folder_labels, folder_name};
    let mut rows = scope.remembered.clone();
    let mut resolved = std::collections::HashMap::new();
    for original in &scope.paths {
        let path = PathBuf::from(original);
        let path = path.canonicalize().unwrap_or(path);
        let id = locust_core::people::workspace_id(&path);
        let path = path.to_string_lossy().into_owned();
        if !rows.iter().any(|row| row.id == id || row.path == path) {
            rows.push(KnownFolder { id, name: folder_name(&path), path: path.clone(), previous_path: None, remote: None, last_used_at: None });
        }
        resolved.insert(original.clone(), path);
    }
    FolderLabels { scope, rows: folder_labels(&rows), resolved }
}
fn poll_folder_labels(s: &mut State) -> bool {
    if !crate::pages::is(s, crate::pages::Page::Routines) && s.routines.fields.is_empty() {
        s.routines.label_read = None;
        return false;
    }
    let current = folder_label_scope(s);
    let mut changed = false;
    if s.routines.label_read.as_ref().is_some_and(|(asked, _)| asked != &current) {
        s.routines.label_read = None;
    }
    if let Some((_, answer)) = s.routines.label_read.as_ref() {
        if let Some(labels) = answer.take() {
            s.routines.label_read = None;
            if labels.scope == current {
                s.routines.labels = Some(labels);
                changed = true;
            }
        }
    } else if s.routines.labels.as_ref().is_none_or(|held| held.scope != current) {
        let job = s.routines.shelf_job.sibling();
        job.request(current.clone(), read_folder_labels);
        s.routines.label_read = Some((current, job));
    }
    changed
}
#[cfg(test)]
fn wait_for_folder_labels_test(s: &mut State) {
    if !crate::pages::is(s, crate::pages::Page::Routines) && s.routines.fields.is_empty() { return; }
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        poll_folder_labels(s);
        if s.routines.labels.as_ref().is_some_and(|held| held.scope == folder_label_scope(s)) { break; }
        assert!(std::time::Instant::now() < deadline, "folder labels did not land");
        std::thread::yield_now();
    }
}
fn held_folder_labels(s: &State) -> Option<&FolderLabels> {
    s.routines.labels.as_ref().filter(|held| held.scope.profile ==
        s.data.as_ref().map(|store| (store.root().to_owned(), store.electron().to_owned())))
}
fn known_folders(s: &State) -> Vec<locust_core::folders::KnownFolder> {
    // Keep the last answered list while another exact set is requested.
    // Before its first answer we have only the remembered profile receipt.
    held_folder_labels(s).map(|held| held.rows.clone()).unwrap_or_else(||
        locust_core::folders::folder_labels(&folder_label_scope(s).remembered))
}
fn shown_folder_path(s: &State, raw: &str) -> Option<String> {
    if let Some(held) = held_folder_labels(s) {
        held.resolved.get(raw).cloned()
    } else {
        // A remembered path is already a confirmed label, not a filesystem lookup.
        known_folders(s).iter().find(|row| row.path == raw).map(|row| row.path.clone())
    }
}

/// Only the label changes: a routine still carries its recorded workspace ID, never the decorated name.
fn routine_folder_label(routine: &Value, known: &[locust_core::folders::KnownFolder]) -> Option<(String, String)> {
    let id = routine["workspaceId"].as_str()?;
    known.iter().find(|folder| folder.id == id).map(|folder| (folder.name.clone(), folder.path.clone()))
}

/// The folder its schedule waits for, by name: on its own a routine runs only where it was made (`routine_runner.rs`
/// `tick`), so while its teammate works somewhere else it starts nothing. None when it is there, or when that is not known.
fn waits_for_folder<'a>(r: &Value, works_in: Option<&str>, known: &'a [locust_core::folders::KnownFolder]) -> Option<&'a str> {
    let made_in = r["workspaceId"].as_str()?;
    let now = known.iter().find(|folder| Some(folder.path.as_str()) == works_in)?;
    if now.id == made_in {
        return None;
    }
    known.iter().find(|folder| folder.id == made_in).map(|folder| folder.name.as_str())
}

/// The folder a schedule runs this routine in (0.512): its own, or, for one not saved yet, its teammate's or the open one.
fn editor_folder(s: &State) -> Option<(String, String)> {
    let known = known_folders(s);
    routine_folder_label(&s.routines.entry, &known).or_else(|| {
        if !s.routines.entry["workspaceId"].is_null() { return None; }
        let raw = s.teammates.iter().find(|t| s.routines.entry["teammateId"] == t.id.as_str())
            .and_then(|t| t.folder.as_deref()).filter(|own| !own.trim().is_empty())
            .or(s.home.folder_path.as_deref())?;
        let whole = shown_folder_path(s, raw)?;
        known.iter().find(|row| row.path == whole).map(|row| (row.name.clone(), row.path.clone()))
    })
}

/// RoutineDialog's note for an edit made while a run is going (0.493; App.tsx's `running`: the routine's execution is
/// running or dispatching). The run follows the plan it started with (`routine_runner::started_plan`).
const RUNNING_NOTE: &str = "It is running now. That run keeps the steps it started with; your changes apply from the next run.";

fn edited_while_running(r: &Value) -> bool {
    matches!(r["execution"]["status"].as_str(), Some("running" | "dispatching"))
}

/// RoutineDialog's title: Edit routine for a saved one, New routine for one written from nothing, else Save as routine.
fn editor_title(entry: &Value) -> &'static str {
    if entry["routineId"].as_str().is_some_and(|id| !id.is_empty()) {
        "Edit routine"
    } else if entry["learnedFrom"].as_array().is_none_or(Vec::is_empty) {
        "New routine"
    } else {
        "Save as routine"
    }
}

// App.tsx:6834–6848: use the picked teammate or the only teammate. The
// composer’s fallback is not an address when several teammates are available.
fn open_new_routine(s: &mut State) {
    s.settings_panel.select.close(NEW_RUNNER);
    let owner = s.teammates.get(s.selected)
        .or_else(|| (s.teammates.len() == 1).then(|| &s.teammates[0]));
    let ask = owner.is_none();
    // Their own route, or what the box shows before their first conversation, so "What a run may do" has a mode to
    // start from.
    let route = owner.map(|mate| own_route(mate).unwrap_or_else(|| box_route(s)));
    let owner = owner.map(|mate| mate.id.clone());
    edit(s, json!({"name": "", "steps": [""], "teammateId": owner, "learnedFrom": [], "route": route}));
    s.routines.new_runner_prompt = ask;
}

const NEW_RUNNER: &str = "routine-new-runner";

fn new_runner_options(s: &State) -> Vec<crate::settings_panel::components::SelectOption> {
    use crate::settings_panel::components::SelectOption;
    std::iter::once(SelectOption { key: "routine-new-runner-none".into(), words: "Pick a teammate".into(), disabled: false })
        .chain(s.teammates.iter().map(|mate| SelectOption {
            key: format!("routine-new-runner-{}", mate.id), words: mate.name.clone(), disabled: false,
        }))
        .collect()
}

fn choose_new_runner(s: &mut State, at: usize) {
    // The save on its way gives it to who was picked; it would keep them, whoever the box named afterwards.
    if s.routines.write_pending.is_some() { return; }
    let owner = at.checked_sub(1).and_then(|i| s.teammates.get(i)).map(|mate| mate.id.clone());
    s.routines.entry["teammateId"] = json!(owner);
    read_check(s);
}

fn new_runner_select<'a>(s: &State, options: &'a [crate::settings_panel::components::SelectOption]) -> crate::settings_panel::components::Select<'a> {
    let owner = s.routines.entry["teammateId"].as_str();
    let current = s.teammates.iter().position(|mate| Some(mate.id.as_str()) == owner).map_or(0, |at| at + 1);
    crate::settings_panel::components::Select {
        key: NEW_RUNNER, label: "Who runs it", current: Some(current), options,
        disabled: s.routines.write_pending.is_some(), width: 0.0, choose: choose_new_runner,
    }
}

/// Select.tsx takes its list above the scrolled form, not inside its clip.
pub(super) fn new_runner_menu(s: &State, p: &Palette) -> Option<El> {
    if !s.routines.new_runner_prompt || s.routines.fields.is_empty() || s.teammates.is_empty() {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let options = new_runner_options(s);
    crate::settings_panel::components::select_menu(&l, s, new_runner_select(s, &options))
}

// RoutineDialog.tsx:394–412: .lc-dialog__fields with a label, .lc-input, then its note.
fn new_runner_field(s: &State, p: &Palette) -> El {
    if s.teammates.is_empty() {
        // The blocked Save reason already paints the note (RoutineDialog.tsx:421–424).
        return el();
    }
    let l = crate::window_glass::dialog_look(s, p.dark);
    let options = new_runner_options(s);
    let spec = new_runner_select(s, &options);
    col().w_full().gap(l.t.px("space-4"))
        .child(text(spec.label).font(TextStyle {
            size: l.t.px("text-description"), weight: 600.0, ..l.ty.body
        }).color(l.c("text-secondary")))
        .child(routine_select_face(s, &l, spec))
        .child(text("This conversation was not assigned to anyone. It replays on the teammate you pick, on their route.")
            .font(TextStyle { size: l.t.px("text-description"), ..l.ty.body }.lh(l.t.px("text-description") * 1.5))
            .color(l.c("text-muted")).wrap())
}

// Select.tsx:303–319; its face inherits the .lc-input field style.
fn routine_select_face(s: &State, l: &crate::look::controls::Look, spec: crate::settings_panel::components::Select<'_>) -> El {
    let words = spec.current.and_then(|i| spec.options.get(i)).map(|option| option.words.as_str()).unwrap_or("");
    routine_select_face_words(s, l, spec, words, false)
}
fn routine_select_face_words(s: &State, l: &crate::look::controls::Look, spec: crate::settings_panel::components::Select<'_>, words: &str, schedule: bool) -> El {
    let face = routine_select_face_ink(s, l, spec.key, spec.label, words, schedule);
    crate::settings_panel::components::select_with_face(s, spec, face)
}

fn routine_select_face_ink(s: &State, l: &crate::look::controls::Look, key: &'static str, label: &str, words: &str, schedule: bool) -> El {
    let open = s.settings_panel.select.is_open(key);
    // shell.css:10821–10830,13465–13479,21938–21944: Select's chevron on an .lc-input.
    static CHEVRON: rune::Icon = rune::Icon {
        name: "routine-dialog-select-chevron", view: 16.0,
        body: r#"<path d="M5 7L8 10L11 7" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
    };
    let mut face = row().key(key).role("combobox").label(label).a11y_value(words).expanded(open)
        .focusable(true).focus_ring(3.0, 0.0, l.c("focus-glow"))
        .self_start().h(34.0).px(11.0).gap(8.0).center_y().justify_between().radius(l.t.px("radius-button"))
        .border(1.0, l.c("border-card")).fill(l.c("bg-raised"))
        .child(text(words).font(if schedule { l.ty.control.mono() } else { l.ty.control }).color(l.c("text-primary")).shrink().min_w(0.0).truncate())
        .child(rune::icon(&CHEVRON, 16.0).color(l.c("chip-chevron")).a11y_hidden());
    if schedule {
        // shell.css:4060–4064 and :10821–10830: a compact mono pick, 34px overall.
        face = face.py(2.0).border_layout();
    }
    face
}

fn runner_choice(s: &State, p: &Palette) -> El {
    if s.routines.new_runner_prompt {
        return new_runner_field(s, p);
    }
    let owner = s.routines.entry["teammateId"].as_str().unwrap_or("");
    let named = s.teammates.iter().find(|t| t.id == owner);
    if !s.routines.choose_runner {
        let mode = shown_mode(s);
        let Some(teammate) = named else {
            let line = mode.map_or_else(|| "The teammate who runs it".to_owned(), |mode| format!("The teammate who runs it, in {mode}."));
            return text(line).key("routine-runs-it").font(type_::LABEL).color(p.secondary);
        };
        let saved = s.routines.entry["routineId"].as_str().is_some_and(|id| !id.is_empty());
        let current_route = teammate.runtime.as_deref().zip(teammate.model.as_deref());
        let route = if saved {
            current_route
        } else {
            let route = &s.routines.entry["route"];
            route["runtime"].as_str().zip(route["model"].as_str())
        };
        let mut line = format!("{} runs it", teammate.name);
        if let Some((runtime, model)) = route {
            line.push_str(" on ");
            line.push_str(&locust_core::teammate_tooltip::route_label(runtime, model));
        }
        if let Some(mode) = mode {
            line.push_str(&format!(", in {mode}"));
        }
        line.push_str(&format!(". Each run uses the model {} last worked on", teammate.name));
        if current_route.is_none() {
            line.push_str(" (this one, until they have worked on one)");
        }
        if let Some(mode) = mode {
            line.push_str(&format!(", and always {mode}"));
        }
        line.push('.');
        let l = crate::look::controls::Look::of(p);
        return row().gap(l.t.px("space-2")).center_y()
            .child(crate::look::faces::worn_face(s, "routine-runner", &teammate.id, &teammate.name,
                s.looks.get(&teammate.id), 22.0, &l)
                .key("routine-runner-face"))
            .child(form_note(&crate::window_glass::dialog_look(s, p.dark), line).key("routine-runs-it").shrink());
    }
    let mut choice = col().gap(6.0)
        .child(text("Who runs it").font(type_::LABEL).color(p.secondary))
        .child(text("This conversation was not assigned to anyone. It replays on the teammate you pick, on their route.").font(type_::LABEL).color(p.muted).wrap())
        .child(text(named.map_or("Pick a teammate", |t| t.name.as_str())).key("routine-runner").font(type_::LABEL).color(p.text));
    for teammate in &s.teammates {
        let id = teammate.id.clone();
        choice = choice.child(button(&teammate.name, p).key(format!("routine-runner-{id}"))
            .role("button").on_press(move |s: &mut State| {
                s.routines.entry["teammateId"] = json!(id);
                read_check(s);
            }));
    }
    choice
}

#[derive(Clone, Copy)]
enum RoutineDialogKind { Editor, Run, Templates, Import, Export }

impl RoutineDialogKind {
    fn keys(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Editor => ("routine-editor", "routine-editor-title", "routine-editor-close"),
            Self::Run => ("routine-run-dialog", "dialog-title", "routine-run-close"),
            Self::Templates => ("routine-templates-dialog", "routine-templates-title", "routine-templates-close"),
            Self::Import => ("routine-import", "dialog-title", "routine-import-close"),
            Self::Export => ("routine-export-paths", "dialog-title", "routine-export-close"),
        }
    }

    fn close(self, s: &mut State) {
        match self {
            Self::Editor => close_editor(s),
            Self::Run => close_run(s),
            Self::Templates => s.routines.templates_open = false,
            Self::Import => close_import(s),
            Self::Export => close_export(s),
        }
    }
}

fn close_editor(s: &mut State) {
    s.routines.error.clear();
    s.routines.editor_generation = s.routines.editor_generation.wrapping_add(1);
    s.routines.fields.clear();
    s.settings_panel.select.close(NEW_RUNNER);
    s.settings_panel.select.close(ROUTINE_EVERY);
    close_step_owner_picks(s);
}
fn close_run(s: &mut State) {
    s.routines.run_dialog = None;
    for (key, _) in RUN_SELECTS {
        s.settings_panel.select.close(key);
    }
}
fn close_import(s: &mut State) {
    s.routines.import_preview = None;
    s.settings_panel.select.close(IMPORT_OWNER);
}
fn close_export(s: &mut State) { s.routines.export_dialog = None; }

// App.tsx:11677–11742 mounts these over the app, not as part of the shelf or Team.
pub(super) fn dialog_layer(s: &State, p: &Palette) -> Option<El> {
    use crate::look::{controls::Look, motion};
    let panel = &s.routines;
    let (kind, frame) = if !panel.fields.is_empty() {
        (RoutineDialogKind::Editor, editor_view(s, p))
    } else if let Some(preview) = &panel.import_preview {
        (RoutineDialogKind::Import, import_preview_view(s, preview, p))
    } else if let Some(exp) = &panel.export_dialog {
        (RoutineDialogKind::Export, export_dialog_view(s, exp, p))
    } else if let Some(run) = &panel.run_dialog {
        (RoutineDialogKind::Run, run_dialog_view(s, run, p))
    } else if panel.templates_open {
        (RoutineDialogKind::Templates, templates_dialog(s, p))
    } else {
        return None;
    };
    let l = Look::of(p);
    let reduced = s.reduced_motion.get();
    // .lc-scrim is centred below, not over, the still draggable title bar.
    // Its 32px max-height clearance is split between the top and bottom.
    Some(motion::dims_in(col().key("dialog-scrim-routines")
        .pin(Some(0.0), Some(crate::window_glass::titlebar_height(s)), Some(0.0), Some(0.0))
        .py(l.t.px("space-8") / 2.0)
        .center().fill(l.c("overlay-scrim")).backdrop_blur(l.t.px("scrim-blur")), reduced)
        .child(motion::rises_in(crate::window_glass::frosted_surface(s, p.dark, frame), reduced))
        .children(new_runner_menu(s, p))
        .children(every_hours_menu(s, p))
        .children(step_owner_menu(s, p))
        .children(import_owner_menu(s, p))
        .children(run_choice_menu(s, p))
        .modal(false, move |s: &mut State| kind.close(s)))
}

fn routine_frame(l: &crate::look::controls::Look, kind: RoutineDialogKind, title: &str, label: &str, body: El, foot: Option<El>) -> El {
    use crate::look::controls;
    let (key, title_key, close_key) = kind.keys();
    let subtitle = matches!(kind, RoutineDialogKind::Editor).then(|| {
        // RoutineDialog.tsx:231; .lc-dialog__sub, shell.css:10737–10745.
        text("replayed step by step").key("routine-editor-subtitle")
            .font(type_::BODY).color(l.c("text-muted")).shrink().min_w(0.0).truncate()
    });
    controls::dialog_frame(l, controls::dialog_title(l, title).key(title_key), subtitle, body, foot, true,
        |close| close.key(close_key)
            .on_press(move |s: &mut State| kind.close(s)))
        .key(key).label(label.to_owned())
}

// shell.css:11262–11282: 10px gap; the ghost starts at its auto left margin.
fn dialog_actions() -> El { row().w_full().gap(10.0).center_y().justify_end() }

// shell.css:11317–11341: the dialog primary has a layout-consuming
// transparent edge and uses the authored 38% disabled opacity.
fn routine_primary(l: &crate::look::controls::Look, label: &str, disabled: bool) -> El {
    crate::look::controls::primary_button(l, label, disabled)
        .border(1.0, Color::TRANSPARENT).border_layout()
        .opacity(if disabled { 0.38 } else { 1.0 })
}

// The single-line .lc-input in shell.css:10821–10830.
fn dialog_line_input(l: &crate::look::controls::Look, input: El) -> El {
    input.single_line().w_full().h(34.0).px(11.0)
        .radius(l.t.px("radius-button")).border(1.0, l.c("border-card")).border_layout()
        .fill(l.c("bg-raised")).color(l.c("text-primary"))
}

// RoutineDialog.tsx and RoutineInputs.tsx use the same form vocabulary as the
// other dialogs (shell.css:10815–10844,10883–10887,11248–11260).
fn field_label(l: &crate::look::controls::Look, words: impl Into<String>) -> El {
    text(words.into()).font(TextStyle { weight: 600.0, ..type_::BODY }).color(l.c("text-secondary"))
}
fn form_note(l: &crate::look::controls::Look, words: impl Into<String>) -> El {
    text(words.into()).font(type_::BODY.lh(type_::BODY.size * 1.5)).color(l.c("text-muted")).wrap()
}
fn form_area(l: &crate::look::controls::Look, edit: &TextEdit, lines: f32) -> El {
    text_input(edit, l.ty.control.lh(18.0)).w_full().min_h(lines * 18.0 + 16.0).px(11.0).py(7.0)
        .radius(l.t.px("radius-button")).border(1.0, l.c("border-card")).border_layout()
        .fill(l.c("bg-raised")).color(l.c("text-primary"))
}
fn segment(l: &crate::look::controls::Look, key: &str, words: &str, checked: bool) -> El {
    crate::settings_panel::components::segmented_choice(l, key, words, checked)
        .label(format!("{words}{}", if checked { ", chosen" } else { "" }))
}
fn segments(l: &crate::look::controls::Look, key: &str, label: &str, choices: impl IntoIterator<Item=El>) -> El {
    crate::settings_panel::components::segmented(l, key, label, choices)
        .self_start().max_w_frac(1.0).flex_wrap()
}
fn form_checkbox(l: &crate::look::controls::Look, key: &str, words: &str, checked: bool) -> El {
    crate::look::controls::form_checkbox(l, key, words, checked,
        text(words.to_owned()).font(type_::BODY).color(l.c("text-secondary")).wrap())
}
// shared/routine-schedule.ts:35, RoutineDialog.tsx:610–620. Stored
// intervals may also be any 1–168 hours; the six choices are not a migration.
const ROUTINE_EVERY: &str = "routine-schedule-value-every";
const EVERY_HOURS_CHOICES: [u64; 6] = [1, 2, 4, 8, 12, 24];

fn hours_words(hours: u64) -> String {
    if hours == 1 { "1 hour".into() } else { format!("{hours} hours") }
}
fn every_hours_options() -> Vec<SelectOption> {
    EVERY_HOURS_CHOICES.iter().map(|&hours| SelectOption {
        key: format!("routine-schedule-hours-{hours}"), words: hours_words(hours), disabled: false,
    }).collect()
}
fn choose_every_hours(s: &mut State, at: usize) {
    if s.routines.fields.len() < 2 || s.routines.schedule["kind"] != "every" { return; }
    let Some(&hours) = EVERY_HOURS_CHOICES.get(at) else { return; };
    s.routines.schedule["hours"] = json!(hours);
    s.routines.fields[1].replace_text(hours.to_string());
}
fn every_hours_select<'a>(s: &State, options: &'a [SelectOption]) -> Select<'a> {
    let hours = s.routines.schedule["hours"].as_u64();
    Select {
        key: ROUTINE_EVERY, label: "Hours between runs",
        current: EVERY_HOURS_CHOICES.iter().position(|&h| Some(h) == hours),
        options, disabled: false, width: 0.0, choose: choose_every_hours,
    }
}
fn every_hours_menu(s: &State, p: &Palette) -> Option<El> {
    if s.routines.fields.is_empty() || s.routines.schedule["kind"] != "every" { return None; }
    let options = every_hours_options();
    crate::settings_panel::components::select_menu(
        &crate::look::controls::Look::of(p), s, every_hours_select(s, &options),
    )
}
fn every_hours_field(s: &State, l: &crate::look::controls::Look) -> El {
    let options = every_hours_options();
    let words = s.routines.schedule["hours"].as_u64().map(hours_words).unwrap_or_default();
    // A saved out-of-list interval is readable without adding a seventh choice.
    routine_select_face_words(s, l, every_hours_select(s, &options), &words, true)
}

// RoutineDialog.tsx:630–632,666–668,681–684,717–719 adopt only a valid
// controlled input. Rune's text editor can keep an incomplete draft/caret,
// but that draft must never replace the last valid schedule.
fn schedule_edit_seats<'a>(schedule: &Value, parameter: &'a str) -> (&'a str, &'a str) {
    if schedule["kind"] == "once" {
        parameter.split_once('T').unwrap_or((parameter, ""))
    } else {
        (parameter, "")
    }
}
fn valid_schedule_parameter(panel: &Panel) -> Option<Value> {
    let mut candidate = panel.schedule.clone();
    let draft = &panel.fields.get(1)?.text;
    let key = match candidate["kind"].as_str()? {
        "daily" | "weekly" => "at",
        "once" => "on",
        "files" => "folder",
        _ => return None,
    };
    let typed = match key {
        "on" => format!("{draft}T{}", panel.once_time.text),
        "folder" => draft.trim().to_owned(),
        _ => draft.clone(),
    };
    let words = typed.as_str();
    // Shared schedule.ts:40–50: exact complete ASCII local date/time,
    // not a locale-dependent free-form parse. The core checks real ranges
    // and calendar dates (including the local DST gap).
    let digits = |bytes: &[u8]| bytes.iter().all(u8::is_ascii_digit);
    let hhmm = |b: &[u8]| b.len() == 5 && b[2] == b':' && digits(&b[..2]) && digits(&b[3..]);
    if key == "at" && !hhmm(words.as_bytes()) { return None; }
    if key == "on" {
        let b = words.as_bytes();
        if !(b.len() == 16 && b[4] == b'-' && b[7] == b'-' && b[10] == b'T'
            && digits(&b[..4]) && digits(&b[5..7]) && digits(&b[8..10]) && hhmm(&b[11..])
            && &b[..4] >= &b"0100"[..]) {
            return None;
        }
    }
    candidate[key] = json!(words);
    locust_core::routines::schedule::valid(&candidate).then_some(candidate)
}
fn schedule_for_save(panel: &Panel) -> Value {
    valid_schedule_parameter(panel).unwrap_or_else(|| panel.schedule.clone())
}
fn schedule_parameter_edit(s: &mut State) -> &mut TextEdit {
    // Rune accessors borrow the field before an edit. Retain the previous
    // complete value before giving it to the next edit; Save and the visible
    // warnings also inspect the current draft, so the last edit needs no poll.
    if let Some(valid) = valid_schedule_parameter(&s.routines) {
        s.routines.schedule = valid;
    }
    &mut s.routines.fields[1]
}
fn once_time_edit(s: &mut State) -> &mut TextEdit {
    if let Some(valid) = valid_schedule_parameter(&s.routines) {
        s.routines.schedule = valid;
    }
    &mut s.routines.once_time
}

fn schedule_detail(l: &crate::look::controls::Look, words: &str) -> El {
    // shell.css:24–29,54–56,4053–4058: inherited 13.5px body and
    // prose leading, with the mono family; not the smaller dialog note.
    text(words).font(type_::BODY_INHERITED.mono().lh(type_::BODY_INHERITED.size * 1.55))
        .color(l.c("text-muted")).wrap()
}
/// Shared typed local-clock seat. A Once date and time are separate editors
/// inside one labelled input shell; neither can reset the other.
fn clock_seat(l: &crate::look::controls::Look, edit: &TextEdit, width: f32, key: &str, label: &str) -> El {
    text_input(edit, l.ty.control.mono()).single_line().h(26.0).w(width).px(3.0)
        .color(l.c("text-primary"))
        .key(key).label(label).focus_ring(3.0, 0.0, l.c("focus-glow"))
}

#[inline(never)]
fn once_clock_field(s: &State, l: &crate::look::controls::Look) -> El {
    let fields = row().key("routine-schedule-once-clock").role("group").label("Date and time")
        .w(220.0).h(34.0).px(11.0).py(2.0).gap(l.t.px("space-1")).center_y()
        .radius(l.t.px("radius-button")).border(1.0, l.c("border-card")).border_layout()
        .fill(l.c("bg-raised"))
        .child(clock_seat(l, &s.routines.fields[1], 110.0, "routine-schedule-value-once", "Date")
            .help("YYYY-MM-DD").on_edit(schedule_parameter_edit))
        .child(clock_seat(l, &s.routines.once_time, 65.0, "routine-schedule-once-time", "Time of day")
            .help("HH:MM").on_edit(once_time_edit));
    row().gap(l.t.px("space-1")).center_y().flex_wrap()
        .child(schedule_detail(l, "on")).child(fields)
}

/// Shared typed input for daily/weekly, once, and the independently typed
/// watched-folder field. No browser calendar popup is fabricated.
#[inline(never)]
fn schedule_parameter_field(s: &State, l: &crate::look::controls::Look, kind: &str) -> El {
    if kind == "once" { return once_clock_field(s, l); }
    let (before, label, width) = if kind == "files" {
        ("in the folder", "The folder it watches", 220.0)
    } else {
        ("at", "Time of day", 112.0)
    };
    let mut input = dialog_line_input(l, text_input(&s.routines.fields[1], l.ty.control.mono()))
        .w(width).py(2.0).key(format!("routine-schedule-value-{kind}")).label(label)
        .on_edit(schedule_parameter_edit);
    if kind != "files" { input = input.help("HH:MM"); }
    row().gap(l.t.px("space-1")).center_y().flex_wrap()
        .child(schedule_detail(l, before)).child(input)
}

#[inline(never)]
fn editor_schedule(s: &State, p: &Palette, l: &crate::look::controls::Look) -> El {
    let panel = &s.routines;
    let mut schedule = col().key("routine-schedule").w_full().gap(8.0)
        .child(field_label(l, "Runs on its own"));
    let mut kinds = Vec::new();
    for (kind, label) in [
        ("off", "When I press Run"),
        ("every", "Every few hours"),
        ("daily", "Daily"),
        ("weekly", "On set days"),
        ("once", "Once"),
        ("files", "On a new file"),
        ("hook", "When a link is called"),
    ] {
        let selected =
            panel.schedule["kind"] == kind || (kind == "off" && panel.schedule.is_null());
        kinds.push(segment(l, &format!("routine-schedule-kind-{kind}"), label, selected).label(label)
            .on_press(move|s:&mut State|{
            if s.routines.schedule["kind"]==kind || (kind=="off" && s.routines.schedule.is_null()) {return;}
            s.settings_panel.select.close(ROUTINE_EVERY);
            s.routines.schedule=match kind {"every"=>json!({"kind":"every","hours":4}),"daily"=>json!({"kind":"daily","at":"09:00"}),"weekly"=>json!({"kind":"weekly","days":[1,2,3,4,5],"at":"09:00"}),"once"=>json!({"kind":"once","on":chrono::Local::now().date_naive().succ_opt().expect("tomorrow in the local calendar").format("%Y-%m-%dT09:00").to_string()}),"files"=>json!({"kind":"files","folder":"inbox"}),"hook"=>json!({"kind":"hook"}),_=>Value::Null};
            let value=if kind=="every"{"4".into()}else if kind=="once"{s.routines.schedule["on"].as_str().unwrap_or("").to_owned()}else if kind=="files"{"inbox".into()}else if kind=="hook"{String::new()}else{"09:00".into()};
            let (date, time) = schedule_edit_seats(&s.routines.schedule, &value);
            s.routines.fields[1] = field(date);
            s.routines.once_time = field(time);
            if kind == "hook"
                && let Some(id) = s.routines.entry["routineId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned)
            {
                read_hook(s, &id, false);
            }
        }));
    }
    let kind = panel.schedule["kind"].as_str().unwrap_or("");
    let mut first = row().gap(l.t.px("space-2")).center_y().flex_wrap().w_full()
        .child(segments(l, "routine-schedule-track", "Runs on its own", kinds));
    if kind == "every" {
        first = first.child(row().gap(l.t.px("space-1")).center_y()
            .child(schedule_detail(l, "every")).child(every_hours_field(s, l)));
    } else if kind == "daily" {
        first = first.child(schedule_parameter_field(s, l, kind));
    }
    schedule = schedule.child(first);
    if kind == "hook" {
        schedule = schedule.child(hook_link_view(s, p));
    }
    if kind == "files" || kind == "once" {
        schedule = schedule.child(schedule_parameter_field(s, l, kind));
    }
    // Save keeps the last whole time, so a half-typed one is said rather than swapped without a word.
    if matches!(kind, "daily" | "weekly" | "once") && valid_schedule_parameter(panel).is_none() {
        let words = if kind == "once" {
            "That is not a whole date and time yet, so the last one is kept. Write them like 2026-12-31 and 09:30."
        } else {
            "That is not a whole time yet, so the last one is kept. Write it like 09:30."
        };
        schedule = schedule.child(schedule_detail(l, words).key("routine-time-invalid"));
    }
    if kind == "files" && valid_schedule_parameter(panel).is_none() {
        schedule = schedule.child(schedule_detail(l, "A folder inside the project, by name, such as inbox.")
            .key("routine-files-invalid"));
    }
    if kind == "once" {
        let now = chrono::Local::now();
        if locust_core::routines::schedule::next(&schedule_for_save(panel), now, now).is_none() {
            schedule = schedule.child(schedule_detail(l, "That time has passed, so it will not run on its own.")
                .key("routine-once-past"));
        }
    }
    if kind == "files" {
        // SAID FROM THE MODE IT HAS (0.530): a file routine's line once promised it changed nothing under a line
        // saying "always Edit", and the run wrote receipts at once. It follows the choice above now.
        let follows = if s.routines.reads_only == Some(true) {
            "It reads the file and changes nothing."
        } else if s.routines.entry["inCopy"] == true {
            "It may change files in its copy; nothing lands in the folder until you keep it."
        } else {
            "It may change files, and what it changes lands in the folder straight away."
        };
        schedule = schedule.child(
            text(format!("A file that lands there starts a run once it stops changing, up to six an hour, and the run is told its name. What is there already starts nothing. {follows}"))
                .key("routine-files-note")
                .font(type_::BODY.lh(type_::BODY.size * 1.5))
                .color(p.muted)
                .wrap(),
        );
    }
    if kind == "weekly" {
        let mut days = Vec::new();
        for (day, label) in [
            (1, "Mon"),
            (2, "Tue"),
            (3, "Wed"),
            (4, "Thu"),
            (5, "Fri"),
            (6, "Sat"),
            (0, "Sun"),
        ] {
            let selected = panel.schedule["days"]
                .as_array()
                .is_some_and(|ds| ds.contains(&json!(day)));
            days.push(
                segment(l, &format!("routine-schedule-day-{day}"), label, selected).role("button").label(label)
                    .on_press(move |s: &mut State| {
                        let mut ds = s.routines.schedule["days"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default();
                        if selected {
                            // RoutineDialog.tsx:650–651: the last day stays on.
                            if ds.len() <= 1 { return; }
                            ds.retain(|d| d != day);
                        } else {
                            ds.push(json!(day));
                        }
                        ds.sort_by_key(|d| d.as_u64());
                        s.routines.schedule["days"] = json!(ds);
                    }),
            );
        }
        schedule = schedule.child(row().gap(l.t.px("space-2")).center_y().flex_wrap().w_full()
            .child(segments(l, "routine-schedule-days", "Days it runs", days).role("group"))
            .child(schedule_parameter_field(s, l, kind)));
    }
    if !panel.schedule.is_null() && kind != "hook" {
        let who = s.teammates.iter().find(|t| panel.entry["teammateId"] == t.id.as_str()).map_or("the teammate", |t| t.name.as_str());
        let mut note = row().gap(0.0).flex_wrap().key("routine-schedule-note").child(
            text(format!("Only while Locust is open, and only when {who} is free. A run missed while Locust was closed happens once, the next time it is open."))
                .font(type_::BODY.lh(type_::BODY.size * 1.5))
                .color(p.muted)
                .wrap().shrink().max_w_frac(1.0),
        );
        // Where it runs (0.512), the whole path on hover.
        if let Some((name, path)) = editor_folder(s) {
            note = note.child(text(format!(" On a schedule it runs in {name}.")).key("routine-schedule-folder").help(path).font(type_::BODY.lh(type_::BODY.size * 1.5)).color(p.muted).wrap().shrink().max_w_frac(1.0));
        }
        schedule = schedule.child(note);
    }
    schedule
}

fn editor_view(s: &State, p: &Palette) -> El {
    let panel = &s.routines;
    let l = crate::window_glass::dialog_look(s, p.dark);
    let refusal = save_refusal(s);
    let mut editor = col().w_full().gap(18.0);
    // RoutineDialog.tsx:237–249; .lc-dialog__fields, .lc-fieldlabel and .lc-input.
    editor = editor.child(col().key("routine-editor-name-field").w_full().gap(l.t.px("space-4"))
        .child(text("Name").font(TextStyle { weight: 600.0, ..type_::BODY }).color(l.c("text-secondary")))
        .child(dialog_line_input(&l, text_input(&panel.fields[0], l.ty.control))
            .key("routine-editor-name").label("Name").placeholder("Nightly tidy", l.c("text-muted"))
            .on_edit(|s: &mut State| &mut s.routines.fields[0])));

    // RoutineDialog.tsx:253–424. Name, existing owner's route, permission
    // choices and running note, then the new-owner picker when needed.
    if !panel.new_runner_prompt && !panel.choose_runner {
        editor = editor.child(runner_choice(s, p));
    }
    if let Some(may) = may_do_view(s, p) {
        editor = editor.child(may);
    }
    editor = editor.child(where_and_goal(s, p));
    if edited_while_running(&panel.entry) {
        editor = editor.child(form_note(&l, RUNNING_NOTE).key("routine-running-note"));
    }
    if panel.new_runner_prompt || panel.choose_runner {
        editor = editor.child(runner_choice(s, p));
    }
    let max_steps = locust_core::routine_draft::MAX_ROUTINE_STEPS;
    let count = format!("Steps {} of {max_steps}", panel.steps.len());
    let title = field_label(&l, count.clone()).key("routine-step-count")
        .spans(vec![rune::Span::new("Steps ".len(), count.len()).color(l.c("text-muted"))]);
    let mut steps = col().key("routine-steps").w_full().gap(8.0).child(title);
    // RoutineDialog.tsx:454–540; shell.css:17201–17271. The number, field
    // and Remove share one row; its lower lines start under the text field.
    for (i, step) in panel.steps.iter().enumerate() {
        let number_width = 1.4 * type_::BODY_INHERITED.size;
        let label = format!("Step {}", i + 1);
        let warning = locust_core::hand_off::step_too_long_notice(&step.text);
        let area = form_area(&l, step, 2.0).min_h(3.2 * type_::BODY_INHERITED.size)
            .key(format!("routine-step-{i}")).label(label).invalid(warning.is_some())
            .on_edit(move |s: &mut State| &mut s.routines.steps[i]);
        let area = rune::resize_textarea_vertical(area, step, rune::VerticalTextarea {
            initial_height: 52.0, min_height: 3.2 * type_::BODY_INHERITED.size,
            handle_key: format!("routine-step-resize-{i}"),
        }, move |s: &mut State| s.routines.steps.get_mut(i));
        let mut field = col().grow(1.0).min_w(0.0).gap(8.0).child(area)
            .child(step_choices(s, i, p));
        if let Some(warning) = warning {
            field = field.child(text(warning).key(format!("routine-step-too-long-{i}")).role("status")
                // RoutineDialog.tsx:535, shell.css:17229–17234,19019–19021.
                .font(type_::BODY.lh(type_::BODY.size * 1.4)).color(l.c("amber-text")).wrap());
        }
        let held = step.text.clone();
        let remove = crate::look::controls::ghost_button(&l, "Remove").px(0.5 * type_::BODY_INHERITED.size)
            .key(format!("routine-step-remove-{i}")).label(format!("Remove step {}", i + 1))
            .on_press(move |s: &mut State| {
                if s.routines.fields.is_empty() || s.routines.steps.get(i).is_none_or(|step| step.text != held) { return; }
                close_step_owner_picks(s); // The remaining step indices shift.
                s.routines.step_slots_generation = s.routines.step_slots_generation.wrapping_add(1);
                s.routines.steps.remove(i);
                for key in ["handOffs", "stepRoles"] {
                    if let Some(rows) = s.routines.entry[key].as_array_mut() && i < rows.len() { rows.remove(i); }
                }
            });
        steps = steps.child(row().key(format!("routine-step-row-{i}")).w_full().items_start()
            .gap(0.5 * type_::BODY_INHERITED.size)
            .child(text((i + 1).to_string()).key(format!("routine-step-number-{i}")).font(type_::BODY.mono())
                .color(l.c("text-muted")).w(number_width).pt(0.55 * type_::BODY_INHERITED.size).align(rune::Align::End))
            .child(field).child(remove));
    }
    let mut add_step = ghost("Add a step", p).key("routine-step-add");
    if panel.steps.len() >= max_steps {
        add_step = add_step.disabled(true).focusable(false).help(format!("A routine holds {max_steps} steps at most"));
    } else {
        add_step = add_step.on_press(move |s: &mut State| {
            if !s.routines.fields.is_empty() && s.routines.steps.len() < max_steps {
                s.routines.step_slots_generation = s.routines.step_slots_generation.wrapping_add(1);
                s.routines.steps.push(step_field(""));
            }
        });
    }
    editor = editor.child(steps.child(add_step));
    // RoutineDialog.tsx:750: a write refusal is part of the dialog,
    // not a shelf notice buried behind its scrim.
    editor = editor.child(editor_schedule(s, p, &l));
    editor = editor.child(inputs_editor(s, p));
    if panel.truncated {
        editor = editor.child(text(format!("This conversation had more turns than a routine can hold, so the first {} are here.", locust_core::routine_draft::MAX_ROUTINE_STEPS))
            .key("routine-truncated").font(type_::BODY.lh(type_::BODY.size * 1.5)).color(l.c("text-muted")).wrap());
    }
    let mut note = "Each step runs only after the one before it finishes. A step that fails ends the routine there.".to_owned();
    if panel.steps.len() > 1 {
        note.push_str(" A step set to wait for your OK starts when you go ahead on the routine’s card, and your phone and chat apps are told.");
    }
    if s.teammates.len() > 1 || (panel.opened_as_chain && !s.teammates.is_empty()) {
        note.push_str(" A step handed to another teammate is given the answer of the step before it; a checker must approve for the run to count as done.");
    }
    editor = editor.child(form_note(&l, note).key("routine-steps-note"));
    if let Some(reason) = refusal.as_ref().filter(|why| !why.is_empty() && !(panel.new_runner_prompt && *why == "Choose which teammate runs this routine.")) {
        editor = editor.child(form_note(&l, reason.clone()).key("routine-save-refusal"));
    }
    if !panel.error.is_empty() {
        editor = editor.child(text(panel.error.clone()).key("routine-editor-error")
            .font(type_::BODY).color(l.c("red-text")).wrap());
    }
    let save_words = if editor_title(&panel.entry) == "Edit routine" { "Save changes" } else { "Save routine" };
    let saving = s.routines.write_pending.is_some();
    let disabled = refusal.is_some() || saving;
    let mut save_button = routine_primary(&l, save_words, disabled)
        .key("routine-save").disabled(disabled);
    if saving { save_button = save_button.help("Saving routine").description("Saving routine"); }
    if !disabled {
        let opening = panel.editor_generation;
        let visit = s.page_visit;
        save_button = save_button.on_press(move |s: &mut State| {
                if s.routines.write_pending.is_some() || s.page_visit != visit || s.routines.editor_generation != opening || s.routines.fields.is_empty() { return; }
                if let Some(reason) = save_refusal(s) { s.routines.error = reason; return; }
                let mut entry = s.routines.entry.clone();
                entry["name"] = json!(s.routines.fields[0].text.trim());
                // Blank steps are dropped, each with its own hand-off, and the rest are saved without the spaces around
                // them (RoutineDialog's `kept`).
                let kept: Vec<usize> = s.routines.steps.iter().enumerate()
                    .filter(|(_, step)| !step.text.trim().is_empty()).map(|(at, _)| at).collect();
                entry["steps"] = json!(kept.iter().map(|at| s.routines.steps[*at].text.trim().to_owned()).collect::<Vec<String>>());
                entry["schedule"] = schedule_for_save(&s.routines);
                // Only when it moved: a choice left where it was keeps the mode exactly as saved (App.tsx).
                if let Some(mode) = mode_to_save(s.routines.reads_only, s.routines.saved_reads_only) {
                    entry["mode"] = json!(mode);
                }
                // A new routine takes the route of the teammate just named: what the editor opened on is only for one who
                // has none yet (App.tsx:6955 `named ?? dialog.route`). Their mode comes with it only where it does what
                // the editor SHOWS: "Only read" is never saved as a mode that changes files.
                let picked = s.teammates.iter().find(|t| entry["teammateId"] == t.id.as_str() && t.runtime.is_some());
                if entry["routineId"].as_str().is_none_or(str::is_empty)
                    && let Some(mate) = picked
                    && let Some(new) = entry.as_object_mut()
                {
                    new.remove("route");
                    let theirs_reads = matches!(mate.runs_in.as_str(), "ask" | "plan");
                    let mode = match s.routines.reads_only {
                        // Said even when it is their own: the saved team file may hold a newer mode than this window.
                        Some(true) if theirs_reads => Some(mate.runs_in.as_str()),
                        shown => mode_to_save(shown, Some(theirs_reads)),
                    };
                    match mode {
                        Some(mode) => { new.insert("mode".into(), json!(mode)); }
                        None => { new.remove("mode"); }
                    }
                }
                // Who takes each step, lined up with the steps that are kept.
                let hand_offs = entry["handOffs"].as_array().cloned().unwrap_or_default();
                entry["handOffs"] = json!(kept.iter().map(|at| hand_offs.get(*at).cloned().unwrap_or_else(|| json!({}))).collect::<Vec<Value>>());
                // Only reading has no copy and no goal, whatever was chosen before it: the editor no longer shows them.
                let reads = s.routines.reads_only == Some(true);
                entry["inCopy"] = json!(!reads && entry["inCopy"] == true);
                if reads || entry.get("untilCheck").is_none() {
                    entry["untilCheck"] = Value::Null;
                }
                let inputs_val = serialize_input_rows(&s.routines.input_rows);
                if let Some(obj) = entry.as_object_mut() {
                    // What the template proposed each step for is the editor's alone; a routine never keeps it.
                    obj.remove("stepRoles");
                    if inputs_val.is_empty() {
                        // Omission keeps the old declaration; a changed editor must expressly clear it.
                        if obj.get("inputs").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
                            obj.insert("inputs".into(), Value::Null);
                        } else {
                            obj.remove("inputs");
                        }
                    } else {
                        obj.insert("inputs".into(), Value::Array(inputs_val));
                    }
                }
                request_write(s, WriteAction::Save(entry, opening));
            });
    }
    let title = editor_title(&panel.entry);
    routine_frame(&l, RoutineDialogKind::Editor, title, title, editor, Some(dialog_actions()
        .child(crate::look::controls::ghost_button(&l, "Cancel").key("routine-editor-cancel").on_press(close_editor))
        .child(save_button)))
}

/// Built-in routine files are embedded in this executable, not editable
/// profile files. They never invalidate until the executable changes.
fn shipped_templates() -> &'static [locust_core::routine_templates::RoutineTemplateInfo] {
    static SHIPPED: std::sync::OnceLock<Vec<locust_core::routine_templates::RoutineTemplateInfo>> = std::sync::OnceLock::new();
    SHIPPED.get_or_init(locust_core::routine_templates::list_shipped_templates)
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let panel = &s.routines;
    // The populated shelf's card sits directly under the screen header:
    // AutomationsScreen.tsx:179–190, 281–282 and shell.css:17474–17478
    // give it a margin, not a second top inset around the scrolling body.
    let plain_shelf = panel.file["routines"].as_array().is_some_and(|rows| !rows.is_empty())
        && panel.said.is_empty() && panel.error.is_empty();
    let shelf_inset = crate::look::controls::Look::of(p).t.px("space-7");
    let mut body = col().key("routines-body").w_full().px(shelf_inset)
        .pt(if plain_shelf { 0.0 } else { 14.0 }).pb(22.0).gap(12.0);
    if !panel.said.is_empty() {
        body = body.child(text(panel.said.clone()).font(type_::LABEL).color(p.secondary).wrap().key("routines-said"));
    }
    if panel.fields.is_empty() && !panel.error.is_empty() {
        body = body.child(
            text(panel.error.clone())
                .font(type_::LABEL)
                .color(p.red)
                .wrap(),
        );
    }
    if let Some(rs) = panel.file["routines"].as_array() {
        if rs.is_empty() {
            body = body.child(empty_shelf(s, p, shipped_templates()));
        }
        let known = known_folders(s);
        let l = crate::look::controls::Look::of(p);
        // `.lc-routinelist.lc-settingcard` (AutomationsScreen.tsx:281): ONE card of rows -- the card edge, its radius,
        // raised -- 24 in from each side (the page's own padding) and 8 under what is above it.
        let mut list = col()
            .key("routine-list")
            .w_full()
            .mt(l.t.px("space-4"))
            .border(1.0, l.c("border-card"))
            .radius(l.t.px("radius-card"))
            .clip_rounded(l.t.px("radius-card"))
            .border_layout()
            .fill(l.c("bg-raised"));
        let offer = if !rs.is_empty()
            && let Some(on_save) = panel.save_from_shelf
            && let Some(first) = locust_core::routine_draft::savable_conversations(&s.recent, 1).into_iter().next()
        {
            Some((on_save, first.id.clone()))
        } else {
            None
        };
        let shipped = shipped_templates();
        let templates = !rs.is_empty() && !shipped.is_empty();
        let mut ordered: Vec<&Value> = rs.iter().collect();
        ordered.sort_by(|a, b| shelf_order(a).cmp(&shelf_order(b)));
        let rows_after = usize::from(offer.is_some()) + usize::from(templates);
        let open = s.home.folder_path.as_deref().and_then(|raw| shown_folder_path(s, raw));
        for (at, r) in ordered.iter().copied().enumerate() {
            let last = at + 1 == ordered.len() && rows_after == 0;
            list = list.child(routine_row(s, r, &known, open.as_deref(), last, &l, p));
        }
        // The entrance stays once there are routines (AutomationsScreen.tsx:446-466 `lc-routinerow lc-routineadd`), only
        // when there is a finished conversation to save and the screen can open the save dialog.
        if let Some((on_save, first_id)) = offer {
            list = list.child(
                add_row(&l, "routine-save-from-conversation-offer", "routine-save-from-conversation-title", "Save a routine from a finished conversation", "Right-click any conversation, then Save as routine", Some("routine-save-from-conversation-hint"), !templates)
                    .on_press(move |s: &mut State| on_save(s, &first_id)),
            );
        }
        // The starter routines stay a row away once the shelf has routines (AutomationsScreen.tsx:468-478): the add row
        // names the first few and opens the picker.
        if templates {
            list = list.child(
                add_row(&l, "routine-templates-open", "routine-templates-title", "Start from a template", &locust_core::routine_templates::templates_line(shipped), Some("routine-templates-line"), true)
                    .on_press(|s: &mut State| s.routines.templates_open = true),
            );
        }
        // The note sits 16 under the list (`.lc-screen__note` margin-top), not the page's gap plus 16.
        let mut tail = col().key("routines-tail").w_full();
        if !rs.is_empty() {
            tail = tail.child(list);
        }
        // Electron's screen note has no side margin (shell.css:11605–11612),
        // unlike the list (17474–17478). Job232 seats it on the same inset
        // instead of against the sidebar; the vertical gap is unchanged.
        body = body.child(tail.child(login_note(s, p)));
    }
    col()
        .key("routines-shelf")
        .label("Routines")
        .w_full()
        .h_full()
        .child(routines_header(s, p))
        .child(col().key("routines-scroll").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).child(body))
}

/// ArmedButton's `SETTLE_MS` (ArmedButton.tsx:17): the second click of a double-click is not a second decision.
pub(super) const REMOVE_SETTLE: std::time::Duration = std::time::Duration::from_millis(400);
/// What the armed Remove says it will do (AutomationsScreen.tsx:403 `armedLabel`).
pub(super) const REMOVE_ARMED: &str = "Remove for good?";

/// AutomationsScreen's order (AutomationsScreen.tsx:117-124): a routine held mid-attempt first, then the scheduled ones
/// -- those happen without anybody here -- then by name.
fn shelf_order(r: &Value) -> (u8, u8, String, String) {
    let held = r.get("execution").filter(|e| e.is_object()).is_some_and(|e| e["status"] != "abandoned" && e["status"] != "running");
    let scheduled = r.get("schedule").is_some_and(|v| !v.is_null());
    let name = r["name"].as_str().unwrap_or("").to_owned();
    (u8::from(!held), u8::from(!scheduled), name.to_lowercase(), name)
}

/// `routineAwaitsReview` (shared/routine-recovery.ts:9-12): an attempt that is not abandoned.
fn awaits_review(r: &Value) -> bool {
    r.get("execution").filter(|e| e.is_object()).is_some_and(|e| e["status"] != "abandoned")
}

fn can_remove(s: &State, id: &str) -> bool {
    s.routines.file["routines"].as_array().into_iter().flatten()
        .any(|r| r["routineId"] == id && !awaits_review(r))
}

fn disarm_remove(s: &mut State, id: &str) -> bool {
    if s.routines.armed_remove.as_ref().is_some_and(|(armed, _)| armed == id) {
        s.routines.armed_remove = None;
        true
    } else {
        false
    }
}

/// The Remove an ArmedButton is (ArmedButton.tsx:58-67): the first press arms it, and only a second press a settle
/// later removes. Nothing is removed while the routine waits for review.
pub(super) fn press_remove(s: &mut State, id: &str) {
    if s.routines.write_pending.is_some() { return; }
    if !can_remove(s, id) {
        disarm_remove(s, id);
        return;
    }
    match &s.routines.armed_remove {
        Some((armed, at)) if armed == id => {
            if at.elapsed() < REMOVE_SETTLE {
                return;
            }
            s.routines.armed_remove = None;
            request_write(s, WriteAction::Remove(id.to_owned()));
        }
        _ => s.routines.armed_remove = Some((id.to_owned(), std::time::Instant::now())),
    }
}

/// `.lc-ghostbutton.lc-iconbutton` (shell.css:17792-17808, after `.lc-ghostbutton` 11281): a 28 square holding one 14
/// glyph, its edge transparent, the button radius, muted; on hover the strong hover surface and the primary ink.
fn icon_button(l: &crate::look::controls::Look, icon: &'static rune::Icon, label: String, help: &str) -> El {
    let side = 28.0;
    crate::look::press::css_icon_button(row()
        .size(side, side)
        .center()
        .radius(l.t.px("radius-button"))
        .border(1.0, Color::TRANSPARENT)
        .hover(l.c("hover-surface-strong"))
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .role("button")
        .label(label)
        .help(help.to_owned())
        .child(crate::look::controls::glyph(l, icon, 14.0, Some(l.c("text-muted"))).group_color(l.c("text-primary"))))
}

/// One routine as the Routines screen draws it (AutomationsScreen.tsx:289-436, `.lc-automations .lc-routinerow`,
/// shell.css:17502-17605): one line -- the teammate's face, the name over its meta, the schedule chip, Run, then Export,
/// Pause, Edit and Remove -- with its recovery and kept-changes cards across the row under it.
fn routine_row(s: &State, r: &Value, known: &[locust_core::folders::KnownFolder], open: Option<&str>, last: bool, l: &crate::look::controls::Look, p: &Palette) -> El {
    let panel = &s.routines;
    let id = r["routineId"].as_str().unwrap_or("").to_owned();
    let name = r["name"].as_str().unwrap_or("Routine").to_owned();
    let owner = s.teammates.iter().find(|t| r["teammateId"] == t.id.as_str());
    let (gap, pad_y, pad_x) = (l.t.px("space-3"), l.t.px("space-3"), l.t.px("space-4"));
    // The name, mono meta and schedule all inherit the body's unitless leading
    // (shell.css:24–30,17441–17458,17490–17498,17850–17853).
    let font = |token, weight| {
        let size = l.t.px(token);
        TextStyle { size, weight, line_height: size * type_::LEADING, ..l.ty.body }
    };
    let description = font("text-description", 400.0);
    let steps = r["steps"].as_array().map(|steps| steps.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n\n")).unwrap_or_default();
    // The name (14, 500, the name ink) over its meta (13 mono muted, one line), then what its last run left.
    let mut meta = row().w_full().min_w(0.0).child(
        text(format!("{} · {}", crate::routines::routine_chain_with_models(r, &s.teammates), crate::routines::run_summary(r)))
            .key(format!("routine-chain-{id}"))
            .font(description.mono())
            .color(l.c("text-muted"))
            .truncate()
            .shrink(),
    );
    if let Some((folder, path)) = routine_folder_label(r, known) {
        meta = meta.child(text(format!(" · in {folder}")).key(format!("routine-folder-{id}")).help(path).font(description.mono()).color(l.c("text-muted")).truncate().shrink());
    }
    let control = font("text-control", 500.0);
    let failed_ink = TextStyle { size: l.t.px("text-control"), weight: 400.0, line_height: 0.0, ..l.ty.body };
    let mut name_col = col()
        .key(format!("routine-name-{id}"))
        .gap(2.0)
        .mt((32.0-control.line_px())/2.0)
        .grow(1.0)
        // Keep the existing flexible name column. Only when it would lose
        // even its first character and ellipsis do the reading columns
        // share the shortage with the schedule.
        .min_w(rune::text::measure(&format!("{}…", name.chars().next().unwrap_or('…')), &[], control, None).0)
        .child(text(name.clone()).key(format!("routine-title-{id}")).help(steps).font(control).color(l.c("text-name")).truncate())
        .child(meta);
    if let Some(failed) = r["lastFailed"].as_str() {
        name_col = name_col.child(text(format!("Last run: {failed}")).key(format!("routine-failed-{id}")).mt(2.0).font(failed_ink).color(l.c("amber-text")).wrap_anywhere());
    }
    for entry in r["history"].as_array().into_iter().flatten() {
        if let Some(calls) = entry["hookCalls"].as_u64() {
            name_col = name_col.child(
                text(format!("{calls} link calls were not run: calls are kept at most a week, with room for the newest 200 letters."))
                    .mt(2.0)
                    .font(failed_ink)
                    .color(l.c("amber-text"))
                    .wrap_anywhere(),
            );
        }
    }
    // Scheduled in Approve each (0.591): fired while nobody is there, it waits on its first card. Said here, quietly.
    if let Some(waits) = crate::routines::waits_for_you(r) {
        name_col = name_col.child(text(waits).key(format!("routine-waits-{id}")).mt(2.0).font(failed_ink).color(l.c("text-muted")).wrap_anywhere());
    }
    // The schedule as a chip, `no schedule` when it has none (AutomationsScreen.tsx:344-346, shell.css:17599-17608).
    let under_way = r.get("execution").is_some_and(|e| !e.is_null() && e["status"] != "abandoned");
    let on_its_own = r.get("schedule").filter(|v| !v.is_null() && r["paused"] != true && !under_way && !r["missedAt"].is_string());
    let elsewhere = on_its_own.zip(owner).and_then(|(schedule, mate)| {
        let own = mate.folder.as_deref().filter(|own| !own.trim().is_empty());
        let resolved = own.and_then(|raw| shown_folder_path(s, raw));
        let folder = waits_for_folder(r, if own.is_some() { resolved.as_deref() } else { open }, known)?;
        Some(format!("{} · only while {} works in {folder}", crate::routines::schedule::label(schedule), mate.name))
    });
    let when = elsewhere.or_else(|| crate::routines::schedule::summary(r, chrono::Local::now())).unwrap_or_else(|| "no schedule".to_owned());
    let chip = row()
        .key(format!("routine-sched-{id}"))
        .mt((32.0-description.mono().line_px()-6.0)/2.0)
        .center_y()
        .px(l.t.px("space-2"))
        .py(2.0)
        .border(1.0, l.c("border-strong"))
        .border_layout()
        .radius(l.t.px("radius-control"))
        // The decided full armed Remove label must keep its seat on a narrow shelf.
        // Give the reading columns room to shrink, not the action group.
        .shrink()
        .child(text(when.clone()).key(format!("routine-when-{id}")).font(description.mono()).color(l.c("text-muted"))
            .truncate().shrink().help_when_truncated(when));
    let missed_now = r["missedAt"].is_string() && r.get("execution").filter(|e| !e.is_null()).is_none_or(|e| e["status"] == "abandoned");
    let run = id.clone();
    let run_button = run_button(s, r, if missed_now { "Run now" } else { "Run" }, p).key(format!("routine-run-{id}")).on_press(move |s: &mut State| start_run(s, &run));
    // `.lc-routinerow__meta` holding Export, Pause (only with a schedule), Edit and Remove (AutomationsScreen.tsx:364-409).
    let export_entry = r.clone();
    let mut actions = row().key(format!("routine-actions-{id}")).gap(l.t.px("space-2")).center_y().child(
        ghost("Export", p).key(format!("routine-export-{id}")).role("button").label(format!("Export {name}")).on_press_tx(move |s: &mut State, tx: &mut Tx| {
            begin_export_routine(s, export_entry.clone(), tx);
        }),
    );
    if r.get("schedule").is_some_and(|v| !v.is_null()) {
        let paused = r["paused"] == true;
        let pause = id.clone();
        let (icon, label, help) = if paused {
            (&crate::look::icons::PLAY, format!("Resume {name}"), "Resume: it goes on its own again, counting from now")
        } else {
            (&crate::look::icons::PAUSE, format!("Pause {name}"), "Pause: it stops going on its own; Run still runs it")
        };
        actions = actions.child(icon_button(l, icon, label, help).key(format!("routine-pause-{id}")).on_press(move |s: &mut State| {
            let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            let r = s.data.as_ref().ok_or("No native data folder".into()).and_then(|store| crate::routines::pause(store, &pause, !paused, &at));
            result(s, r);
        }));
    }
    let entry = r.clone();
    actions = actions.child(icon_button(l, &crate::look::icons::PENCIL, format!("Edit {name}"), "Edit routine").key(format!("routine-edit-{id}")).on_press(move |s: &mut State| edit(s, entry.clone())));
    // H2: asks first, and not while the routine waits for review (AutomationsScreen.tsx:398-408).
    let waiting = awaits_review(r);
    let writing = panel.write_pending.is_some();
    let armed = !waiting && !writing && panel.armed_remove.as_ref().is_some_and(|(armed, _)| *armed == id);
    let remove_help = if armed {
        REMOVE_ARMED
    } else if waiting {
        "Waiting for your review: check it and abandon it before removing it"
    } else if writing {
        "Saving routine"
    } else {
        "Remove routine"
    };
    // ArmedButton.tsx:50–52,71–73 names the full confirmation. Electron keeps its 28-point icon box and clips the
    // words to "for" (shell.css:11272–11282,17683–17693); here the armed question reads whole, drawn as Team's armed
    // Remove is (people_panel.rs, a 26-point red-tinted button): a decided difference (Big Brother, 21 Dec 2026).
    let side = 28.0;
    let border = 1.0;
    let mut remove = row().key(format!("routine-remove-{id}"));
    remove = if armed {
        remove.h(26.0).px(l.t.px("space-3")).center().fill(l.c("red-tint")).border(border, l.c("red-border")).border_layout()
    } else {
        remove.size(side, side).center().border(border, Color::TRANSPARENT)
    };
    let mut remove = remove
        .radius(l.t.px("radius-button"))
        // shell.css:17707–17712: keyboard focus gets the same red wash
        // and glyph ink as pointer hover, without arming the button.
        .hover(l.c("red-tint"))
        .hover_group_focus()
        .focusable(!waiting && !writing)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .role("button")
        .label(if armed { REMOVE_ARMED.to_owned() } else { format!("Remove {name}") })
        .help(remove_help.to_owned());
    remove = if armed {
        remove.child(text(REMOVE_ARMED).key(format!("routine-remove-armed-{id}")).font(type_::LABEL).color(l.c("red-text")).single_line())
    } else {
        remove.child(crate::look::controls::glyph(l, &crate::look::icons::CLOSE, 14.0, Some(l.c("text-muted"))).group_color(l.c("red-text")))
    };
    remove = if waiting || writing {
        remove.disabled(true).opacity(0.45).description(remove_help)
    } else {
        let gone = id.clone();
        let blur = id.clone();
        let escape = id.clone();
        crate::look::press::css_icon_button(remove)
            // ArmedButton.tsx:54-58: leaving this button takes back only its own question.
            .on_focus_change_before_next_input(move |s: &mut State, focused, _| {
                if !focused { disarm_remove(s, &blur); }
            })
            .on_press(move |s: &mut State| press_remove(s, &gone))
            .on_key(move |s: &mut State, key: &KeyEvent, _: &mut Tx| {
                key.key == Key::Escape && disarm_remove(s, &escape)
            })
    };
    actions = actions.child(remove);
    let mut face = el().size(22.0, 22.0).key(format!("routine-face-{id}"));
    if let Some(mate) = owner {
        face = crate::look::faces::worn_face(s, &format!("routine-{id}"), &mate.id, &mate.name, s.looks.get(&mate.id), 22.0, l)
            .key(format!("routine-face-{id}"));
    }
    let mut line = row().key(format!("routine-line-{id}")).w_full().gap(gap).items_start();
    if owner.is_some() {
        // First line, not the centre of the whole (possibly multi-line)
        // name column. Centre all the first-line seats against Run's 32.
        line = line.child(face.mt((32.0-22.0)/2.0));
    }
    line = line.child(name_col).child(chip).child(run_button).child(actions);
    let mut card = col()
        .key(format!("routine-{id}"))
        .w_full()
        .gap(gap)
        .px(pad_x)
        .py(pad_y)
        .border_sides([0.0, 0.0, if last { 0.0 } else { 1.0 }, 0.0], l.c("border-card"))
        .border_layout()
        .child(line);
    if let Some((said, warn)) = panel.notices.get(&id) {
        card = card.child(text(said.clone()).font(type_::LABEL).color(if *warn { p.amber } else { p.secondary }).wrap());
    }
    card = changes_card(s, r, card, p);
    card = recovery_card(s, r, card, p);
    // The row the Board opened carries the mark that brings it into view (`data-bring-into-view`).
    if panel.focus.as_deref() == Some(id.as_str()) {
        card = card.child(el().size(0.0, 0.0).a11y_hidden().key("routine-bring-into-view"));
    }
    card
}

/// The routine list beneath a teammate's recent conversations (Screens.tsx:850–895).
pub(super) fn team_routines(s: &State, owner: &str, p: &Palette) -> Option<El> {
    let routines = s.routines.file["routines"].as_array()?;
    let mut owned = routines.iter().filter(|r| r["teammateId"] == owner).peekable();
    owned.peek()?;
    let l = crate::look::controls::Look::of(p);
    let replaying = owned.clone().find(|r| r["execution"]["status"] == "running");
    let mut out = col().key(format!("team-routines-{owner}")).w_full().min_w(0.0).gap(l.t.px("space-3"))
        .child(row().px(l.t.px("space-4")).pb(l.t.px("space-2"))
            .child(text("Routines").font(type_::ROSTER_RECENT_LABEL.mono()).color(l.c("text-secondary"))));
    for r in owned {
        let id = r["routineId"].as_str().unwrap_or_default();
        let name = r["name"].as_str().unwrap_or("Routine");
        let steps = r["steps"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join("\n\n");
        let run_id = id.to_owned();
        let run_owner = owner.to_owned();
        let waiting = awaits_review(r);
        let mut run = run_button(s, r, "Run", p).key(format!("team-routine-run-{id}"));
        if let Some(active) = replaying {
            let name = active["name"].as_str().unwrap_or("Routine");
            let execution = &active["execution"];
            let progress = crate::routines::step_label(execution["step"].as_u64().unwrap_or(1),
                execution["of"].as_u64().unwrap_or(1));
            run = run.disabled(true).opacity(0.45).help(format!("{name} is running: {progress}"));
        } else if run_refusal(s, r).is_none() {
            run = run.on_press(move |s: &mut State| {
                let Some(current) = current_team_routine(s, &run_owner, &run_id) else { return };
                if run_refusal(s, current).is_some() || s.routines.file["routines"].as_array().into_iter().flatten()
                    .any(|r| r["teammateId"] == run_owner && r["execution"]["status"] == "running")
                { return; }
                if !locust_core::routine_inputs::parse_inputs_array(&current["inputs"]).unwrap_or_default().is_empty() {
                    crate::pages::show(s, crate::pages::Page::Routines);
                }
                start_run(s, &run_id);
            });
        }
        // Screens.tsx:855–865 and shell.css:17344–17349,17850–17853:
        // the entire name line spans the roster card; inline mono meta is 13px.
        let mut detail = col().key(format!("team-routine-detail-{id}")).w_full().min_w(0.0)
            .child(row().key(format!("team-routine-title-line-{id}")).w_full().min_w(0.0)
                .child(text(name.to_owned()).key(format!("team-routine-title-{id}")).font(type_::BODY_INHERITED)
                    .color(l.c("text-primary")).help(steps).truncate().shrink())
                .child(text(format!(" · {}", crate::routines::run_summary(r))).key(format!("team-routine-meta-{id}"))
                    .font(type_::BODY.mono()).color(l.c("text-muted")).truncate().shrink()));
        detail = recovery_card(s, r, detail, p);
        if let Some(schedule) = crate::routines::schedule::summary(r, chrono::Local::now()) {
            detail = detail.child(text(schedule).key(format!("team-routine-when-{id}"))
                .font(type_::BODY.mono()).color(l.c("text-muted")).truncate());
        }
        let (edit_owner, edit_id) = (owner.to_owned(), id.to_owned());
        let edit_button = ghost("Edit", p).role("button").on_press(move |s: &mut State| {
            let Some(current) = current_team_routine(s, &edit_owner, &edit_id).cloned() else { return };
            crate::pages::show(s, crate::pages::Page::Routines);
            edit(s, current);
        });
        let writing = s.routines.write_pending.is_some();
        let armed = !writing && s.routines.armed_remove.as_ref().is_some_and(|(armed, _)| armed == id);
        let mut remove = ghost(if armed { REMOVE_ARMED } else { "Remove" }, p).role("button")
            .label(if armed { REMOVE_ARMED.to_owned() } else { format!("Remove {name}") });
        if waiting {
            remove = remove.disabled(true).opacity(0.45)
                .help("Waiting for your review: check it and abandon it before removing it");
        } else if writing {
            remove = remove.disabled(true).opacity(0.45).help("Saving routine").description("Saving routine");
        } else {
            let (remove_owner, remove_id, blur, escape) = (owner.to_owned(), id.to_owned(), id.to_owned(), id.to_owned());
            remove = remove
                .on_focus_change_before_next_input(move |s: &mut State, focused, _| {
                    if !focused { disarm_remove(s, &blur); }
                })
                .on_key(move |s: &mut State, key: &KeyEvent, _| key.key == Key::Escape && disarm_remove(s, &escape))
                .on_press(move |s: &mut State| {
                    if current_team_routine(s, &remove_owner, &remove_id).is_some() {
                        press_remove(s, &remove_id);
                    }
                });
        }
        out = out.child(col().key(format!("team-routine-{id}")).w_full().min_w(0.0).gap(6.4)
            .child(detail)
            .child(row().key(format!("team-routine-controls-{id}")).w_full().flex_wrap().items_start().gap(6.4)
                .child(run)
                .child(row().gap(l.t.px("space-2")).child(edit_button).child(remove))));
    }
    Some(out)
}

fn current_team_routine<'a>(s: &'a State, owner: &str, id: &str) -> Option<&'a Value> {
    if !crate::pages::is(s, crate::pages::Page::Team) { return None; }
    s.routines.file["routines"].as_array()?.iter()
        .find(|r| r["routineId"] == id && r["teammateId"] == owner)
}

/// `.lc-routinerow.lc-routineadd` (AutomationsScreen.tsx:446-478, shell.css:17765-17790): a row of the same card, a
/// card-colour line on top, an 18 box holding a 14 +, the title over its meta in mono; the raised-2 fill on hover.
fn add_row(l: &crate::look::controls::Look, key: &str, title_key: &str, title: &str, meta: &str, meta_key: Option<&str>, last: bool) -> El {
    // These are the same two lines as a populated routine row: the name
    // and mono meta both inherit the body leading (shell.css:24–30,17441–17458,17850–17853).
    let font = |token, weight| {
        let size = l.t.px(token);
        TextStyle { size, weight, line_height: size * type_::LEADING, ..l.ty.body }
    };
    let description = font("text-description", 400.0);
    let mut meta_text = text(meta.to_owned()).font(description.mono()).color(l.c("text-muted")).truncate();
    if let Some(k) = meta_key {
        meta_text = meta_text.key(k.to_owned());
    }
    row()
        .key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .w_full()
        .gap(l.t.px("space-3"))
        .items_start()
        .px(l.t.px("space-4"))
        .py(l.t.px("space-3"))
        .border_sides([1.0, 0.0, if last { 0.0 } else { 1.0 }, 0.0], l.c("border-card"))
        .border_layout()
        .hover(l.c("bg-raised-2"))
        .child(
            row()
                .key(format!("{key}-plus"))
                .size(18.0, 18.0)
                .center()
                .border(1.0, l.c("border-strong"))
                .radius(l.t.px("radius-control"))
                .a11y_hidden()
                .child(crate::look::controls::glyph(l, &crate::look::icons::PLUS, 14.0, Some(l.c("text-muted")))),
        )
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .child(text(title.to_owned()).key(title_key.to_owned()).font(font("text-control", 500.0)).color(l.c("text-name")).truncate())
                .child(meta_text),
        )
}

/// `.lc-button` (shell.css:690-713) as `look::controls::button` draws it -- 30 high, 12 across, the control fill and
/// edge, secondary words at 13, the hover surface and edge -- with its words keyed, as the shelf's rows are read.
fn lc_button(l: &crate::look::controls::Look, label: &str, words_key: String, disabled: bool) -> El {
    let mut e = row()
        .h(30.0)
        .px(12.0)
        .gap(7.0)
        .center_y()
        .radius(l.t.px("radius-control"))
        .fill(l.c("bg-control"))
        .border(1.0, l.c("border-control"))
        .focusable(!disabled)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .role("button")
        .label(label.to_owned())
        .disabled(disabled)
        .child(text(label.to_owned()).key(words_key).font(l.ty.body).color(l.c("text-secondary")));
    if disabled {
        e = e.opacity(0.5);
    } else {
        let ease = rune::Curve::tween(crate::look::motion::ROUTINE_CONTROL_HOVER_SECONDS, rune::Easing::EASE);
        e = e.hover(l.c("hover-surface")).hover_border(l.c("hover-border")).hover_motion(ease, ease).press_scale(0.98);
    }
    e
}

/// `ScreenHeader` (Screens.tsx:155-162, AutomationsScreen.tsx:152-179): the title, its count beside it, and the
/// screen's two actions, Import routine and New routine, as ghost buttons at the far end (`.lc-screen__actions`,
/// `margin-left: auto`). No Close: a screen is left from the sidebar, as every other one is.
fn routines_header(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let actions = row().key("routines-actions").gap(6.0).center_y()
        .child(crate::look::controls::ghost_button(&l, "Import routine")
            .key("routine-import-file")
            .on_press_tx(|_s: &mut State, tx: &mut Tx| open_routine_file(tx)))
        // AutomationsScreen.tsx:152–171 + App.tsx:9660: the shelf always offers New.
        .child(crate::look::controls::ghost_button(&l, "New routine")
            .key("routine-new")
            .on_press(open_new_routine));
    row()
        .key("routines-header")
        .w_full()
        .h(60.0)
        .px(24.0)
        .gap(12.0)
        .center_y()
        .fill(l.c("bg-chrome"))
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
        // Called what every control on it already calls the object (routines-shelf.test.tsx): Save as routine,
        // Edit routine, routineRunSummary.
        .child(text("Routines").key("routines-heading").font(crate::conversation_board::SCREEN_TITLE).color(l.c("text-primary")))
        .child(text(shelf_meta(&s.routines.file)).key("routines-meta").font(crate::conversation_board::SCREEN_META).color(l.c("text-muted"))
            // A plain span in Electron: in a narrow window it folds, so the two buttons stay in reach.
            .wrap().shrink().min_w(0.0))
        .child(el().grow(1.0))
        .child(actions)
}

/// The empty shelf's reading column (shell.css:26122-26133 `max-width: 680px; margin: 0 auto`). The list of routines is
/// not in one: `.lc-automations > .lc-routinelist` spans the page with 24 either side.
pub const EMPTY_SHELF_COLUMN: f32 = 680.0;

/// The header's count (AutomationsScreen meta): "none saved", or how many, how many go on a schedule, and how many of
/// those are paused -- a paused one is not going on its own, so it is counted apart.
fn shelf_meta(file: &Value) -> String {
    let rs = file["routines"].as_array().map_or(&[][..], Vec::as_slice);
    if rs.is_empty() {
        return "none saved".into();
    }
    let timed = |r: &&Value| r.get("schedule").is_some_and(|s| !s.is_null());
    let paused = rs.iter().filter(timed).filter(|r| r["paused"] == true).count();
    let scheduled = rs.iter().filter(timed).count() - paused;
    let on = if scheduled == 0 { "none on a schedule".to_owned() } else { format!("{scheduled} on a schedule") };
    let held = if paused == 0 { String::new() } else { format!(" · {paused} paused") };
    format!("{} saved · {on}{held}", rs.len())
}

/// An empty shelf CONTAINS the entrance rather than describing it (AutomationsScreen): what a routine is, then the
/// newest finished conversations, each with Save as routine. With none, the one honest line -- unless there are starter
/// templates to offer instead, and then they are the material.
fn empty_shelf(s: &State, p: &Palette, templates: &[locust_core::routine_templates::RoutineTemplateInfo]) -> El {
    // One 680 column in the middle, read from its left edge (shell.css:26122-26133 `.lc-empty:has(> .lc-savable)`).
    let mut shelf = col().gap(8.0).w_full().max_w(EMPTY_SHELF_COLUMN).self_center().key("routines-empty").child(
        text("A routine is a job a teammate does again: steps you write, or the turns of a conversation you save, replayed when you press Run or on a schedule.")
            .font(type_::BODY).color(p.text).wrap(),
    );
    let offered = !templates.is_empty();
    if s.routines.savable.is_empty() {
        if !offered {
            shelf = shelf.child(text(locust_core::routine_draft::NOTHING_TO_SAVE_YET).key("routines-nothing-yet").font(type_::LABEL).color(p.muted).wrap());
        }
    } else {
        shelf = shelf.child(text("Save one of your finished conversations to start.").font(type_::LABEL).color(p.secondary));
        let now = chrono::Utc::now().timestamp_millis();
        let l = crate::look::controls::Look::of(p);
        // `.lc-savable__card` (shell.css:3053-3060): one card -- the card edge and radius, raised, padded 2 -- of rows
        // padded 6/8, a hairline between them, the hover surface under the pointer (shell.css:3062-3079).
        let mut card = col()
            .key("routine-savable-card")
            .w_full()
            .padding(l.t.px("space-1"))
            .border(1.0, l.c("border-card"))
            .border_layout()
            .radius(l.t.px("radius-card"))
            .fill(l.c("bg-raised"));
        for (at, item) in s.routines.savable.iter().enumerate() {
            let id = item.row.id.clone();
            let draft = item.saved.as_ref().and_then(|saved| saved.draft.as_ref());
            let turns = item.saved.as_ref().map_or(1, |saved| saved.turns);
            // `.lc-button` (AutomationsScreen.tsx:259-265).
            let mut save = lc_button(&l, "Save as routine", format!("routine-save-from-{id}"), draft.is_none()).key(format!("routine-save-box-{id}"));
            save = match draft {
                Some(_) => {
                    let mission_id = id.clone();
                    save.on_press(move |s: &mut State| save_from_conversation(s, &mission_id))
                },
                // App.tsx's menu says why on a conversation with nothing typed in it; here the button says it.
                None => save.help("Nothing here was typed by you"),
            };
            let caption = TextStyle { size: l.t.px("text-mono-caption"), weight: 400.0, line_height: 0.0, ..l.ty.mono };
            let mut line = row()
                .key(format!("routine-savable-row-{id}"))
                .gap(l.t.px("space-3"))
                .center_y()
                .w_full()
                .px(l.t.px("space-4"))
                .py(l.t.px("space-3"))
                .radius(l.t.px("radius-control"))
                .hover(l.c("hover-surface"));
            if at > 0 {
                // shell.css:3080-3084: the following row's hairline goes straight across the top;
                // only its lower corners keep .lc-savable__row's control radius.
                let r = l.t.px("radius-control");
                line = line.corners([0.0, 0.0, r, r])
                    .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout();
            }
            // The owner's face at `BOT_SIZE.savableRow` (AutomationsScreen.tsx:240-243, botSizes.ts:51).
            if let Some(mate) = s.teammates.iter().find(|t| t.id == item.row.teammate) {
                line = line.child(
                    crate::look::faces::worn_face(s, &format!("routine-savable-{id}"), &mate.id, &mate.name, s.looks.get(&mate.id), 20.0, &l)
                        .key(format!("routine-savable-face-{id}")),
                );
            }
            card = card.child(
                line.child(
                    open_button(&item.row.title, id.clone(), p)
                        .key(format!("routine-savable-{id}"))
                        .help(item.row.title.clone())
                        .font(TextStyle { size: l.t.px("text-control"), weight: 400.0, line_height: 0.0, ..l.ty.body })
                        .color(l.c("text-primary"))
                        .padding(0.0)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(text(locust_core::routine_draft::turns_label(turns)).key(format!("routine-savable-turns-{id}")).font(caption).color(l.c("text-muted")))
                .child(text(crate::rail::short_ago(Some(&item.row.updated), now).unwrap_or_default()).font(caption).color(l.c("text-muted")))
                .child(save),
            );
        }
        shelf = shelf.child(card);
    }
    if offered {
        let head = if s.routines.savable.is_empty() { "Start from a template, or press New routine to write your own." } else { "Or start from a template." };
        shelf = shelf.child(text(head).key("routines-templates-head").font(type_::LABEL).color(p.secondary)).child(template_list(&crate::look::controls::Look::of(p), templates));
    }
    shelf
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn scene(s: &mut State) {
    crate::scenes::team_scene(s);
    crate::pages::show(s, crate::pages::Page::Routines);
    s.routines.file = json!({"schemaVersion":1,"routines":[{"routineId":"rt_review","name":"Review the weekly changes","teammateId":"codec","steps":["Review changes"],"schedule":{"kind":"weekly","days":[1,2,3,4,5],"at":"09:00"},"runs":3,"paused":true,"history":[{"kind":"missed","dueAt":"2026-11-09T14:00:00Z"}]}]});
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}
/// The editor over that routine, with a second step a teammate checks.
#[cfg(any(test, feature = "tooling"))]
pub(super) fn editor_scene(s: &mut State) {
    scene(s);
    let mut routine = s.routines.file["routines"][0].clone();
    routine["steps"] = json!(["Review changes", "Check the review against the tests, and say what is still open"]);
    routine["handOffs"] = json!([{}, {"check": true}]);
    s.routines.file["routines"][0] = routine.clone();
    edit(s, routine);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn light_editor_scene(s: &mut State) {
    editor_scene(s);
    s.appearance = Some(false);
}

/// The step's entry in who-takes-each-step, the list lined up with the steps first.
fn hand_off(s: &mut State, i: usize) -> &mut Value {
    let count = s.routines.steps.len();
    let entry = &mut s.routines.entry;
    let mut list = entry["handOffs"].as_array().cloned().unwrap_or_default();
    list.resize(count.max(i + 1), json!({}));
    entry["handOffs"] = json!(list);
    &mut entry["handOffs"][i]
}

// RoutineDialog.tsx:491–505 and Select.tsx:244–250,329–354. Use the
// shared Select's bound commit so an old row never resolves through the
// roster's NEW position, even if it is reordered between drawing and pressing.
const STEP_OWNER_KEYS: [&str; locust_core::routine_draft::MAX_ROUTINE_STEPS] = [
    "routine-step-who-0",
    "routine-step-who-1",
    "routine-step-who-2",
    "routine-step-who-3",
    "routine-step-who-4",
    "routine-step-who-5",
    "routine-step-who-6",
    "routine-step-who-7",
    "routine-step-who-8",
    "routine-step-who-9",
    "routine-step-who-10",
    "routine-step-who-11",
];

fn close_step_owner_picks(s: &mut State) {
    for key in STEP_OWNER_KEYS {
        s.settings_panel.select.close(key);
    }
}

fn can_pick_step_owner(s: &State) -> bool {
    s.teammates.len() > 1 || (s.routines.opened_as_chain && !s.teammates.is_empty())
}

struct StepOwnerOffer {
    editor: u64,
    slots: u64,
    step: usize,
    owner: String,
    previous: Option<String>,
    ids: Vec<Option<String>>,
}

impl StepOwnerOffer {
    fn choose(&self, s: &mut State, picked: usize) {
        if s.routines.fields.is_empty() || s.routines.editor_generation != self.editor
            || s.routines.step_slots_generation != self.slots || s.routines.steps.get(self.step).is_none()
            || !can_pick_step_owner(s) { return; }
        let owner = s.routines.entry["teammateId"].as_str().unwrap_or("");
        if owner != self.owner
            || s.routines.entry["handOffs"][self.step]["teammateId"].as_str() != self.previous.as_deref()
        { return; }
        let Some(next) = self.ids.get(picked) else { return; };
        if let Some(id) = next
            && (id == owner || !s.teammates.iter().any(|mate| &mate.id == id)) { return; }
        let at = hand_off(s, self.step);
        if let Some(o) = at.as_object_mut() {
            match next {
                Some(id) => { o.insert("teammateId".into(), json!(id)); }
                None => { o.remove("teammateId"); }
            }
        }
    }
}

fn step_owner_options(s: &State, i: usize) -> (Vec<SelectOption>, StepOwnerOffer) {
    let owner = s.routines.entry["teammateId"].as_str().unwrap_or("");
    let key = STEP_OWNER_KEYS[i];
    let usual = s.teammates.iter().find(|mate| mate.id == owner)
        .map_or("The teammate who runs it".into(), |mate| format!("{} (runs it)", mate.name));
    let mut options = vec![SelectOption { key: format!("{key}-runner"), words: usual, disabled: false }];
    let mut ids = vec![None];
    for mate in s.teammates.iter().filter(|mate| mate.id != owner) {
        options.push(SelectOption {
            key: format!("{key}-teammate-{}", mate.id), words: mate.name.clone(), disabled: false,
        });
        ids.push(Some(mate.id.clone()));
    }
    (options, StepOwnerOffer {
        editor: s.routines.editor_generation, slots: s.routines.step_slots_generation, step: i,
        owner: owner.to_owned(), previous: s.routines.entry["handOffs"][i]["teammateId"].as_str().map(str::to_owned), ids,
    })
}

fn step_owner_select<'a>(i: usize, label: &'a str, options: &'a [SelectOption], offer: StepOwnerOffer)
    -> (crate::settings_panel::components::SelectView<'a>, crate::settings_panel::components::SelectCommit)
{
    use crate::settings_panel::components::{SelectCommit, SelectView};
    let current = offer.ids.iter().position(|id| id == &offer.previous);
    (SelectView { key: STEP_OWNER_KEYS[i], label, current, options, disabled: false, width: 0.0 },
        SelectCommit::Bound(std::sync::Arc::new(move |s, picked| offer.choose(s, picked))))
}

fn step_owner_menu(s: &State, p: &Palette) -> Option<El> {
    if s.routines.fields.is_empty() || !can_pick_step_owner(s) { return None; }
    let i = STEP_OWNER_KEYS.iter().position(|key| s.settings_panel.select.is_open(key))?;
    s.routines.steps.get(i)?;
    let label = format!("Who takes step {}", i + 1);
    let (options, offer) = step_owner_options(s, i);
    let (view, commit) = step_owner_select(i, &label, &options, offer);
    crate::settings_panel::components::select_menu_with_commit(
        &crate::look::controls::Look::of(p), s, view, commit)
}

/// Who takes the step and whether it checks (RoutineDialog's step row), and, from step 2 on, Wait for my OK first.
fn step_choices(s: &State, i: usize, p: &Palette) -> El {
    let panel = &s.routines;
    let entry = &panel.entry["handOffs"][i];
    let l = crate::window_glass::dialog_look(s, p.dark);
    let mut choices = row().w_full().gap(6.0).center_y().flex_wrap();
    // RoutineDialog: the choices show with two teammates or more, and for one on their own when the routine is a chain
    // with a checker, so every step is theirs and the last still has to approve.
    if can_pick_step_owner(s) && i < STEP_OWNER_KEYS.len() {
        let label = format!("Who takes step {}", i + 1);
        let (options, offer) = step_owner_options(s, i);
        let (spec, commit) = step_owner_select(i, &label, &options, offer);
        // Keep a no-longer-present saved teammate named until an explicit new choice.
        let words = spec.current.and_then(|at| options.get(at)).map(|option| option.words.as_str())
            .or_else(|| entry["teammateId"].as_str()).unwrap_or("");
        // shell.css:17250–17254: 12rem minimum, .3rem vertical padding;
        // the root has Chromium's 16px default, and .lc-input is 34px (10821–10830).
        let face = routine_select_face_ink(s, &l, spec.key, spec.label, words, false)
            .min_w(12.0 * 16.0).py(0.3 * 16.0).border_layout();
        choices = choices
            .child(crate::settings_panel::components::select_with_commit(s, spec, face, commit))
            .child(form_checkbox(&l, &format!("routine-step-check-{i}"), "Checker: must approve", entry["check"] == true).on_press(move |s: &mut State| {
                let at = hand_off(s, i);
                let on = at["check"] == true;
                if let Some(o) = at.as_object_mut() {
                    if on { o.remove("check"); } else { o.insert("check".into(), json!(true)); }
                }
            }));
    }
    if i > 0 {
        choices = choices.child(form_checkbox(&l, &format!("routine-step-ok-{i}"), "Wait for my OK first", entry["askFirst"] == true).on_press(move |s: &mut State| {
            let at = hand_off(s, i);
            let on = at["askFirst"] == true;
            if let Some(o) = at.as_object_mut() {
                if on { o.remove("askFirst"); } else { o.insert("askFirst".into(), json!(true)); }
            }
        }));
    }
    let mut group = col().w_full().gap(6.0).child(choices);
    if let Some(role) = panel.entry["stepRoles"][i].as_str() {
        group = group.child(text(format!("Role: {role}")).key(format!("routine-step-role-{i}")).font(type_::BODY).color(l.c("text-muted")));
    }
    group
}

/// RoutineHookLink (RoutineDialog.tsx): link URL with Copy/New link, or Make link / status message,
/// plus the relay privacy and Ask-mode warnings.
fn hook_link_view(s: &State, p: &Palette) -> El {
    use locust_core::routine_hooks::{HOOK_ASK, HOOK_WARNING, LINK_ON_THIS_COMPUTER};
    let panel = &s.routines;
    let routine_id = panel.entry["routineId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned);
    let l = crate::window_glass::dialog_look(s, p.dark);
    let mut box_el = col().key("routine-hook-section").w_full().gap(4.0).mt(4.0);
    if panel.remote_browser {
        box_el = box_el.child(
            text(LINK_ON_THIS_COMPUTER)
                .key("routine-hook-remote-only")
                .font(type_::LABEL)
                .color(p.secondary)
                .wrap(),
        );
    } else {
        match routine_id {
            None => {
                box_el = box_el.child(
                    text("Save the routine to make its link. Your phone, from anywhere must be on in Settings > Phone.")
                        .font(type_::LABEL)
                        .color(p.secondary)
                        .wrap(),
                );
            }
            Some(id) => {
                let state = panel
                    .hook_state
                    .as_ref()
                    .filter(|(held_id, _)| held_id == &id)
                    .map(|(_, st)| st);
                match state {
                    None => {
                        box_el = box_el.child(text("Checking the phone relay…").font(type_::BODY.lh(type_::BODY.size * 1.5)).color(l.c("text-muted")).wrap());
                    }
                    Some(st) => {
                        if let Some(url) = &st.url {
                            let copy_url = url.clone();
                            let new_id = id.clone();
                            let copy_label = if panel.hook_copied { "Copied" } else { "Copy" };
                            box_el = box_el.child(
                                row()
                                    .gap(8.0)
                                    .center_y()
                                    .child(dialog_line_input(&l, text_input(&field(url), l.ty.control)).key("routine-hook-url")
                                        .label("Routine link").read_only(true).grow(1.0).min_w(0.0).shrink())
                                    .child(crate::look::controls::ghost_button(&l, copy_label).key("routine-hook-copy").on_press_tx(move |s: &mut State, tx| {
                                        tx.copy(copy_url.clone());
                                        s.routines.hook_copied = true;
                                    }))
                                    .child(crate::look::controls::ghost_button(&l, "New link").key("routine-hook-new").disabled(panel.hook_busy).on_press(move |s: &mut State| {
                                        read_hook(s, &new_id, true);
                                    })),
                            );
                        }
                        if let Some(msg) = &st.message {
                            box_el = box_el.child(text(msg.clone()).key("routine-hook-message").font(type_::BODY.lh(type_::BODY.size * 1.5)).color(l.c("text-muted")).wrap());
                        }
                        if st.url.is_none() && st.can_make {
                            let make_id = id.clone();
                            box_el = box_el.child(
                                crate::look::controls::ghost_button(&l, "Make link").key("routine-hook-make").disabled(panel.hook_busy).on_press(move |s: &mut State| {
                                    read_hook(s, &make_id, true);
                                }),
                            );
                        }
                    }
                }
            }
        }
    }
    box_el
        .child(text(HOOK_WARNING).font(type_::BODY.lh(type_::BODY.size * 1.5)).color(l.c("text-muted")).wrap())
        .child(text(HOOK_ASK).font(type_::BODY.lh(type_::BODY.size * 1.5)).color(l.c("text-muted")).wrap())
}

/// Where it works (0.533) and when its steps are done (0.534), in RoutineDialog's words.
fn where_and_goal(s: &State, p: &Palette) -> El {
    let entry = &s.routines.entry;
    let in_copy = entry["inCopy"] == true;
    let tries = entry["untilCheck"]["tries"].as_u64();
    let l = crate::window_glass::dialog_look(s, p.dark);
    let mut places = Vec::new();
    for (copy, label) in [(false, "In the folder"), (true, "In a copy, you keep")] {
        places.push(segment(&l, &format!("routine-in-copy-{copy}"), label, in_copy == copy).on_press(move |s: &mut State| {
            s.routines.entry["inCopy"] = json!(copy);
        }));
    }
    let check = s.routines.check_command.clone();
    let mut goal = Vec::new();
    goal.push(segment(&l, "routine-goal-stop", "Stop", tries.is_none()).on_press(|s: &mut State| {
        s.routines.entry["untilCheck"] = Value::Null;
    }));
    // With no check command it cannot be chosen (a goal saved before stays shown, so it can be turned off).
    let can_choose = check.is_some() || tries.is_some();
    const KEEP_GOING: &str = "Keep going until the check passes";
    let keep_going = if can_choose {
        segment(&l, "routine-goal", KEEP_GOING, tries.is_some()).on_press(move |s: &mut State| {
            // at most 1 to 5 fixes, round again; three first, as RoutineDialog starts.
            let next = match tries { None => 3, Some(5) => 1, Some(n) => n + 1 };
            s.routines.entry["untilCheck"] = json!({"tries": next});
        })
    } else {
        crate::settings_panel::components::segmented_choice_unavailable(&l, "routine-goal", KEEP_GOING, false)
    };
    goal.push(keep_going);
    let mut goal = row().gap(4.0).center_y().flex_wrap()
        .child(segments(&l, "routine-goal-track", "When its steps are done", goal));
    if let Some(n) = tries {
        goal = goal.child(text(format!("at most {n} {}", if n == 1 { "fix" } else { "fixes" })).font(type_::BODY.mono()).color(l.c("text-muted")));
    }
    let goal_note = match (&check, tries) {
        (None, _) => "This folder has no check command yet. Set one in Settings > Project folder, such as npm test, to keep going until it passes.".to_owned(),
        (Some(cmd), None) => format!("It stops when its steps are done. Or it can run `{cmd}` then, and keep fixing until it passes."),
        (Some(cmd), Some(n)) => format!("When its steps are done it runs `{cmd}`. While that fails, it is asked to fix what it says, up to {n} time{}; then it stops and says what still fails. Each fix is one more turn.", if n == 1 { "" } else { "s" }),
    };
    // A run that only reads changes nothing, so where it changes things is not asked (RoutineDialog: `!readsOnly`); and
    // where "What a run may do" is shown, it already says what lands in the folder.
    let mut out = col().key("routine-goal-and-place").gap(8.0);
    if s.routines.reads_only.is_none() {
        out = out.child(form_note(&l, change_words(s)));
    }
    // RoutineDialog.tsx:323–377: goal before location, neither for a read-only run.
    if s.routines.reads_only == Some(true) {
        return out;
    }
    out.child(field_label(&l, "When its steps are done")).child(goal)
        .child(form_note(&l, goal_note).key("routine-goal-note"))
        .child(field_label(&l, "Where it works"))
        .child(segments(&l, "routine-in-copy-track", "Where it works", places))
}

/// Why Run cannot be pressed now (AutomationsScreen.tsx), or None: its teammate is gone, its last run's changes wait
/// for Keep or Discard, or an attempt of it is still held or under way. A held attempt is decided on its card, so Run
/// says nothing more on hover there, as Electron's says nothing.
fn run_refusal(s: &State, r: &Value) -> Option<Option<&'static str>> {
    if !s.teammates.iter().any(|t| r["teammateId"] == t.id.as_str()) {
        return Some(Some("The teammate this was taught to is gone, so it has no route to run on."));
    }
    if r.get("staged").is_some_and(|v| v.is_object()) {
        return Some(Some("Its last run's changes are waiting: Keep or Discard them first."));
    }
    r.get("execution").filter(|e| e.is_object() && e["status"] != "abandoned").map(|_| None)
}

fn run_button(s: &State, r: &Value, label: &str, p: &Palette) -> El {
    let b = ghost(label, p).role("button");
    // AutomationsScreen.tsx:351–358: the current step is the replaying
    // teammate's, even for another routine they have been taught.
    let blocked = run_refusal(s, r);
    if let Some(Some(why)) = blocked {
        return b.disabled(true).opacity(0.45).help(why);
    }
    let replaying = r["teammateId"].as_str().and_then(|owner| crate::sidebar::routine_step_of(s, owner));
    if let Some((name, step, of)) = replaying {
        let progress = crate::routines::step_label(step as u64, of as u64);
        return b.disabled(true).opacity(0.45).help(format!("{name} is running: {progress}"));
    }
    if blocked.is_some() { b.disabled(true).opacity(0.45) } else { b }
}

/// When a run started, as `toLocaleString` says it here.
fn local_time(at: &Value) -> String {
    at.as_str()
        .and_then(|a| chrono::DateTime::parse_from_rfc3339(a).ok())
        .map(|d| d.with_timezone(&chrono::Local).format("%-m/%-d/%Y, %-I:%M:%S %p").to_string())
        .unwrap_or_default()
}

/// When Keep (or Stop here) runs it next, said before the click (0.404).
fn next_run_words(r: &Value) -> String {
    let now = chrono::Local::now();
    match r.get("schedule").filter(|s| !s.is_null()) {
        None => "when you press Run".to_owned(),
        Some(_) if r["paused"] == true => "when you press Run, since its schedule is paused".into(),
        Some(sched) if sched["kind"] == "hook" => "when its link is called".into(),
        Some(sched) if sched["kind"] == "files" => "when the next new file arrives".into(),
        Some(sched) => match crate::routines::schedule::next(sched, now, now) {
            Some(at) => format!("at {}, not straight away", at.format("%a %-I:%M %p")),
            None => "when you press Run, since its one scheduled time has passed".into(),
        },
    }
}

fn open_button(label: &str, mission: String, p: &Palette) -> El {
    // A button to a screen reader as well as to the eye (routine-recovery.test.tsx finds it by its role).
    button(label, p).role("button").label(label).focusable(true).help(mission.clone()).on_press_tx(move |s: &mut State, tx| {
        if let Some(row) = s.recent.iter().find(|row| row.id == mission).cloned() {
            if crate::pages::is(s, crate::pages::Page::Routines) {
                crate::pages::show(s, crate::pages::Page::Conversation);
            }
            open_recent(s, row, tx);
        } else {
            s.routines.error = "The conversation is not in Recent yet. Reload the team, then open Routines again.".into();
        }
    })
}

/// RoutineRecovery: a held attempt's card -- a question when the routine asked to wait for an OK, a review otherwise.
fn recovery_card(s: &State, r: &Value, mut card: El, p: &Palette) -> El {
    let Some(e) = r.get("execution").filter(|e| e.is_object()) else { return card };
    let (step, of) = (e["step"].as_u64().unwrap_or(1), e["of"].as_u64().unwrap_or(1));
    // RoutineRecovery.tsx:22 (3dd0bca): only a running attempt has no review. A dispatch whose outcome is not known
    // yet has the same visible protection as a held one (routine-recovery.test.tsx:113-117).
    if e["status"] == "running" {
        return card.child(text(format!("Running · step {step} of {of}")).font(type_::LABEL).color(p.secondary));
    }
    card = card.child(recovery_body(s, r, e, p));
    card
}

// A disabled HTML button neither advertises activation nor has a callable press action.
fn recovery_action(label: &str, key: String, off: bool, p: &Palette, press: impl Fn(&mut State) + 'static) -> El {
    let l = crate::look::controls::Look::of(p);
    let control = if key.starts_with("routine-go-ahead-") {
        routine_primary(&l, label, off)
    } else {
        crate::look::controls::ghost_button(&l, label)
    }.key(key).role("button").label(label);
    if off { control.disabled(true).focusable(false) } else { control.focusable(true).on_press(press) }
}

// RoutineRecovery.tsx:66–69,91–94; shell.css:17787–17789,19019–19021.
// The warning words take the readable amber TEXT token, not the mark hue;
// the step and time are the muted remainder of the same line. Keep its
// existing wrapping and metrics (this is a colour-only correction).
fn recovery_heading(l: &crate::look::controls::Look, lead: &str, tail: String) -> El {
    text(format!("{lead}{tail}")).font(type_::BODY.lh(type_::BODY.size * 1.45))
        .color(l.c("text-muted"))
        .spans(vec![rune::Span::new(0, lead.len()).color(l.c("amber-text"))])
        .wrap()
}

fn recovery_body(s: &State, r: &Value, e: &Value, p: &Palette) -> El {
    let id = r["routineId"].as_str().unwrap_or("").to_owned();
    let step = e["step"].as_u64().unwrap_or(1);
    let of = e["of"].as_u64().unwrap_or(1);
    let l = crate::look::controls::Look::of(p);
    // RoutineRecovery.tsx:66,91; shell.css:17771–17785.
    let mut card = col().key(format!("routine-recovery-{id}")).w_full().min_w(0.0).gap(6.0)
        .px(12.0).py(8.0).border(1.0, l.c("amber-border")).border_layout()
        .radius(l.t.px("radius-card")).fill(l.c("amber-tint"));
    let attempt = e["attemptId"].as_str().unwrap_or("").to_owned();
    let key = (id.clone(), attempt.clone());
    let busy = s.routines.recovery_busy.contains(&key);
    let error = || s.routines.recovery_error.get(&key).map(|why|
        text(why.clone()).key(format!("routine-recovery-error-{id}")).role("alert").font(type_::BODY.lh(type_::BODY.size * 1.45)).color(l.c("red-text")).wrap());
    let next_run = next_run_words(r);
    let mission = e["missionId"].as_str().map(str::to_owned);
    // WAITING FOR YOUR OK (0.840): a question, not a recovery.
    if e["status"] == "held" && e["waitsForOk"] == true {
        let next = step + 1;
        card = card
            .child(recovery_heading(&l, "Waiting for your OK",
                format!(" · Step {next} of {of} · Run started {}", local_time(&e["startedAt"]))))
            .child(text(e["reason"].as_str().map_or_else(|| format!("Step {next} waits for your OK."), str::to_owned)).font(type_::BODY.lh(type_::BODY.size * 1.45)).color(p.text).wrap());
        if let Some(words) = e["steps"][step as usize].as_str() {
            let shown = if words.chars().count() > 280 { format!("{}…", words.chars().take(279).collect::<String>().trim_end()) } else { words.to_owned() };
            card = card.child(text(format!("Step {next}: {shown}")).font(type_::BODY.lh(type_::BODY.size * 1.45)).color(p.secondary).wrap());
        }
        if let Some(m) = mission {
            card = card.child(open_button("Open the conversation", m, p));
        }
        let (go, stop) = ((id.clone(), attempt.clone()), (id.clone(), attempt));
        return card
            .child(text(format!("Stop here ends this run after step {step}; the routine runs again from step 1 {next_run}.")).font(type_::BODY.lh(type_::BODY.size * 1.45)).color(p.secondary).wrap())
            .child(
                row().flex_wrap()
                    .gap(6.0)
                    .child(recovery_action(&format!("Go ahead with step {next}"), format!("routine-go-ahead-{id}"), busy, p,
                        move |s| decide(s, &go.0, &go.1, step, "continue")))
                    .child(recovery_action("Stop here", format!("routine-stop-{id}"), busy, p,
                        move |s| decide(s, &stop.0, &stop.1, step, "keep"))),
            ).children(error());
    }
    let abandoned = e["status"] == "abandoned";
    let reason = e["reason"].as_str().unwrap_or("Dispatch outcome is uncertain. Nothing will be replayed automatically.");
    let reason = match reason.strip_prefix("Review required: ") {
        Some(rest) => {
            let mut c = rest.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
        None => reason.to_owned(),
    };
    card = card
        .child(recovery_heading(&l,
            if abandoned { "Attempt abandoned" } else { "Waiting for your review" },
            format!(" · Step {step} of {of} · Attempt started {}", local_time(&e["startedAt"]))))
        .child(text(reason).font(type_::BODY.lh(type_::BODY.size * 1.45)).color(p.text).wrap());
    if let Some(m) = mission {
        card = card.child(open_button("Open the saved conversation", m, p));
    }
    if abandoned {
        return card.children(error());
    }
    let showing = s.routines.recovery_open.contains(&key);
    let opened = key.clone();
    let mut disclosure = col().w_full().gap(4.0)
        .child(ghost("Review saved steps and route", p).key(format!("routine-recovery-details-{id}"))
            .expanded(showing).on_press(move |s: &mut State| {
                if !s.routines.recovery_open.remove(&opened) { s.routines.recovery_open.insert(opened.clone()); }
            }));
    if showing {
        let route = &e["route"];
        disclosure = disclosure.child(text(format!("{} · {} · {}", route["runtime"].as_str().unwrap_or(""),
            route["model"].as_str().unwrap_or(""), route["mode"].as_str().unwrap_or("")))
            .font(type_::LABEL.mono()).color(p.muted).wrap());
        let steps = e["steps"].as_array().into_iter().flatten().filter_map(Value::as_str).enumerate()
            .map(|(i, words)| text(format!("{}. {words}", i + 1)).role("listitem").font(type_::BODY.lh(type_::BODY.size * 1.45)).color(p.secondary).wrap());
        disclosure = disclosure.child(col().role("list").label("Saved steps").children(steps));
    }
    card = card.child(disclosure);
    let last = step >= of;
    let can_continue = e["canContinue"] == true;
    if last {
        card = card.child(text("This was the last step, so there is nothing left to continue.").font(type_::BODY.lh(type_::BODY.size * 1.45)).color(p.secondary).wrap());
    } else if !can_continue {
        let why = if e["settledAtDispatch"] == true {
            "Continue would be refused the same way, so it is off until that changes.".to_owned()
        } else {
            format!("Continue waits for step {step} to be confirmed finished. It was not, so step {} would build on work that may not be there.", step + 1)
        };
        card = card.child(text(why).font(type_::BODY.lh(type_::BODY.size * 1.45)).color(p.secondary).wrap());
    }
    card = card.child(
        text(format!("Keep clears this attempt and leaves the routine as it was; its next run starts from step 1 {next_run}. Abandon also removes the schedule. Neither stops a runtime or undoes work."))
            .font(type_::BODY.lh(type_::BODY.size * 1.45))
            .color(p.secondary)
            .wrap(),
    );
    let reviewed = s.routines.reviewed.as_deref() == Some(attempt.as_str());
    let review = attempt.clone();
    let review_key = key.clone();
    let words = "I reviewed the saved conversation and external work, and whether the remaining work is still wanted.";
    let ack = form_checkbox(&l, &format!("routine-reviewed-{id}"), words, reviewed).focusable(!busy).disabled(busy);
    card = card.child(if busy { ack } else { ack.on_press(move |s: &mut State| {
        if s.routines.recovery_busy.contains(&review_key) { return; }
        s.routines.reviewed = if s.routines.reviewed.as_deref() == Some(review.as_str()) { None } else { Some(review.clone()) };
    }) });
    let keep_label = if r.get("schedule").is_some_and(|s| !s.is_null()) { "Keep the schedule" } else { "Keep the routine" };
    let off = !reviewed || busy;
    let mut actions = row().gap(6.0).flex_wrap();
    if !last {
        let (i, a) = (id.clone(), attempt.clone());
        actions = actions.child(recovery_action("Continue remaining steps", format!("routine-continue-{id}"), off || !can_continue, p,
            move |s| decide(s, &i, &a, step, "continue")));
    }
    let (i, a) = (id.clone(), attempt.clone());
    actions = actions.child(recovery_action(keep_label, format!("routine-keep-schedule-{id}"), off, p,
        move |s| decide(s, &i, &a, step, "keep")));
    let (i, a) = (id.clone(), attempt);
    actions = actions.child(recovery_action("Abandon attempt and remove schedule", format!("routine-abandon-{id}"), off, p,
        move |s| decide(s, &i, &a, step, "abandon")));
    card.child(actions).children(error())
}

// RoutineChanges.tsx:49–56 and ArmedButton.tsx:17,40–72. Keep the start time of
// the first press; a second press inside the settle interval does not restart it.
const DISCARD_SETTLE_MS: u64 = 400;
#[cfg(not(test))]
type DiscardTime = rune::time::Instant;
#[cfg(test)]
type DiscardTime = u64;

#[derive(Clone, PartialEq)]
struct DiscardTarget {
    id: String,
    staged: Value,
    board: bool,
}

impl DiscardTarget {
    fn from_row(row: &Value, board: bool) -> Option<Self> {
        let staged = row.get("staged").filter(|staged| staged.is_object())?.clone();
        Some(Self { id: row["routineId"].as_str()?.to_owned(), staged, board })
    }

    fn still_waiting(&self, s: &State) -> bool {
        s.routines.file["routines"].as_array().into_iter().flatten()
            .any(|r| r["routineId"] == self.id && r["staged"] == self.staged)
    }

    fn is_shown(&self, s: &State) -> bool {
        crate::pages::is(s, if self.board { crate::pages::Page::Board } else { crate::pages::Page::Routines })
            && self.still_waiting(s)
    }
}

fn disarm_discard(s: &mut State, target: &DiscardTarget) -> bool {
    if !s.routines.armed_discard.as_ref().is_some_and(|(armed, _)| armed == target) { return false; }
    s.routines.armed_discard = None;
    true
}

fn press_discard(s: &mut State, tx: &Tx, target: &DiscardTarget) {
    if !target.is_shown(s) {
        disarm_discard(s, target);
        return;
    }
    #[cfg(not(test))]
    let now = tx.input_time().unwrap_or_else(rune::time::Instant::now);
    #[cfg(test)]
    let now = { let _ = tx; s.routines.discard_test_ms };
    if let Some((armed, before)) = &s.routines.armed_discard
        && armed == target
    {
        #[cfg(not(test))]
        let elapsed = now.saturating_duration_since(*before);
        #[cfg(test)]
        let elapsed = Duration::from_millis(now.saturating_sub(*before));
        if elapsed >= Duration::from_millis(DISCARD_SETTLE_MS) {
            disarm_discard(s, target);
            settle_target(s, target, locust_core::routine_recovery::Settle::Discard);
        }
    } else {
        s.routines.armed_discard = Some((target.clone(), now));
    }
}

fn discard_button(s: &State, l: &crate::look::controls::Look, name: &str, key: String, target: Option<DiscardTarget>) -> El {
    let armed = target.as_ref().is_some_and(|target| s.routines.armed_discard.as_ref().is_some_and(|(current, _)| current == target));
    let mut control = crate::look::controls::ghost_button(l, if armed { "Discard for good?" } else { "Discard" })
        .key(key).role("button").focusable(target.is_some()).disabled(target.is_none())
        .label(if armed { "Discard for good?".to_owned() } else { format!("Discard the changes from {name}") });
    if armed { control = control.help("Discard for good?"); }
    let Some(target) = target else { return control };
    let (blur, escape) = (target.clone(), target.clone());
    control.on_focus_change_before_next_input(move |s: &mut State, focused, _| {
        if !focused { disarm_discard(s, &blur); }
    }).on_key(move |s: &mut State, event: &KeyEvent, _| {
        event.key == Key::Escape && disarm_discard(s, &escape)
    }).on_press_tx(move |s: &mut State, tx| press_discard(s, tx, &target))
}

/// RoutineChanges: a copy run's last changes, waiting for Keep or Discard.
fn changes_card(s: &State, r: &Value, card: El, p: &Palette) -> El {
    let Some(staged) = r.get("staged").filter(|s| s.is_object()) else { return card };
    let id = r["routineId"].as_str().unwrap_or("").to_owned();
    let mut files: Vec<String> = staged["changed"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(str::to_owned)).collect();
    files.extend(staged["deleted"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(|f| format!("{f} (deleted)"))));
    let n = files.len();
    let named = files.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
    let more = if n > 4 { format!(" and {} more", n - 4) } else { String::new() };
    let line = if n == 1 {
        "Nothing has reached the folder. Keep writes it into the folder; Discard throws it away. It runs again once you choose."
    } else {
        "Nothing has reached the folder. Keep writes them into the folder; Discard throws them away. It runs again once you choose."
    };
    let l = crate::look::controls::Look::of(p);
    let name = r["name"].as_str().unwrap_or("Routine");
    let keep = DiscardTarget::from_row(r, false);
    let open = id.clone();
    let waiting = "Waiting for you";
    card.child(
        col()
            .gap(6.0)
            .key(format!("routine-changes-{id}"))
            .role("group").label(format!("Changes waiting from {name}"))
            .child(text(format!("{waiting} · its last run changed {n} file{} in its copy", if n == 1 { "" } else { "s" }))
                .key(format!("routine-changes-head-{id}")).font(type_::LABEL).color(l.c("text-muted"))
                .spans(vec![rune::text::Span::new(0, waiting.len()).bold().color(l.c("text-primary"))]).wrap())
            .child(text(format!("{named}{more}")).font(type_::LABEL).color(p.text).wrap())
            .child(text(line).font(type_::LABEL).color(p.secondary).wrap())
            .child(
                row()
                    .gap(10.0)
                    .child(button("Keep", p).key(format!("routine-keep-{id}")).on_press(move |s: &mut State| {
                        if let Some(keep) = &keep { settle_target(s, keep, locust_core::routine_recovery::Settle::Keep); }
                    }))
                    .child(discard_button(s, &l, name, format!("routine-discard-{id}"), DiscardTarget::from_row(r, false)))
                    .child(button("Open the copy", p).key(format!("routine-open-copy-{id}")).on_press(move |s: &mut State| open_copy(s, &open))),
            ),
    )
}

/// BoardScreen.tsx's routine wait: a routine whose copy waits for Keep or Discard sits in Needs you, above the
/// conversations, with its teammate's face, Keep, Discard (asked first) and Open the copy -- the same settle the
/// Routines screen uses. Its title line opens Routines with that routine in view.
pub(super) fn board_wait_card(s: &State, id: &str, name: &str, l: &crate::look::controls::Look) -> El {
    use crate::conversation_board::{wait_card, wait_open};
    let mate = s.org.routines.iter().find(|r| r.id == id).and_then(|r| r.teammate.as_deref())
        .and_then(|tid| s.teammates.iter().find(|t| t.id == tid));
    // `faceOf` (BoardScreen.tsx:129-134): the owner's face at `BOT_SIZE.conversationOwner`, or an empty ring.
    let face = mate.map(|mate| crate::look::faces::worn_face(s, &format!("board-routine-{id}"), &mate.id, &mate.name, s.looks.get(&mate.id), 20.0, l));
    let target = s.routines.file["routines"].as_array().into_iter().flatten()
        .find(|r| r["routineId"] == id).and_then(|r| DiscardTarget::from_row(r, true));
    let keep = target.clone();
    let (copy, open) = (id.to_owned(), id.to_owned());
    let head = wait_open(l, id, face, name, mate.map(|mate| mate.name.as_str()), "Waiting for you")
        .key(format!("board-routine-open-{id}"))
        .on_press_tx(move |s: &mut State, tx| {
            if crate::pages::is(s, crate::pages::Page::Board) {
                crate::pages::show(s, crate::pages::Page::Conversation);
            }
            show_routine(s, &open, tx);
        });
    let acts = vec![
        crate::look::controls::primary_button(l, "Keep", false).key(format!("board-routine-keep-{id}"))
            .on_press(move |s: &mut State| {
                if let Some(keep) = &keep { settle_target(s, keep, locust_core::routine_recovery::Settle::Keep); }
            }),
        discard_button(s, l, name, format!("board-routine-discard-{id}"), target),
        // `.lc-linkbutton` (shell.css:4029-4037), at the card's own size.
        row().center_y().key(format!("board-routine-copy-{id}")).role("button").label("Open the copy").focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .child(text("Open the copy").font(type_::BODY).color(l.c("lime"))
                .spans(vec![rune::Span::new(0, "Open the copy".len()).underline(l.c("lime"))]))
            .on_press(move |s: &mut State| open_copy(s, &copy)),
    ];
    wait_card(l, format!("board-routine-{id}"), head, Vec::new(), acts)
}

/// Open the folder a routine's copy is in (the Routines screen's and the Board's Open the copy).
pub(super) fn open_copy(s: &mut State, id: &str) {
    if s.routines.copy_open_root.is_some() { return; }
    let Some(engine) = &s.routines.engine else { return };
    let copies = engine.host.routine_copies();
    let staged = s.routines.file["routines"].as_array().into_iter().flatten().find(|r| r["routineId"] == id).and_then(|r| r.get("staged"));
    match staged.map_or_else(|| copies.path(id), |staged| copies.staged_path(id, staged)) {
        Ok(path) => {
            let held = engine.host.store();
            let scope = (held.root().to_owned(), held.electron().to_owned());
            if s.data.as_ref().is_none_or(|data| data.root() != scope.0.as_path() || data.electron() != scope.1.as_path()) { return; }
            #[cfg(test)]
            let open = crate::header_menu::opener_for_press();
            #[cfg(not(test))]
            let open: crate::header_menu::FolderOpener = std::sync::Arc::new(|dir| {
                locust_core::desktop_open::folder_checked(dir, locust_core::desktop_open::Completion::Answer).map_err(|e| e.to_string())
            });
            let root = scope.0.clone();
            s.routines.copy_open_root = Some(scope);
            s.routines.copy_open_job.request((path, root, open), |(path, root, open)| {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let actual = path.canonicalize().map_err(|_| "That folder is not there.".to_owned())?;
                    let leaf = path.file_name().ok_or_else(|| "That folder is not there.".to_owned())?;
                    // One of this app's copies, or one Electron keeps (`RoutineCopies::staged_path`).
                    let kept_in = if path.starts_with(&root) { root.canonicalize().map(|root| root.join("routine-copies")) }
                        else { path.parent().unwrap_or(&path).canonicalize() }.map_err(|_| "That folder is not there.".to_owned())?;
                    if !actual.is_dir() || actual != kept_in.join(leaf) {
                        return Err("That folder is not there.".into());
                    }
                    open(&actual)
                })).unwrap_or_else(|_| Err("The file manager could not be opened.".into()));
                result.map_err(|e| format!("The copy could not be opened: {e}"))
            });
        }
        Err(e) => s.routines.error = e,
    }
}

fn land_copy_open(s: &mut State) -> bool {
    let Some(root) = s.routines.copy_open_root.as_ref() else { return false; };
    let pending = s.routines.copy_open_job.is_pending();
    let result = s.routines.copy_open_job.take();
    if result.is_none() && pending { return false; }
    let same_root = s.data.as_ref().is_some_and(|data| data.root() == root.0.as_path() && data.electron() == root.1.as_path());
    s.routines.copy_open_root = None;
    if same_root {
        if let Some(Err(error)) = result { s.routines.error = error; }
    }
    true
}

/// Routines with this routine in view (App.tsx `showRoutine`): the screen opens and marks its row.
pub(super) fn show_routine(s: &mut State, id: &str, tx: &mut Tx) {
    open(s);
    s.routines.focus = Some(id.to_owned());
    // AutomationsScreen.tsx:106–108: scrollIntoView({ block: 'center' })
    // uses the default immediate scroll (no smooth scroll in shell.css).
    tx.scroll_center_in_instant("routines-scroll", format!("routine-{id}"));
}

/// The runner and its host over this window's data folder, made the first time they are needed.
fn engine(s: &mut State) -> Option<&mut Engine> {
    // Recover and start scheduled work only after the owner is known.
    // An empty local register before the join is not a routine end.
    if crate::startup_engine_waiting(s) { return None; }
    let store = s.data.clone()?;
    let opened_at = s.routines.opened_at.with_timezone(&chrono::Utc);
    Some(s.routines.engine.get_or_insert_with(|| {
        let host = super::phone_section::routine_host(&s.phone_anywhere_link, store.clone(), opened_at);
        let routines = std::sync::Arc::new(locust_core::routines::progress::StoreRoutines(store));
        let runner = std::sync::Arc::new(locust_core::routine_runner::RoutineRunner::new(routines, host.clone()));
        Engine {
            runner,
            host,
            busy: Default::default(),
            answers: Default::default(),
            last_tick: None,
            last_watch: None,
            last_ended: None,
        }
    }))
}

/// Work for the runner, off the window's thread: a run, a decision or a settle can start a turn or copy a folder.
/// False when nothing was started, with the reason in `routines.error`: no answer will come.
fn background(s: &mut State, work: impl FnOnce(&Engine) -> Answer + std::marker::Send + 'static) -> bool {
    if crate::startup_engine_waiting(s) {
        s.routines.error = locust_core::engine_api::OWNER_UNKNOWN.into();
        return false;
    }
    if engine(s).is_none() {
        s.routines.error = "Open a project folder before running routines.".into();
        return false;
    }
    s.routines.error.clear();
    s.routines.said.clear();
    let Some(engine) = &s.routines.engine else { return false };
    let worker = Engine {
        runner: engine.runner.clone(),
        host: engine.host.clone(),
        busy: engine.busy.clone(),
        answers: engine.answers.clone(),
        last_tick: None,
        last_watch: None,
        last_ended: None,
    };
    std::thread::spawn(move || {
        // Other apps use only the profile's actual arrival owner. A later
        // worker can acquire and advertise after the old window goes away.
        #[cfg(not(test))]
        locust_core::door_routines::offer_for(worker.host.store(), worker.runner.clone());
        let answer = work(&worker);
        worker.answers.lock().unwrap_or_else(|e| e.into_inner()).push(answer);
    });
    true
}

fn start_run(s: &mut State, id: &str) {
    if let Some(routine) = s
        .routines
        .file
        .get("routines")
        .and_then(Value::as_array)
        .and_then(|rs| rs.iter().find(|r| r["routineId"] == id))
        .cloned()
    {
        let inputs = locust_core::routine_inputs::parse_inputs_array(&routine["inputs"]).unwrap_or_default();
        if !inputs.is_empty() {
            let values = inputs
                .iter()
                .map(|inp| {
                    let initial = if inp.kind == locust_core::routine_inputs::RoutineInputKind::Folder {
                        ""
                    } else {
                        inp.default.as_deref().unwrap_or("")
                    };
                    limited_field(initial, locust_core::routine_inputs::MAX_INPUT_VALUE)
                })
                .collect();
            s.routines.run_dialog = Some(RunDialogState {
                routine_id: id.to_owned(),
                routine_name: routine["name"].as_str().unwrap_or("Routine").to_owned(),
                routine,
                inputs,
                values,
                error: String::new(),
                pending: None,
            });
            return;
        }
    }
    let id = id.to_owned();
    background(s, move |e| match e.runner.run(&id, None) {
        Ok(Ok(_)) => Answer::Said(String::new()),
        Ok(Err(refused)) | Err(refused) => Answer::Refused(refused),
    });
}

fn decide(s: &mut State, id: &str, attempt: &str, step: u64, decision: &str) {
    let key = (id.to_owned(), attempt.to_owned());
    let current = s.routines.file["routines"].as_array().into_iter().flatten()
        .find(|routine| routine["routineId"] == id)
        .map(|routine| &routine["execution"]);
    let Some(current) = current.filter(|e| e["attemptId"] == attempt && e["step"] == step
        && e["status"] != "running" && e["status"] != "abandoned") else { return };
    let asked = current["status"] == "held" && current["waitsForOk"] == true;
    if !asked && (s.routines.reviewed.as_deref() != Some(attempt)
        || (decision == "continue" && (current["canContinue"] != true || current["of"].as_u64().is_none_or(|of| step >= of))))
    {
        return;
    }
    if !s.routines.recovery_busy.insert(key.clone()) { return; }
    s.routines.recovery_error.remove(&key);
    if s.data.is_none() {
        complete_recovery(s, key, Some("Could not record your decision. Reload routines and check the saved attempt before trying again.".into()));
        return;
    }
    let request = json!({"routineId": id, "attemptId": attempt, "step": step, "decision": decision});
    let held = key.clone();
    let started = background(s, move |e| Answer::Recovery {
        key,
        error: locust_core::routine_recovery::decide(&request, true, Some(&e.runner)).err(),
    });
    // Nothing was started, so no answer will free the buttons: say why on the card now.
    if !started {
        let why = std::mem::take(&mut s.routines.error);
        complete_recovery(s, held, Some(why));
    }
}

fn complete_recovery(s: &mut State, key: (String, String), error: Option<String>) {
    s.routines.recovery_busy.remove(&key);
    if s.routines.reviewed.as_deref() == Some(key.1.as_str()) { s.routines.reviewed = None; }
    if let Some(error) = error { s.routines.recovery_error.insert(key, error); }
}

fn settle_target(s: &mut State, target: &DiscardTarget, decision: locust_core::routine_recovery::Settle) {
    if !target.is_shown(s) { return; }
    let Some(store) = s.data.clone() else { return };
    let id = target.id.clone();
    let staged = target.staged.clone();
    background(s, move |e| {
        let answer = locust_core::routine_recovery::settle_exact(&store, e.host.routine_copies(), &id, &staged, decision);
        locust_core::routine_runner::Host::notify(&*e.host, locust_core::routine_runner::Update::RecoveryChanged);
        match answer {
            Ok(said) => Answer::Said(said),
            Err(refused) => Answer::Refused(refused),
        }
    });
}

// The startup-owner regression uses the old direct entry to prove that
// no settlement worker can be launched before the engine is known.
#[cfg(test)]
pub(super) fn settle(s: &mut State, id: &str, decision: locust_core::routine_recovery::Settle) {
    if crate::startup_engine_waiting(s) {
        s.routines.error = locust_core::engine_api::OWNER_UNKNOWN.into();
        return;
    }
    let target = s.routines.file["routines"].as_array().into_iter().flatten()
        .find(|row| row["routineId"] == id)
        .and_then(|row| DiscardTarget::from_row(row, crate::pages::is(s,crate::pages::Page::Board)));
    if let Some(target) = target { settle_target(s,&target,decision); }
}

/// Why the schedule is not being followed. The store's own code for an unreadable file is not words for a person.
fn behind(why: &str) -> String {
    if why == crate::routines::UNREADABLE {
        return "Your routines could not be read, so none will start on its own.".into();
    }
    format!("Routines could not be brought up to date: {why}")
}
pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = land_write(s) | land_shelf_refresh(s) | land_copy_open(s) | poll_folder_labels(s);
    if s.routines.armed_discard.as_ref().is_some_and(|(target, _)| !target.is_shown(s)) {
        s.routines.armed_discard = None;
        changed = true;
    }
    if let Some((id, state)) = s.routines.hook_pending.lock().unwrap_or_else(|e| e.into_inner()).take() {
        s.routines.hook_state = Some((id, state));
        s.routines.hook_busy = false;
        changed = true;
    }
    let cadence = s.routines.cadence;
    // The runner may hold its own lock throughout a start. Do not ask following()
    // on the window thread before the held start has answered.
    let input_run_pending = s.routines.pending_input_runs != 0;
    let Some(engine) = engine(s) else { return changed };
    // The schedule, the watched folders and the ends of the steps it follows: one piece of work at a time.
    let now = std::time::Instant::now();
    let due = |last: Option<std::time::Instant>, every: Duration| last.is_none_or(|l| now.duration_since(l) >= every);
    if !input_run_pending && !engine.busy.load(std::sync::atomic::Ordering::SeqCst) {
        let tick = due(engine.last_tick, cadence.tick);
        let watch = due(engine.last_watch, cadence.watch);
        let ended = due(engine.last_ended, cadence.ended) && engine.runner.following_now() != Some(false);
        if tick || watch || ended {
            if tick {
                engine.last_tick = Some(now);
            }
            if watch {
                engine.last_watch = Some(now);
            }
            if ended {
                engine.last_ended = Some(now);
            }
            engine.busy.store(true, std::sync::atomic::Ordering::SeqCst);
            let (runner, host, busy, answers) = (engine.runner.clone(), engine.host.clone(), engine.busy.clone(), engine.answers.clone());
            std::thread::spawn(move || {
                #[cfg(not(test))]
                locust_core::door_routines::offer_for(host.store(), runner.clone());
                let mut tick = tick;
                if watch
                    && let Ok(list) = locust_core::routines::progress::all(host.store())
                    && host.watch(&list)
                {
                    tick = true;
                }
                if tick {
                    // index.ts's `tickRoutines` starts with `syncHooks()`, which notes a sync that fails.
                    host.hooks().sync_or_note(host.store().root());
                }
                let result = if tick { runner.tick(locust_core::routine_runner::Host::now(&*host)).map(|_| ()) } else if ended && runner.following() { runner.ended() } else { Ok(()) };
                if let Err(e) = result {
                    answers.lock().unwrap_or_else(|e| e.into_inner()).push(Answer::Behind(behind(&e)));
                }
                busy.store(false, std::sync::atomic::Ordering::SeqCst);
            });
        }
    }
    let updates = engine.host.take_updates();
    let answers = std::mem::take(&mut *engine.answers.lock().unwrap_or_else(|e| e.into_inner()));
    let mut reload_now = !answers.is_empty();
    let mut listed = false;
    for update in updates {
        changed = true;
        use locust_core::routine_runner::{Level, Update};
        match update {
            Update::MissionStarted { mission_id, routine_id, .. } => {
                s.routines.missions.insert(mission_id, routine_id);
                reload_now = true;
                listed = true;
            }
            Update::Notice { mission_id, message, level, .. } => {
                if let Some(routine) = s.routines.missions.get(&mission_id).cloned() {
                    s.routines.notices.insert(routine, (message.clone(), level == Level::Warning));
                }
                if level == Level::Warning {
                    s.status = message;
                }
            }
            Update::AskFirst{name,routine,step}=>{
                let (title,body)=locust_core::attention::routine_question(name.as_deref(),&routine,step);
                crate::attention_watch::desktop(s,&title,&body);
            }
            Update::RecoveryChanged => {
                reload_now = true;
                crate::home_panel::routines_moved(s);
            }
            Update::Blocked { name, message, retry_at, .. } => {
                let at = local_time(&json!(retry_at));
                s.routines.error = format!("\"{name}\" could not start on its own: {message} It tries again at {at}.");
            }
        }
    }
    for answer in answers {
        changed = true;
        match answer {
            Answer::Said(said) if !said.is_empty() => s.routines.said = said,
            Answer::Said(_) => {}
            Answer::Refused(refused) => s.routines.error = refused,
            Answer::Behind(_) if !s.routines.error.is_empty() => {}
            Answer::Behind(why) => s.routines.error = why,
            Answer::RunInputs { request, result } => {
                s.routines.pending_input_runs -= 1;
                let matches = s.routines.run_dialog.as_ref()
                    .and_then(|dlg| dlg.pending.as_ref())
                    .is_some_and(|current| std::sync::Arc::ptr_eq(current, &request));
                if matches {
                    match result {
                        Ok(()) => close_run(s),
                        Err(why) => {
                            let dlg = s.routines.run_dialog.as_mut().unwrap();
                            dlg.pending = None;
                            dlg.error = why;
                        }
                    }
                } else if let Err(why) = result {
                    // Cancel only closes the dialog; it does not cancel an admitted start.
                    // A later refusal must not close or overwrite a different dialog.
                    s.routines.error = why;
                }
            }
            Answer::Recovery { key, error } => complete_recovery(s, key, error),
        }
    }
    if reload_now {
        request_shelf_refresh(s);
    }
    if listed {
        refresh_recent(s);
    }
    changed
}

fn serialize_input_rows(rows: &[InputDraft]) -> Vec<Value> {
    rows.iter()
        .filter(|r| !r.key.text.trim().is_empty() || !r.label.text.trim().is_empty())
        .map(|r| {
            let mut obj = serde_json::Map::new();
            obj.insert("key".into(), json!(r.key.text.trim()));
            obj.insert("label".into(), json!(r.label.text.trim()));
            obj.insert("kind".into(), json!(r.kind));
            obj.insert("required".into(), json!(r.required));
            if r.kind == "choice" {
                let opts: Vec<String> = r
                    .options
                    .text
                    .lines()
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
                obj.insert("choices".into(), json!(opts));
            }
            let def = r.default_val.text.trim();
            if r.kind != "folder" && !def.is_empty() {
                obj.insert("default".into(), json!(def));
            }
            Value::Object(obj)
        })
        .collect()
}

fn inputs_editor(s: &State, p: &Palette) -> El {
    let l = crate::window_glass::dialog_look(s, p.dark);
    let mut box_el = col().key("routine-inputs").w_full().gap(8.0);
    box_el = box_el.child(field_label(&l, "Inputs").key("routine-inputs-label"))
        .child(text("Write {{key}} in a step where an answer belongs. Automatic runs use defaults; required answers without defaults must be entered by hand.")
            .key("routine-input-instructions").font(type_::BODY.lh(type_::BODY.size * 1.5)).color(l.c("text-muted")).wrap());
    for (i, row_draft) in s.routines.input_rows.iter().enumerate() {
        let next_kind = match row_draft.kind.as_str() {
            "text" => "long-text",
            "long-text" => "choice",
            "choice" => "folder",
            _ => "text",
        };
        let mut item = col()
            .w_full()
            .padding(6.0).my(6.0)
            .gap(6.0)
            .border(1.0, l.c("border-hairline")).border_layout()
            .radius(l.t.px("radius-button"))
            .role("group").label(format!("Input {}", i + 1))
            .child(text(format!("Input {}", i + 1)).key(format!("routine-input-legend-{i}")).font(type_::BODY).color(l.c("text-primary")))
            .child(
                col().w_full()
                    .gap(6.0)
                    .child(
                        col().grow(1.0).child(text("Key").font(type_::BODY).color(l.c("text-primary"))).child(
                        dialog_line_input(&l, text_input(&row_draft.key, l.ty.control))
                            .key(format!("routine-input-key-{i}"))
                            .label(format!("Input {} key", i + 1))
                            .on_edit(move |s: &mut State| &mut s.routines.input_rows[i].key)),
                    )
                    .child(
                        col().grow(1.0).child(text("Label").font(type_::BODY).color(l.c("text-primary"))).child(
                        dialog_line_input(&l, text_input(&row_draft.label, l.ty.control))
                            .key(format!("routine-input-label-{i}"))
                            .label(format!("Input {} label", i + 1))
                            .on_edit(move |s: &mut State| &mut s.routines.input_rows[i].label)),
                    )
                    .child(
                        button(&format!("Kind: {}", row_draft.kind), p)
                            .key(format!("routine-input-kind-{i}"))
                            .on_press(move |s: &mut State| {
                                let Some(row) = s.routines.input_rows.get_mut(i) else { return; };
                                if next_kind == "folder" || next_kind == "choice" || row.kind == "choice" {
                                    row.default_val.replace_text("");
                                }
                                row.options.replace_text(if next_kind == "choice" { "First\nSecond" } else { "" });
                                row.kind = next_kind.to_owned();
                            }),
                    )
                    .child(
                        form_checkbox(&l, &format!("routine-input-req-{i}"), "Required", row_draft.required)
                        .on_press(move |s: &mut State| {
                            s.routines.input_rows[i].required = !s.routines.input_rows[i].required;
                        }),
                    ),
            );
        if row_draft.kind == "choice" {
            item = item.child(text("Choices, one per line").font(type_::BODY).color(l.c("text-primary"))).child(
                form_area(&l, &row_draft.options, 4.0)
                    .key(format!("routine-input-options-{i}"))
                    .label(format!("Input {} choices", i + 1))
                    .on_edit(move |s: &mut State| &mut s.routines.input_rows[i].options),
            );
        }
        if row_draft.kind == "folder" {
            item = item.child(text("Chosen with the folder picker when you run; no default.")
                .key(format!("routine-input-folder-note-{i}")).font(type_::BODY.lh(type_::BODY.size * 1.5)).color(l.c("text-muted")).wrap());
        } else {
            let value = if row_draft.kind == "long-text" {
                form_area(&l, &row_draft.default_val, 3.0)
            } else {
                dialog_line_input(&l, text_input(&row_draft.default_val, l.ty.control))
            }.key(format!("routine-input-default-{i}")).label(format!("Input {} default", i + 1))
                .on_edit(move |s: &mut State| &mut s.routines.input_rows[i].default_val);
            item = item.child(text("Default").font(type_::BODY).color(l.c("text-primary"))).child(value);
        }
        // RoutineInputs.tsx:33 puts Remove after the default/folder note, not in the wide field row.
        let remove = format!("Remove input {}", i + 1);
        item = item.child(ghost(&remove, p).key(format!("routine-input-remove-{i}")).on_press(move |s: &mut State| {
            if i < s.routines.input_rows.len() { s.routines.input_rows.remove(i); }
        }));
        box_el = box_el.child(item);
    }
    let add = ghost("Add input", p).key("routine-add-input");
    if s.routines.input_rows.len() >= locust_core::routine_inputs::MAX_INPUTS {
        box_el = box_el.child(add.disabled(true).focusable(false));
    } else {
        box_el = box_el.child(add.on_press(|s: &mut State| {
            let rows = &mut s.routines.input_rows;
            if rows.len() >= locust_core::routine_inputs::MAX_INPUTS { return; }
            let mut number = rows.len() + 1;
            while rows.iter().any(|r| r.key.text == format!("input_{number}")) { number += 1; }
            rows.push(InputDraft {
                key: limited_field(&format!("input_{number}"), 32),
                label: limited_field("", 80),
                kind: "text".into(), required: true,
                options: field(""), default_val: limited_field("", locust_core::routine_inputs::MAX_INPUT_VALUE),
            });
        }));
    }
    box_el
}

/// The values as typed, settled as a run would settle them: Err says what is still missing or wrong.
fn run_values_settled(dlg: &RunDialogState) -> Result<(), String> {
    let mut given = serde_json::Map::new();
    for (i, inp) in dlg.inputs.iter().enumerate() {
        if let Some(v) = dlg.values.get(i) {
            given.insert(inp.key.clone(), json!(v.text));
        }
    }
    locust_core::routine_inputs::resolve_values(&dlg.inputs, Some(&Value::Object(given))).map(|_| ())
}

// A RoutineRunDialog can hold MAX_INPUTS independent Select instances, each
// with its own trigger and destination. The picker in settings_components
// supplies the shared pointer, keyboard, typeahead and dismissal behaviour.
use crate::settings_panel::components::{Select, SelectOption};
type RunSelect = (&'static str, fn(&mut State, usize));

macro_rules! run_selects {
    ($($i:literal),+ $(,)?) => {
        [$((concat!("routine-run-select-", stringify!($i)), choose_run_value::<$i>)),+]
    };
}
const RUN_SELECTS: [RunSelect; locust_core::routine_inputs::MAX_INPUTS] =
    run_selects![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

fn choose_run_value<const I: usize>(s: &mut State, picked: usize) {
    let Some(dlg) = &mut s.routines.run_dialog else { return };
    let Some(input) = dlg.inputs.get(I) else { return };
    if input.kind != locust_core::routine_inputs::RoutineInputKind::Choice { return; }
    let value = if picked == 0 {
        ""
    } else {
        let Some(value) = input.choices.as_deref().and_then(|choices| choices.get(picked - 1)) else { return };
        value
    };
    if let Some(entry) = dlg.values.get_mut(I) {
        entry.replace_text(value);
    }
}

fn run_choice_options(i: usize, input: &locust_core::routine_inputs::RoutineInput) -> Vec<SelectOption> {
    // RoutineInputs.tsx:62 includes a selectable empty answer even for required values.
    std::iter::once(SelectOption {
        key: format!("routine-run-choice-{i}-blank"), words: "Choose an answer".into(), disabled: false,
    }).chain(input.choices.as_deref().unwrap_or_default().iter().enumerate().map(|(j, option)| SelectOption {
        key: format!("routine-run-choice-{i}-{j}"), words: option.clone(), disabled: false,
    })).collect()
}

fn run_choice_select<'a>(dlg: &RunDialogState, i: usize, label: &'a str, options: &'a [SelectOption]) -> Select<'a> {
    let (key, choose) = RUN_SELECTS[i];
    let value = dlg.values.get(i).map(|v| v.text.as_str()).unwrap_or_default();
    let current = if value.is_empty() { Some(0) } else { options.iter().skip(1).position(|opt| opt.words == value).map(|j| j + 1) };
    Select { key, label, current, options, disabled: false, width: 0.0, choose }
}

fn run_choice_menu(s: &State, p: &Palette) -> Option<El> {
    let dlg = s.routines.run_dialog.as_ref()?;
    let i = RUN_SELECTS.iter().position(|(key, _)| s.settings_panel.select.is_open(key))?;
    let input = dlg.inputs.get(i)?;
    if input.kind != locust_core::routine_inputs::RoutineInputKind::Choice { return None; }
    let label = format!("Value for {}", input.label);
    let options = run_choice_options(i, input);
    let spec = run_choice_select(dlg, i, &label, &options);
    crate::settings_panel::components::select_menu(&crate::look::controls::Look::of(p), s, spec)
}

fn run_dialog_view(s: &State, dlg: &RunDialogState, p: &Palette) -> El {
    let l = crate::window_glass::dialog_look(s, p.dark);
    let mut box_el = col().w_full().gap(18.0);
    for (i, inp) in dlg.inputs.iter().enumerate() {
        let label = if inp.required {
            format!("{} (required)", inp.label)
        } else {
            inp.label.clone()
        };
        let mut input_group = col().w_full().gap(l.t.px("space-2")).mb(l.t.px("space-3"))
            .child(text(label).font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * 1.55)).color(l.c("text-primary")));
        if inp.kind == locust_core::routine_inputs::RoutineInputKind::Folder {
            let current = dlg.values.get(i).map(|v| v.text.as_str()).unwrap_or("");
            let display = if current.is_empty() { "No folder chosen" } else { current };
            input_group = input_group.child(
                row()
                    .gap(8.0)
                    .child(text(display.to_owned()).font(type_::LABEL).color(p.text).grow(1.0))
                    .child(button(&format!("Choose {}", inp.label), p).role("button").key(format!("routine-run-folder-{i}"))
                        // RoutineInputs.tsx:56 disables the folder picker while the run request is out.
                        .disabled(dlg.pending.is_some()).on_press_tx(move |s: &mut State, tx: &mut Tx| {
                        if s.routines.run_dialog.as_ref().is_none_or(|dlg| dlg.pending.is_some()) { return; }
                        let options = rune::FileDialogOptions { title: "Choose folder".into(), ..Default::default() };
                        tx.open_folder(options, move |s: &mut State, answer, _tx| {
                            let Ok(Some(path)) = answer else { return };
                            let path_str = path.to_string_lossy().into_owned();
                            s.routines.io.register_folder(&path_str);
                            if let Some(d) = &mut s.routines.run_dialog
                                && let Some(v) = d.values.get_mut(i)
                            {
                                *v = field(&path_str);
                            }
                        });
                    })),
            );
        } else if inp.kind == locust_core::routine_inputs::RoutineInputKind::Choice {
            let label = format!("Value for {}", inp.label);
            let options = run_choice_options(i, inp);
            input_group = input_group.child(routine_select_face(s, &l, run_choice_select(dlg, i, &label, &options)));
        } else if let Some(val_edit) = dlg.values.get(i) {
            input_group = input_group.child(
                {
                    let field = text_input(val_edit, l.ty.control);
                    if inp.kind == locust_core::routine_inputs::RoutineInputKind::LongText {
                        // RoutineInputs.tsx:63, textarea rows=3; shell.css:10838–10844.
                        field.w_full().min_h(3.0 * 18.0 + 16.0).px(11.0).py(7.0)
                            .radius(l.t.px("radius-button")).border(1.0, l.c("border-card")).border_layout()
                            .fill(l.c("bg-raised")).color(l.c("text-primary"))
                    } else { dialog_line_input(&l, field) }
                }
                    .key(format!("routine-run-input-{i}"))
                    .label(format!("Value for {}", inp.label))
                    .on_edit(move |s: &mut State| {
                        &mut s.routines.run_dialog.as_mut().unwrap().values[i]
                    }),
            );
        }
        box_el = box_el.child(input_group);
    }
    if !dlg.error.is_empty() {
        box_el = box_el.child(text(dlg.error.clone()).font(type_::BODY).color(l.c("red-text")).wrap());
    }
    // RoutineRunDialog: what is still missing is said under the inputs, and Run routine waits for it (resolveValues).
    let settled = run_values_settled(dlg);
    if let Err(missing) = &settled {
        box_el = box_el.child(text(missing.clone()).key("routine-run-unsettled").font(type_::BODY.lh(type_::BODY.size * 1.5)).color(l.c("text-muted")).wrap());
    }
    // RoutineInputs.tsx:69–72 holds the actual submit until onRun answers.
    let busy = dlg.pending.is_some();
    let disabled = busy || settled.is_err();
    let run = routine_primary(&l, if busy { "Starting…" } else { "Run routine" }, disabled)
        .key("routine-run-submit").disabled(disabled);
    routine_frame(&l, RoutineDialogKind::Run, &format!("Run {}", dlg.routine_name), "Run routine", box_el, Some(
        dialog_actions()
            .child(crate::look::controls::ghost_button(&l, "Cancel").key("routine-run-cancel").on_press(close_run))
            .child(run
                .on_press(|s: &mut State| {
                    let Some(dlg) = s.routines.run_dialog.as_ref().filter(|dlg| dlg.pending.is_none()) else { return };
                    let mut given = serde_json::Map::new();
                    for (i, inp) in dlg.inputs.iter().enumerate() {
                        if let Some(v) = dlg.values.get(i) {
                            given.insert(inp.key.clone(), json!(v.text));
                        }
                    }
                    let routine = dlg.routine.clone();
                    let id = dlg.routine_id.clone();
                    let given_val = Value::Object(given);
                    match s
                        .routines
                        .io
                        .validate_run_inputs(&routine, Some(&given_val))
                    {
                        Ok(_) => {
                            let chosen = s.routines.io.chosen_folders();
                            if engine(s).is_none() {
                                s.routines.run_dialog.as_mut().unwrap().error =
                                    "Open a project folder before running routines.".into();
                                return;
                            }
                            let request = std::sync::Arc::new(());
                            let dlg = s.routines.run_dialog.as_mut().unwrap();
                            dlg.pending = Some(request.clone());
                            dlg.error.clear();
                            s.routines.pending_input_runs += 1;
                            #[cfg(test)]
                            let stand_in = s.routines.run_inputs_stand_in.clone();
                            background(s, move |e| {
                                let check = |p: &str| chosen.contains(p);
                                // The schedule waits for this answer (`pending_input_runs`), so a fault answers too.
                                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    #[cfg(test)]
                                    if let Some(stand_in) = stand_in {
                                        return stand_in(&id, &given_val);
                                    }
                                    match e.runner.run_with_inputs(&id, None, Some(&given_val), Some(&check)) {
                                        Ok(Ok(_)) => Ok(()),
                                        Ok(Err(refused)) | Err(refused) => Err(refused),
                                    }
                                }))
                                .unwrap_or_else(|_| Err("The routine could not be started.".into()));
                                Answer::RunInputs { request, result }
                            });
                        }
                        Err(err) => {
                            if let Some(d) = &mut s.routines.run_dialog {
                                d.error = err;
                            }
                        }
                    }
                }),
        ),
    ))
}

/// Each opens as a preview; a chain opens in the editor (App.tsx `openRoutineTemplate`).

fn use_template(s: &mut State, tid: &str) {
    let ws = s.home.folder_path.as_deref().map(std::path::Path::new).map(locust_core::people::workspace_id);
    match s.routines.io.preview_template(tid, ws.as_deref(), &[]) {
        // App.tsx openRoutineTemplate: a CHAIN opens in the editor, a teammate proposed for each step from this roster,
        // not in the preview that gives every step to one.
        Ok(preview) if preview.hand_off_checks.iter().any(|c| *c) => {
            s.routines.templates_open = false;
            open_chain_draft(s, &preview);
        }
        Ok(preview) => {
            s.routines.templates_open = false;
            s.routines.import_preview = Some(ImportPreviewState { preview, teammate_id: String::new(), error: String::new(), from_template: true });
        }
        Err(e) => s.routines.error = e,
    }
}

/// `RoutineTemplateList` (RoutineTemplates.tsx:34-54, `.lc-templates` shell.css:3119-3178): one card of rows, each row
/// the whole button: the name with its facts at the far end, and what it does under them. No "Use template": the row
/// is what is pressed.
fn template_list(l: &crate::look::controls::Look, templates: &[locust_core::routine_templates::RoutineTemplateInfo]) -> El {
    let mut list = col()
        .key("routine-templates")
        .w_full()
        .padding(2.0)
        .radius(l.t.px("radius-card"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c("border-card"));
    for (at, info) in templates.iter().enumerate() {
        let tid = info.id.clone();
        let meta = locust_core::routine_templates::template_meta(&info);
        let mut entry = col()
            .key(format!("routine-use-template-{}", info.id))
            .role("button")
            .label(format!("{} {} {}", info.name, meta, info.summary))
            .focusable(true)
            .w_full()
            .px(8.0)
            .py(6.0)
            .gap(2.0)
            .radius(l.t.px("radius-control"))
            .hover(l.c("hover-surface"))
            .child(
                row()
                    .w_full()
                    .gap(24.0)
                    .items_baseline()
                    .child(text(info.name.clone()).font(l.ty.control).color(l.c("text-primary")).truncate().grow(1.0).shrink())
                    .child(text(meta).key(format!("routine-template-meta-{}", info.id)).font(type_::LABEL.features("'tnum' 1")).color(l.c("text-muted"))),
            )
            .child(text(info.summary.clone()).key(format!("routine-template-what-{}", info.id)).font(type_::BODY.lh(type_::BODY.size * 1.45)).color(l.c("text-muted")).wrap());
        if !info.asks.is_empty() {
            entry = entry.help(format!("It asks: {}", info.asks.join(" · ")));
        }
        if at > 0 {
            let r = l.t.px("radius-control");
            entry = entry.corners([0.0, 0.0, r, r]).border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"));
        }
        list = list.child(entry.on_press(move |s: &mut State| use_template(s, &tid)));
    }
    list
}

/// `RoutineTemplateDialog` (RoutineTemplates.tsx:56-77): "Start from a template", its one × to close, the note, and
/// the list. It holds the keyboard as `useModal` does; Escape closes it.
fn templates_dialog(s: &State, p: &Palette) -> El {
    let l = crate::window_glass::dialog_look(s, p.dark);
    let title = "Start from a template";
    let body = col().w_full().gap(18.0)
        .child(text("Each opens as a preview. Nothing is added until you give it to a teammate.")
            .key("routine-templates-note").font(type_::BODY.lh(type_::BODY.size * 1.5)).color(l.c("text-muted")).wrap())
        .child(template_list(&l, shipped_templates()));
    routine_frame(&l, RoutineDialogKind::Templates, title, title, body, None)
}

/// The editor, opened on a chain template (`chainDraftFrom`): who takes each step proposed from the team, the checker
/// marked, the role beside each step, and a chain that changes files set to change them, in a copy.
fn open_chain_draft(s: &mut State, preview: &locust_core::routine_io::RoutineImportPreview) {
    use locust_core::routine_templates::{chain_draft_from, DraftTeammate, ProposableTeammate};
    let team: Vec<DraftTeammate> = s
        .teammates
        .iter()
        .map(|t| DraftTeammate {
            who: ProposableTeammate { teammate_id: t.id.clone(), role: t.role.clone(), role_title: None, runtime: t.runtime.clone() },
            route: own_route(t),
        })
        .collect();
    let draft = chain_draft_from(preview, &team, &box_route(s));
    let mut entry = json!({
        "name": draft.name,
        "steps": draft.steps,
        "teammateId": draft.teammate_id.unwrap_or_default(),
        "handOffs": draft.hand_offs,
        "stepRoles": draft.step_roles,
        "inCopy": draft.in_copy,
        "inputs": preview.inputs.iter().map(|i| i.to_json()).collect::<Vec<_>>(),
    });
    if let Some(route) = draft.route {
        entry["route"] = route;
    }
    if let Some(mode) = draft.force_mode {
        entry["mode"] = json!(mode);
    }
    edit(s, entry);
}

const IMPORT_OWNER: &str = "routine-import-owner";

fn import_owner_options(s: &State) -> Vec<crate::settings_panel::components::SelectOption> {
    use crate::settings_panel::components::SelectOption;
    std::iter::once(SelectOption { key: "routine-import-owner-none".into(), words: "Choose a teammate".into(), disabled: false })
        .chain(s.teammates.iter().map(|mate| SelectOption {
            key: format!("routine-import-owner-{}", mate.id), words: mate.name.clone(), disabled: false,
        })).collect()
}

fn import_owner_select<'a>(s: &State, preview: &ImportPreviewState, options: &'a [crate::settings_panel::components::SelectOption])
    -> crate::settings_panel::components::Select<'a>
{
    let current = s.teammates.iter().position(|t| t.id == preview.teammate_id).map_or(0, |i| i + 1);
    crate::settings_panel::components::Select {
        key: IMPORT_OWNER, label: "Give routine to", current: Some(current), options,
        disabled: false, width: 0.0, choose: |s, index| {
            let owner = index.checked_sub(1).and_then(|i| s.teammates.get(i)).map(|t| t.id.clone()).unwrap_or_default();
            if let Some(preview) = &mut s.routines.import_preview { preview.teammate_id = owner; }
        },
    }
}

fn import_owner_menu(s: &State, p: &Palette) -> Option<El> {
    let preview = s.routines.import_preview.as_ref()?;
    let l = crate::look::controls::Look::of(p);
    let options = import_owner_options(s);
    crate::settings_panel::components::select_menu(&l, s, import_owner_select(s, preview, &options))
}

fn import_preview_view(s: &State, imp: &ImportPreviewState, p: &Palette) -> El {
    // RoutineFileDialog.tsx:19–31; shell.css:10815–10819,11248–11260,23335–23368.
    let l = crate::window_glass::dialog_look(s, p.dark);
    let pv = &imp.preview;
    let body = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * 1.55);
    let note = |words: String| text(words).font(type_::BODY.lh(type_::BODY.size * 1.5)).color(l.c("text-muted")).wrap();
    let head = |words: &str| text(words.to_owned()).font(TextStyle { weight: 600.0, ..type_::BODY }).color(l.c("text-secondary"));
    let paragraph = |words: String| text(words).font(body).color(l.c("text-primary")).wrap();
    let list_indent = body.size * 1.4;
    let list = || col().w_full().pl(list_indent).gap(l.t.px("space-2")).mb(l.t.px("space-3"));
    let item = |mark: String, content: El| row().w_full().items_start()
        .child(text(mark).font(body).color(l.c("text-primary")).ml(-list_indent).w(list_indent).a11y_hidden())
        .child(content.shrink().min_w(0.0));
    let mut steps = list();
    for (at, step) in pv.steps.iter().enumerate() {
        let mut content = col().w_full().child(paragraph(step.clone()).key(format!("routine-import-step-{at}")));
        if let Some(Some(role)) = pv.hand_off_roles.get(at) {
            content = content.child(note(format!("Source role: {role}")));
        }
        if pv.hand_off_asks.as_ref().and_then(|a| a.get(at)).copied() == Some(true) {
            content = content.child(note("Waits for your OK before it starts".into()));
        }
        steps = steps.child(item(format!("{}.", at + 1), content));
    }
    let mut box_el = col().w_full().gap(18.0).child(head("Steps")).child(steps).child(head("Inputs"));
    if pv.inputs.is_empty() {
        box_el = box_el.child(paragraph("None".into()));
    } else {
        let mut inputs = list();
        for input in &pv.inputs {
            let mut line = format!("{} · {}", input.label, input.kind.as_str());
            if input.required { line.push_str(" · required"); }
            if let Some(d) = &input.default { line.push_str(&format!(" · default: {d}")); }
            if let Some(c) = &input.choices { line.push_str(&format!(" · choices: {}", c.join(", "))); }
            inputs = inputs.child(item("•".into(), paragraph(line)));
        }
        box_el = box_el.child(inputs);
    }
    if !(imp.from_template && pv.connectors.is_empty()) {
        box_el = box_el.child(head("Connectors it needs"));
        if pv.connectors.is_empty() {
            box_el = box_el.child(paragraph("None named".into()));
        } else {
            let mut connectors = list();
            for c in &pv.connectors {
                connectors = connectors.child(item("•".into(), paragraph(format!("{} · {}", c.name, if c.present { "present" } else { "missing" }))));
            }
            box_el = box_el.child(connectors);
        }
    }
    if let Some(rt) = pv.runtime.as_deref().filter(|r| !r.is_empty()) {
        let named = locust_core::carry_on::display_name(rt);
        box_el = box_el.child(note(format!("Made for {named}. It will use your selected teammate’s route.")));
    }
    let options = import_owner_options(s);
    let give = col().w_full().gap(l.t.px("space-2")).mb(l.t.px("space-3"))
        .child(paragraph("Give it to".into()))
        .child(routine_select_face(s, &l, import_owner_select(s, imp, &options)));
    box_el = box_el.child(give).child(note(if imp.from_template {
        "Every step goes to this teammate. It is added read-only, with no schedule, and runs nothing until you press Run.".into()
    } else {
        "Every step goes to this teammate. Import saves it read-only, with no schedule, and runs nothing.".into()
    }));
    if !imp.error.is_empty() {
        box_el = box_el.child(text(imp.error.clone()).font(type_::BODY).color(l.c("red-text")).wrap());
    }
    let chosen = s.teammates.iter().any(|t| t.id == imp.teammate_id);
    let label = if imp.from_template { "Add a starter routine" } else { "Import routine" };
    let title = if imp.from_template { pv.name.clone() } else { format!("Import {}", pv.name) };
    let confirm = routine_primary(&l, if imp.from_template { "Add routine" } else { "Import routine" }, !chosen)
        .disabled(!chosen);
    routine_frame(&l, RoutineDialogKind::Import, &title, label, box_el, Some(
        dialog_actions()
            .child(crate::look::controls::ghost_button(&l, "Cancel").key("routine-import-cancel").on_press(close_import))
            .child(
                confirm
                    .key("routine-import-confirm")
                    .on_press(|s: &mut State| {
                        let Some(store) = s.data.clone() else { return };
                        let Some(imp) = s.routines.import_preview.as_ref() else { return };
                        let token = imp.preview.token.clone();
                        let teammate_id = imp.teammate_id.clone();
                        let ws = s
                            .home
                            .folder_path
                            .as_deref()
                            .map(std::path::Path::new)
                            .map(locust_core::people::workspace_id);
                        match s
                            .routines
                            .io
                            .import_preview(&store, &token, &teammate_id, ws.as_deref())
                        {
                            Ok(saved) => {
                                close_import(s);
                                s.routines.error.clear();
                                s.routines.said = format!(
                                    "Imported \"{}\".",
                                    saved["name"].as_str().unwrap_or("Routine")
                                );
                                reload(s);
                            }
                            Err(e) => {
                                if let Some(cur) = &mut s.routines.import_preview {
                                    cur.error = e;
                                }
                            }
                        }
                    }),
            ),
    ))
}

fn export_dialog_view(s: &State, exp: &ExportDialogState, p: &Palette) -> El {
    let l = crate::window_glass::dialog_look(s, p.dark);
    // RoutineFileDialog.tsx:45 uses unclassed p/ul inside .lc-dialog__body.
    // Chromium's normal block margins are one inherited body em; the list
    // has its ordinary 40px start padding. The path's text itself wraps.
    let body_style = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * 1.55);
    let ink = l.c("text-primary");
    let body = col().w_full().gap(18.0)
        .child(text("These steps name paths on this machine. Make them text inputs to enter when you run the imported routine, or keep them in the file.")
            .my(body_style.size).font(body_style).color(ink).wrap())
        .child(col().w_full().my(body_style.size).pl(40.0)
            .children(exp.paths.iter().enumerate().map(|(at, line)| {
                row().w_full().items_start()
                    .child(text("•").font(body_style).color(ink).ml(-16.0).w(16.0).a11y_hidden())
                    .child(text(line.clone()).key(format!("routine-export-path-{at}")).font(body_style).color(ink).wrap().shrink().min_w(0.0))
            })));
    routine_frame(&l, RoutineDialogKind::Export, "Paths in this routine", "Export routine paths", body, Some(
            // Both ghost actions have margin-left:auto; share the remaining width between them.
            row().w_full().center_y()
                .child(rune::spacer())
                .child(crate::look::controls::ghost_button(&l, "Cancel").key("routine-export-cancel").on_press(close_export))
                .child(rune::spacer())
                .child(
                    crate::look::controls::ghost_button(&l, "Keep paths").ml(10.0)
                        .key("routine-export-keep-paths")
                        .on_press_tx(|s: &mut State, tx: &mut Tx| {
                            if let Some(exp) = s.routines.export_dialog.take() {
                                export_with_choice(s, &exp.routine, Some(locust_core::routine_io::ExportPaths::Keep), tx);
                            }
                        }),
                )
                .child(
                    routine_primary(&l, "Make paths inputs", false).ml(10.0)
                        .key("routine-export-as-inputs")
                        .on_press_tx(|s: &mut State, tx: &mut Tx| {
                            if let Some(exp) = s.routines.export_dialog.take() {
                                export_with_choice(s, &exp.routine, Some(locust_core::routine_io::ExportPaths::Input), tx);
                            }
                        }),
                )
    ))
}

// Electron main/index.ts:9019 passes the connector reader's last answered names.
fn routine_connector_names(_s: &State) -> Vec<String> {
    #[cfg(not(test))]
    { locust_core::connector_reader::shared().names() }
    #[cfg(test)]
    { _s.connectors.reader.as_ref().map(|reader| reader.names()).unwrap_or_default() }
}

fn open_routine_file(tx: &mut Tx) {
    let options = rune::FileDialogOptions {
        title: "Open routine file".into(),
        ..Default::default()
    }
    .filter("Routine files", &["md", "markdown", "json"]);
    tx.open_file(options, |s: &mut State, answer, _tx| {
        let Ok(Some(path)) = answer else { return };
        let ws = s
            .home
            .folder_path
            .as_deref()
            .map(std::path::Path::new)
            .map(locust_core::people::workspace_id);
        let names = routine_connector_names(s);
        match s.routines.io.preview_file_path(&path, ws.as_deref(), &names) {
            Ok(preview) => {
                s.routines.error.clear();
                                s.routines.import_preview = Some(ImportPreviewState {
                    preview,
                    teammate_id: String::new(),
                    error: String::new(),
                    from_template: false,
                });
            }
            Err(e) => s.routines.error = e,
        }
    });
}

fn begin_export_routine(s: &mut State, routine: Value, tx: &mut Tx) {
    export_with_choice(s, &routine, None, tx);
}

fn export_with_choice(
    s: &mut State,
    routine: &Value,
    paths: Option<locust_core::routine_io::ExportPaths>,
    tx: &mut Tx,
) {
    let team_vals: Vec<Value> = s
        .data
        .as_ref()
        .and_then(|store| locust_core::people::team(store).ok())
        .and_then(|t| t["teammates"].as_array().cloned())
        .unwrap_or_default();
    let names = routine_connector_names(s);
    match s.routines.io.prepare_export(routine, paths, &team_vals, &names) {
        Ok(locust_core::routine_io::ExportOutcome::AbsolutePaths(flagged)) => {
            // Each path with the step that names it (RoutineExportDialog lists "Step 2: <path>").
            let path_strs: Vec<String> = flagged.into_iter().map(|f| format!("Step {}: {}", f.step, f.path)).collect();
            s.routines.export_dialog = Some(ExportDialogState {
                routine: routine.clone(),
                paths: path_strs,
            });
        }
        Ok(locust_core::routine_io::ExportOutcome::Ready {
            text,
            markdown: _,
            file_name,
        }) => {
            save_routine_file_dialog(text, file_name, tx);
        }
        Err(e) => s.routines.error = e,
    }
}

fn save_routine_file_dialog(content: String, suggested: String, tx: &mut Tx) {
    let options = rune::FileDialogOptions {
        title: "Save routine as file".into(),
        file_name: Some(suggested),
        ..Default::default()
    }
    .filter("Markdown or JSON", &["md", "json"]);
    tx.save_file(options, move |s: &mut State, answer, _tx| {
        let Ok(Some(path)) = answer else { return };
        match locust_core::routine_io::write_export(&path, &content, s.data.as_ref()) {
            Ok(()) => {
                s.routines.error.clear();
                s.routines.said = format!("Saved routine to {}.", path.display());
            }
            Err(e) => s.routines.error = e,
        }
    });
}

#[cfg(test)]
fn draw_routine_window(s: &State, cx: &mut rune::Cx<State>) -> El {
    crate::view(s, cx)
}

#[cfg(test)]
#[path = "chain_editor_tests.rs"]
mod chain_editor_tests;

#[cfg(test)]
mod renderer_handoff_tests {
    use super::*;
    fn team() -> Vec<Teammate> {
        [("tm_wren", "Wren"), ("tm_atlas", "Atlas"), ("tm_sable", "Sable")].into_iter().map(|(id,name)| Teammate {
            id:id.into(), name:name.into(), role:"Code & Migrations".into(), runtime:Some("opencode".into()),
            model:Some("opencode/nemotron-3-ultra-free".into()), account:None, busy:false, runs_in:"ask".into(), folder:None
        }).collect()
    }
    fn draw(count: usize) -> rune::Runtime<State> {
        let mut s = State::default(); s.teammates = team().into_iter().take(count).collect();
        crate::pages::show(&mut s, crate::pages::Page::Routines);
        s.routines.entry = json!({"name":"Intake to review", "teammateId":"tm_wren", "steps":["Find the bug.","Plan the fix.","Check the plan."], "handOffs":[{},{"teammateId":"tm_atlas"},{"teammateId":"tm_sable","check":true}]});
        s.routines.fields = vec![field("Intake to review"), field("")];
        s.routines.steps = ["Find the bug.", "Plan the fix.", "Check the plan."].into_iter().map(field).collect();
        let mut rt = rune::Runtime::new(s, draw_routine_window, (1100.0,1800.0), rune::Env::new(true,1.0)); rt.frame(0.0); rt
    }
    fn card_text(r: Value, count: usize) -> String {
        let mut s=State::default(); s.teammates=team().into_iter().take(count).collect();
        s.routines.file=json!({"routines":[r]});
        let mut rt=rune::Runtime::new(s, |s,_| view(s,&Palette::new(true)),(1100.0,1800.0),rune::Env::new(true,1.0)); rt.frame(0.0);
        rt.elements().into_iter().filter_map(|e|e.text).collect::<Vec<_>>().join("\n")
    }
    #[test]
    fn asks_who_takes_each_step_and_whether_it_checks_when_there_is_a_team() {
        let rt = draw(3); let els = rt.elements();
        assert_eq!(els.iter().filter(|e| e.label.as_deref().is_some_and(|l| l.starts_with("Who takes step "))).count(),3);
        let text = els.into_iter().filter_map(|e|e.text).collect::<Vec<_>>().join("\n");
        assert!(text.contains("Wren (runs it)")); assert_eq!(text.matches("Checker: must approve").count(),3);
        assert!(text.contains("a checker must approve for the run to count as done"));
    }
    #[test]
    fn draws_no_choice_for_a_teammate_on_their_own() {
        // Electron's dialog([WREN]): one teammate on a routine with no hand-offs. (A chain with a checker keeps its
        // choices for one teammate: src/ui/chain_editor_tests.rs.)
        let mut rt=draw(1); rt.update(|s,_| { s.routines.entry["handOffs"]=json!([{},{},{}]); s.routines.opened_as_chain=false; }); rt.frame(0.0); let els=rt.elements();
        assert!(!els.iter().any(|e|e.label.as_deref().is_some_and(|l|l.starts_with("Who takes step "))));
        assert!(!els.iter().filter_map(|e|e.text.as_deref()).any(|t|t.contains("Checker")));
    }
    #[test]
    fn names_the_chain_in_step_order_each_teammate_once_in_a_row_the_checker_marked() {
        let mut r=json!({"teammateId":"tm_wren","steps":["a","b","c","d"],"handOffs":[{},{},{"teammateId":"tm_atlas"},{"teammateId":"tm_sable","check":true}]});
        assert_eq!(crate::routines::routine_chain(&r,&team()).as_deref(),Some("Wren → Atlas → Sable (checks)"));
        assert!(card_text(r.clone(),3).contains("Wren → Atlas → Sable (checks)"));
        r["handOffs"]=json!([{},{"teammateId":"tm_atlas"},{},{"check":true}]);
        assert_eq!(crate::routines::routine_chain(&r,&team()[..2]).as_deref(),Some("Wren → Atlas → Wren → Wren (checks)"));
        assert!(card_text(r,2).contains("Wren → Atlas → Wren → Wren (checks)"));
    }
    #[test]
    fn says_nothing_new_for_a_routine_one_teammate_runs_throughout() {
        let mut r=json!({"teammateId":"tm_wren","steps":["a","b","c","d"]});
        assert_eq!(crate::routines::routine_chain(&r,&team()[..1]),None);
        r["handOffs"]=json!([{},{},{},{}]); assert_eq!(crate::routines::routine_chain(&r,&team()[..1]),None);
    }
}


#[cfg(test)]
mod renderer_unowned_tests {
    use super::*;
    fn editor(owner: bool, team: bool, steps: &[&str]) -> State {
        let mut s = State::default();
        if team {
            s.teammates = native::parse_roster(&json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren","role":"Code & Migrations","hue":"lime","createdAt":"2026-09-05T05:00:00.000Z"}]}).to_string()).unwrap();
        }
        edit(&mut s, json!({"name":"Nightly tidy","steps":steps,"teammateId":if owner { Some("tm_wren") } else { None }}));
        s
    }
    fn runtime(s: State) -> rune::Runtime<State> {
        let mut rt = rune::Runtime::new(s, draw_routine_window, (1200.0, 1800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }
    fn words(rt: &rune::Runtime<State>) -> String {
        rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
    }
    fn press_save(rt: &mut rune::Runtime<State>) {
        let (x, y) = rt.find("routine-save").expect("save button");
        rt.pointer_down(x, y); rt.pointer_up(x, y); rt.frame(0.05);
        rt.update(|s, _| wait_for_write_test(s)); rt.frame(0.05);
    }
    #[test]
    fn job200_editor_removing_last_input_saves_the_removal() {
        // RoutineDialog.tsx:177,220–221,763–766: removing the last input changes the
        // editor's input list; its Save must distinguish that from leaving inputs alone.
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
        }
        let temp = Scratch(std::env::temp_dir().join(format!("locust-job200-{}", native::uuid_v4().unwrap())));
        let electron = temp.0.join("electron");
        std::fs::create_dir_all(&electron).unwrap();
        let team = json!({"schemaVersion":1,"teammates":[{
            "teammateId":"tm_wren","name":"Wren","role":"Code & Migrations","hue":"lime",
            "createdAt":"2026-09-05T05:00:00Z","folder":temp.0.to_string_lossy(),
            "route":{"runtime":"codex","model":"synthetic-model","mode":"ask"}
        }]});
        std::fs::write(electron.join("teammates.json"), team.to_string()).unwrap();
        let store = crate::store::Store::new(temp.0.join("native"), electron).unwrap();
        crate::routines::save(&store, json!({"name":"Read","teammateId":"tm_wren","steps":["Read"],"inputs":[
            {"key":"topic","label":"Topic","kind":"text","required":false}
        ]})).unwrap();
        let mut s = State::default();
        s.data = Some(store.clone());
        s.teammates = native::parse_roster(&team.to_string()).unwrap();
        edit(&mut s, crate::routines::list(&store).unwrap()["routines"][0].clone());
        let mut rt = runtime(s);
        assert!(rt.accessibility_action("routine-input-remove-0", rune::accesskit::Action::Click, None));
        rt.frame(0.03);
        assert!(rt.state.routines.input_rows.is_empty());
        press_save(&mut rt);
        assert!(rt.state.routines.error.is_empty(), "{}", rt.state.routines.error);
        assert!(crate::routines::list(&store).unwrap()["routines"][0].get("inputs").is_none());
    }

    // case: says a run going now keeps the steps it started with
    #[test]
    fn says_a_run_going_now_keeps_the_steps_it_started_with() {
        const NOTE: &str = "That run keeps the steps it started with; your changes apply from the next run.";
        let editing = |execution: Value| {
            let mut s = editor(true, true, &["Write a todo page."]);
            let mut r = s.routines.entry.clone();
            r["routineId"] = json!("rt_todo");
            r["execution"] = execution;
            edit(&mut s, r);
            let rt = runtime(s);
            let note = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("routine-running-note")).and_then(|e| e.text);
            (note, words(&rt))
        };
        for status in ["running", "dispatching"] {
            let (note, shown) = editing(json!({"status": status, "step": 1, "of": 1}));
            assert_eq!(note.as_deref(), Some(format!("It is running now. {NOTE}").as_str()), "{status}: {shown}");
        }
        for execution in [Value::Null, json!({"status": "held", "step": 1, "of": 1}), json!({"status": "abandoned"})] {
            let (note, shown) = editing(execution.clone());
            assert!(note.is_none() && !shown.contains("That run keeps the steps"), "{execution}: {shown}");
        }
    }
    // case: says the model and the mode it runs in, not a rule about read-only
    // The title, and RoutineDialog.tsx:252-267's one note: "Wren runs it on <route>, in Edit." then "Each run uses the
    // model Wren last worked on, and always Edit.", with no read-only rule.
    #[test]
    fn says_the_model_and_the_mode_it_runs_in_not_a_rule_about_read_only() {
        let wren = |route: Value| {
            let mut s = State::default();
            let mut mate = json!({"teammateId":"tm_wren","name":"Wren","role":"Code & Migrations","hue":"lime","createdAt":"2026-09-01T00:00:00.000Z"});
            if !route.is_null() {
                mate["route"] = route;
            }
            s.teammates = native::parse_roster(&json!({"schemaVersion":1,"teammates":[mate]}).to_string()).unwrap();
            edit(&mut s, json!({"routineId":"rt_todo","name":"Todo page chain","steps":["Write a todo page."],"teammateId":"tm_wren",
                "route":{"runtime":"cursor","model":"grok-4.7-high","mode":"accept-edits"}}));
            runtime(s)
        };
        let rt = wren(json!({"runtime":"cursor","model":"grok-4.7-high","mode":"accept-edits"}));
        let key = |rt: &rune::Runtime<State>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text);
        assert_eq!(key(&rt, "routine-editor-title").as_deref(), Some("Edit routine"));
        let note = key(&rt, "routine-runs-it").unwrap_or_default();
        assert!(note.starts_with("Wren runs it on ") && note.ends_with(", in Edit. Each run uses the model Wren last worked on, and always Edit."), "{note}");
        assert!(!words(&rt).contains("stays read-only"), "{}", words(&rt));
        // A teammate who has worked on no model yet (`teammate.route === undefined`).
        let rt = wren(Value::Null);
        assert_eq!(key(&rt, "routine-runs-it").as_deref(), Some("Wren runs it, in Edit. Each run uses the model Wren last worked on (this one, until they have worked on one), and always Edit."));
    }
    #[test]
    fn asks_who_will_run_it() {
        let shown = words(&runtime(editor(false, true, &["Tidy the notes folder."])));
        assert!(shown.contains("Who runs it") && shown.contains("Wren") && shown.contains("This conversation was not assigned to anyone"));
    }
    #[test]
    fn will_not_save_until_that_is_answered() {
        let mut rt = runtime(editor(false, true, &["Tidy the notes folder."]));
        assert_eq!(save_refusal(&rt.state).as_deref(), Some("Choose which teammate runs this routine."));
        press_save(&mut rt);
        assert!(rt.state.routines.error.is_empty(), "disabled Save must not dispatch");
        assert!(rt.state.routines.entry["teammateId"].is_null());
    }
    #[test]
    fn picks_nobody_by_default() {
        let rt = runtime(editor(false, true, &["Tidy the notes folder."]));
        let control = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("routine-runner")).unwrap();
        assert_eq!(control.text.as_deref(), Some("Pick a teammate"));
        assert!(rt.state.routines.entry["teammateId"].is_null());
    }
    #[test]
    fn says_so_plainly_when_there_is_nobody_to_pick() {
        let mut rt = runtime(editor(false, false, &["Tidy the notes folder."]));
        assert!(words(&rt).contains("there are no teammates yet"));
        press_save(&mut rt);
        assert!(rt.state.routines.error.is_empty());
    }
    #[test]
    fn asks_nothing_when_the_conversation_already_has_an_owner() {
        let rt = runtime(editor(true, true, &["Tidy the notes folder."]));
        assert!(!words(&rt).contains("Who runs it"));
        assert!(words(&rt).contains("runs it"));
        assert_eq!(save_refusal(&rt.state), None);
    }
    #[test]
    fn will_not_save_and_says_which_step_to_shorten() {
        let mut rt = runtime(editor(true, true, &["Fine.", &"x".repeat(8_001)]));
        assert!(words(&rt).contains("Shorten step 2 to save this routine."));
        press_save(&mut rt);
        assert!(rt.state.routines.error.is_empty());
    }
}

#[cfg(test)]
mod renderer_runner_interaction_tests {
    use super::*;
    #[test]
    fn choosing_a_runner_enables_save_and_retains_the_conversations_steps() {
        let mut s = State::default();
        s.teammates = native::parse_roster(&json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren","role":"Code & Migrations","hue":"lime","createdAt":"2026-09-05T05:00:00.000Z"}]}).to_string()).unwrap();
        edit(&mut s, json!({"name":"Nightly tidy","steps":["Tidy the notes folder."]}));
        let mut rt = rune::Runtime::new(s, draw_routine_window, (1200.0, 1800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(save_refusal(&rt.state).is_some());
        let (x, y) = rt.find("routine-runner-tm_wren").unwrap();
        rt.pointer_down(x, y); rt.pointer_up(x, y); rt.frame(0.05);
        assert_eq!(rt.state.routines.entry["teammateId"], "tm_wren");
        assert_eq!(save_refusal(&rt.state), None);
        assert_eq!(rt.state.routines.steps[0].text, "Tidy the notes folder.");
    }
}

#[cfg(test)]
mod routine_row_lines_tests {
    use super::*;

    /// The routine row wears routineChain with models and routineScheduleSummary, not the teammate's id and the bare
    /// rule (a-routine-says-what-it-runs-on, a-paused-routine-says-so).
    #[test]
    fn the_row_names_who_runs_it_on_what_model_and_says_when_it_is_paused() {
        let mut s = State::default();
        s.teammates = native::parse_roster(
            &json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren","role":"Code & Migrations","hue":"lime","createdAt":"2026-09-05T05:00:00.000Z","route":{"runtime":"cursor","model":"grok-4.7-high","mode":"ask"}}]}).to_string(),
        )
        .unwrap();
        s.routines.file = json!({"routines":[{"routineId":"rt_1","name":"Morning digest","teammateId":"tm_wren","steps":["Say good morning."],"runs":1,
            "createdAt":"2026-10-02T08:00:00.000Z","lastRunAt":"2026-10-02T08:00:00.000Z","schedule":{"kind":"every","hours":1},"paused":true}]});
        let mut rt = rune::Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1200.0, 1800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let text_of = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text);
        // routineChain, then routineRunSummary on the same line; the schedule line is routineScheduleSummary alone, as
        // a-paused-routine-says-so has it: "every hour · paused".
        assert_eq!(text_of("routine-chain-rt_1").as_deref(), Some("Wren (Grok 4.7 High) · 1 step · run 1 time"));
        assert_eq!(text_of("routine-when-rt_1").as_deref(), Some("every hour · paused"));
    }

    /// a-missed-routine-says-missed-and-run-now.test.tsx: the row says Missed, 8:00 AM today, offers Run now, and the
    /// screen says routines run while Locust is open, with the login switch (Off here).
    // case: says Missed, 08:00 today, and the row offers Run now
    #[test]
    fn a_missed_routine_says_missed_and_the_row_offers_run_now() {
        let now = chrono::Local::now();
        let missed = (now - chrono::Duration::minutes(1)).to_rfc3339();
        let clock = (now - chrono::Duration::minutes(1)).format("%-I:%M %p").to_string();
        let mut s = State::default();
        s.routines.file = json!({"routines":[{"routineId":"rt_1","name":"Morning digest","teammateId":"tm_wren","steps":["Say good morning."],"runs":0,
            "createdAt":"2026-10-02T08:00:00.000Z","lastRunAt":missed,"missedAt":missed,"schedule":{"kind":"daily","at":"08:00"}}]});
        let mut rt = rune::Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1200.0, 1800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let text_of = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text.clone());
        let words: Vec<String> = els.iter().filter_map(|e| e.text.clone()).collect();
        if (now - chrono::Duration::minutes(1)).date_naive() == now.date_naive() {
            assert_eq!(text_of("routine-when-rt_1"), Some(format!("Missed, {clock} today")));
        }
        assert!(words.iter().any(|w| w == "Run now"), "{words:?}");
        let log_in = locust_core::machine_words::this_machine().log_in;
        assert!(words.iter().any(|w| w == &format!("Routines run while Locust is open. Start Locust when you {log_in}:")), "{words:?}");
        assert!(words.iter().any(|w| w == "Off"), "{words:?}");
    }
}

#[cfg(test)]
mod routine_hook_ui_tests {
    use super::*;
    use locust_core::routine_hooks::{HOOK_ASK, HOOK_WARNING, RoutineHookState};

    #[test]
    fn a_called_link_in_the_editor_offers_the_kind_privacy_and_ask_words_with_save_first_for_a_new_routine() {
        let mut s = State::default();
        s.teammates = native::parse_roster(
            &json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren","role":"Code & Migrations","hue":"lime","createdAt":"2026-10-02T08:00:00.000Z"}]}).to_string(),
        )
        .unwrap();
        edit(&mut s, json!({"name":"Event","steps":["Read the event"],"teammateId":"tm_wren","schedule":{"kind":"hook"}}));
        let mut rt = rune::Runtime::new(s, draw_routine_window, (1200.0, 1800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let words: String = rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n");
        assert!(words.contains("When a link is called"));
        assert!(words.contains(HOOK_WARNING));
        assert!(words.contains(HOOK_ASK));
        assert!(words.contains("Save the routine to make its link."));
        assert!(words.contains("Settings > Phone"));
        assert!(!words.contains("https://"));
    }

    #[test]
    fn a_saved_hook_shows_url_copy_new_link_and_hook_loss_on_the_card() {
        let mut s = State::default();
        s.routines.file = json!({"routines":[{
            "routineId":"rt_hook",
            "name":"Event",
            "teammateId":"tm_wren",
            "steps":["Read the event"],
            "runs":0,
            "createdAt":"2026-10-02T08:00:00.000Z",
            "schedule":{"kind":"hook"},
            "history":[{"kind":"missed","dueAt":"2026-10-02T09:00:00.000Z","recordedAt":"2026-10-02T09:00:00.000Z","hookCalls":3}]
        }]});
        crate::pages::show(&mut s, crate::pages::Page::Routines);
        let row = s.routines.file["routines"][0].clone();
        edit(&mut s, row);
        s.routines.hook_state = Some(("rt_hook".into(), RoutineHookState::url("https://example.test/v1/room/abc/hook/tok123")));
        let mut rt = rune::Runtime::new(s, draw_routine_window, (1200.0, 1800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let words: String = rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n");
        assert!(words.contains("https://example.test/v1/room/abc/hook/tok123"));
        assert!(words.contains("Copy"));
        assert!(words.contains("New link"));
        assert!(words.contains("3 link calls were not run: calls are kept at most a week, with room for the newest 200 letters."));
    }

    // case: tells a browser the link stays on this computer, with no Copy or New link
    #[test]
    fn tells_a_browser_the_link_stays_on_this_computer_with_no_copy_or_new_link() {
        use locust_core::routine_hooks::LINK_ON_THIS_COMPUTER;
        let mut s = State::default();
        s.teammates = native::parse_roster(
            &json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren","role":"Code & Migrations","hue":"lime","createdAt":"2026-10-02T08:00:00.000Z"}]}).to_string(),
        )
        .unwrap();
        edit(&mut s, json!({"name":"Event","steps":["Read the event"],"teammateId":"tm_wren","schedule":{"kind":"hook"}}));
        s.routines.remote_browser = true;
        let mut rt = rune::Runtime::new(s, draw_routine_window, (1200.0, 1800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let words: String = rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n");
        assert!(words.contains(LINK_ON_THIS_COMPUTER), "{words}");
        assert!(words.contains(HOOK_WARNING));
        assert!(words.contains(HOOK_ASK));
        assert!(!words.contains("Copy"));
        assert!(!words.contains("New link"));
        assert!(!words.contains("Make link"));
        assert!(!words.contains("Save the routine to make its link."));
        assert!(rt.find("routine-hook-url").is_none());
    }
}

#[cfg(test)]
#[path = "routine_card_and_editor_tests.rs"]
mod card_and_editor_tests;

#[cfg(test)]
#[path = "routine_recovery_tests.rs"]
mod recovery_tests;

#[cfg(test)]
#[path = "routines_shelf_tests.rs"]
mod shelf_tests;

#[cfg(test)]
#[path = "way_in_stays_on_shelf_tests.rs"]
mod way_in_stays_on_shelf_tests;

#[cfg(test)]
#[path = "machine_words_ui_tests.rs"]
mod machine_words_ui_tests;

#[cfg(test)]
#[path = "routine_waiting_on_board_tests.rs"]
mod routine_waiting_on_board_tests;

#[cfg(test)]
#[path = "routines_page_tests.rs"]
mod routines_page_tests;

#[cfg(test)]
#[path = "routine_route_mode_window_tests.rs"]
mod routine_route_mode_window_tests;

#[cfg(test)]
#[path = "a_routine_runs_on_its_teammates_route_tests.rs"]
mod a_routine_runs_on_its_teammates_route_tests;

#[cfg(test)]
#[path = "routine_editor_title_tests.rs"]
mod routine_editor_title_tests;

#[cfg(test)]
#[path = "routine_new_runner_tests.rs"]
mod routine_new_runner_tests;

#[cfg(test)]
#[path = "routines_screen_ported_tests.rs"]
mod routines_screen_ported_tests;

#[cfg(test)]
mod automation_audit_tests {
    use super::*;
    use rune::{ElementInfo, Env, Runtime};

    fn fixture() -> State {
        let mut s = State::default();
        crate::scenes::team_scene(&mut s);
        crate::pages::show(&mut s, crate::pages::Page::Routines);
        s.routines.file = json!({"schemaVersion": 1, "routines": [
            {"routineId": "rt_first", "name": "Check the release", "teammateId": "codec", "steps": ["Check it."],
                "route": {"runtime":"codex","mode":"ask"}, "createdAt":"2026-11-01T00:00:00.000Z", "runs":0},
            {"routineId": "rt_second", "name": "Sort the notes", "teammateId": "codec", "steps": ["Sort them."],
                "route": {"runtime":"codex","mode":"ask"}, "createdAt":"2026-11-01T00:00:00.000Z", "runs":0}
        ]});
        s
    }

    fn window(s: State) -> Runtime<State> {
        let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.25);
        rt
    }

    fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
    }

    fn click(rt: &mut Runtime<State>, key: &str) {
        let [x, y, w, h] = element(rt, key).rect;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
    }

    // AutomationsScreen.tsx:379–410 gives Export/Pause/Edit/Remove .lc-iconbutton;
    // shell.css:248–273 transitions the hover, not the active transform.
    #[test]
    fn routine_icons_shrink_on_pointer_down_without_firing_on_down() {
        let css = include_str!("../../../desktop/src/renderer/src/shell.css");
        let active = css.split_once(".lc-iconbutton:active:not(:disabled) {").unwrap().1
            .split_once("scale(").unwrap().1.split_once(')').unwrap().0.parse::<f32>().unwrap();
        for key in ["routine-edit-rt_first", "routine-remove-rt_first"] {
            let mut rt = window(fixture());
            let (x, y) = rt.find(key).expect("routine row action");
            rt.pointer_move(x, y);
            for _ in 0..3 { rt.frame(0.02); }
            let hover = element(&rt, key).hover;
            assert!(hover > 0.05 && hover < 0.95, "{key}: hover still transitioning ({hover})");
            rt.pointer_down(x, y);
            rt.frame(0.0);
            assert!((element(&rt, key).scale - active).abs() < 0.0001, "{key}");
            assert!(rt.state.routines.armed_remove.is_none());
            rt.pointer_move(0.0, 0.0);
            rt.pointer_up(0.0, 0.0);
            rt.frame(0.0);
            assert_eq!(element(&rt, key).scale, 1.0, "{key}: no release spring");
        }
    }

    // case: ArmedButton.tsx:54 — blur takes the question back, before another input can confirm it.
    #[test]
    fn leaving_an_armed_remove_takes_its_question_back() {
        let mut rt = window(fixture());
        click(&mut rt, "routine-remove-rt_first");
        rt.frame(0.0);
        assert_eq!(element(&rt, "routine-remove-rt_first").label.as_deref(), Some(REMOVE_ARMED));

        assert!(element(&rt, "routine-remove-rt_first").focused);
        rt.key(Key::Tab.into());
        rt.frame(0.0);
        assert!(!element(&rt, "routine-remove-rt_first").focused);
        assert!(rt.state.routines.armed_remove.is_none(), "blur must withdraw consent");
        assert_eq!(element(&rt, "routine-remove-rt_first").label.as_deref(), Some("Remove Check the release"));
        assert_eq!(rt.state.routines.file["routines"].as_array().unwrap().len(), 2);
    }

    // case: AutomationsScreen.tsx:289-293,399-405 — the keyed Remove only operates on a row still on the shelf.
    #[test]
    fn a_remove_press_from_the_old_frame_does_not_arm_a_gone_routine() {
        let mut rt = window(fixture());
        rt.update(|s, _| { s.routines.file["routines"].as_array_mut().unwrap().remove(0); });
        click(&mut rt, "routine-remove-rt_first");
        rt.frame(0.0);
        assert!(rt.state.routines.armed_remove.is_none(), "the old button cannot arm the gone routine");
        assert_eq!(rt.state.routines.file["routines"][0]["routineId"], "rt_second");
    }

    // Let the actual modal/card transitions finish before dispatching the
    // keyed accessibility click, which reaches the same on_press handler.
    fn job220_settle(rt: &mut Runtime<State>) {
        for _ in 0..30 { rt.frame(0.04); }
    }
    fn job220_press(rt: &mut Runtime<State>, key: &str) {
        job220_settle(rt);
        assert!(rt.accessibility_action(key, rune::accesskit::Action::Click, None), "missing clickable {key}");
        job220_settle(rt);
    }

    #[test]
    fn a_background_look_that_fails_says_why_in_words_and_never_replaces_the_answer_to_a_press() {
        let mut s = fixture();
        let root = std::env::temp_dir().join(format!("routine-look-fails-{}", locust_core::invariants::unique_nanos()));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        std::fs::create_dir_all(store.root()).unwrap();
        std::fs::write(store.root().join("routines.json"), b"not a routine list").unwrap();
        s.data = Some(store);
        // With the editor open: the list read again beside it leaves the editor's own words alone.
        edit(&mut s, json!({"name":"Fixture draft","teammateId":"codec","steps":["Read the fixture"]}));
        let look = |s: &mut State| {
            let _ = engine(s);
            let now = std::time::Instant::now();
            let held = s.routines.engine.as_mut().unwrap();
            (held.last_tick, held.last_watch, held.last_ended) = (None, Some(now), Some(now));
            s.routines.cadence = Cadence { tick: Duration::from_secs(3600), watch: Duration::from_secs(3600), ended: Duration::from_secs(3600) };
            poll(s);
            let engine = s.routines.engine.as_ref().unwrap();
            let deadline = now + Duration::from_secs(30);
            while engine.busy.load(std::sync::atomic::Ordering::SeqCst) {
                assert!(std::time::Instant::now() < deadline, "the look never ended");
                std::thread::yield_now();
            }
            // The first poll has already taken the answer when the look ends before it returns; the second takes it otherwise.
            poll(s);
        };
        s.routines.error = String::new();
        look(&mut s);
        assert_eq!(s.routines.error, "Your routines could not be read, so none will start on its own.");
        let told = "That routine change could not be confirmed. Check the list before trying again.";
        s.routines.error = told.into();
        look(&mut s);
        assert_eq!(s.routines.error, told, "the person's own press keeps its answer");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn job226_routine_save_with_a_lost_worker_answer_speaks_and_releases_editor() {
        use std::sync::{Arc, Mutex, mpsc};
        // A panic while disposing the unused read hook is outside the
        // write's own catch and makes Latest finish without a receipt.
        // No production code or worker semantics are altered.
        struct LostReply;
        impl Drop for LostReply { fn drop(&mut self) { panic!("fixture lost the routine worker's answer"); } }
        let mut s = fixture();
        let root = std::env::temp_dir().join(format!("lost-routine-answer-{}", locust_core::invariants::unique_nanos()));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("teammates.json", &json!({"schemaVersion":1,"teammates":[{"teammateId":"codec","name":"Codec","role":"Code","hue":"lime","createdAt":"2026-09-05T05:00:00Z","folder":root,"route":{"runtime":"codex","model":"account-default","mode":"ask"}}]})).unwrap();
        store.save_json("routines.json", &json!({"schemaVersion":1,"routines":[]})).unwrap();
        s.routines.file = crate::routines::list(&store).unwrap();
        s.data = Some(store.clone());
        edit(&mut s, json!({"name":"Fixture draft","teammateId":"codec","steps":["Read the fixture"]}));
        let mut rt = Box::new(window(s));
        let (entered, started) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        rt.state.routines.write_gate = Some(Arc::new(move || {
            entered.send(()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        let lost = LostReply;
        rt.state.routines.write_read_gate = Some(Arc::new(move || { let _ = &lost; }));
        job220_press(&mut rt, "routine-save");
        started.recv_timeout(Duration::from_secs(30)).unwrap();
        job220_settle(&mut rt);
        assert!(!element(&rt, "routine-save").focusable);
        // The writer will refuse, so the post-write read hook is never
        // called. The last owner is dropped on the worker after that refusal.
        rt.state.routines.write_read_gate = None;
        let path = store.root().join("routines.json"); // existing profile file
        std::fs::write(&path, b"not a routine list").unwrap();
        release.send(()).unwrap();
        let deadline = std::time::Instant::now()+Duration::from_secs(30);
        while rt.state.routines.write_job.is_pending() {
            assert!(std::time::Instant::now()<deadline,"the fixture worker never finished");
            std::thread::yield_now();
        }
        rt.update(|s,_|{poll(s);});
        job220_settle(&mut rt);
        assert_eq!(element(&rt,"routine-editor-error").text.as_deref(),Some("That routine change could not be confirmed. Check the list before trying again."));
        assert_eq!(rt.state.routines.fields[0].text,"Fixture draft");
        assert!(element(&rt,"routine-save").focusable,"the editor is released after the unanswered write");
        assert_eq!(std::fs::read(&path).unwrap(),b"not a routine list");
        let _=std::fs::remove_dir_all(root);
    }


    #[test]
    fn job253_words_accepted_while_a_routine_save_is_held_are_not_lost() {
        use std::sync::{Arc, Mutex, mpsc};
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        #[inline(never)]
        fn mount(store: &crate::store::Store) -> Box<Runtime<State>> {
            let mut s = fixture();
            s.data = Some(store.clone());
            s.routines.file = crate::routines::list(store).unwrap();
            Box::new(window(s))
        }
        let root = std::env::temp_dir().join(format!("job253-held-edit-{}-{}", std::process::id(), NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[{"teammateId":"codec","name":"Codec","role":"Code","hue":"lime","createdAt":"2026-09-05T05:00:00Z","folder":root,"route":{"runtime":"codex","model":"account-default","mode":"ask"}}]})).unwrap();
        store.save_json("routines.json",&json!({"schemaVersion":1,"routines":[{"routineId":"rt_first","name":"Check the release","teammateId":"codec","steps":["Original words"],"route":{"runtime":"codex","mode":"ask"},"createdAt":"2026-11-01T00:00:00.000Z","runs":0}]})).unwrap();
        let mut rt = mount(&store);
        job220_press(&mut rt,"routine-edit-rt_first");
        let (entered,started) = mpsc::channel();
        let (release,held) = mpsc::channel();
        let held = Mutex::new(held);
        rt.state.routines.write_gate=Some(Arc::new(move || {entered.send(()).unwrap();held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();}));
        job220_press(&mut rt,"routine-save");
        started.recv_timeout(Duration::from_secs(30)).unwrap();
        let words="Important words typed after Save";
        let accepted=rt.accessibility_action("routine-step-0",rune::accesskit::Action::SetValue,Some(rune::accesskit::ActionData::Value(words.into())));
        rt.frame(0.016);
        assert!(accepted,"the mounted editor accepts the AX edit action");
        assert_eq!(rt.state.routines.steps[0].text,words,"the later words really landed before releasing the writer");
        release.send(()).unwrap();
        rt.update(|s,_|wait_for_write_test(s));
        job220_settle(&mut rt);
        let written=crate::routines::list(&store).unwrap();
        let in_editor=!rt.state.routines.fields.is_empty() && rt.state.routines.steps.first().is_some_and(|seat|seat.text==words);
        let kept=written["routines"][0]["steps"][0]==words;
        let _=std::fs::remove_dir_all(root);
        assert!(kept || in_editor,
                "the routine accepted the later words, but Save's older receipt discarded them from both the editor and disk");
    }
    #[test]
    fn job253_a_new_routines_held_save_binds_later_words_to_its_exact_saved_id() {
        use std::sync::{Arc, Mutex, mpsc};
        #[inline(never)]
        fn mount(store: &crate::store::Store) -> Box<Runtime<State>> {
            let mut s = fixture();
            s.data = Some(store.clone());
            s.routines.file = crate::routines::list(store).unwrap();
            s.teammates = locust_core::native::roster_in(store).unwrap();
            assert_eq!(s.teammates.len(), 1);
            s.selected = 0;
            Box::new(window(s))
        }
        let root=std::env::temp_dir().join(format!("job253-new-held-{}",locust_core::invariants::unique_nanos()));
        let store=crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        locust_core::people::save_teammate_id(&store,json!({"name":"Codec","role":"Code & Migrations","hue":"lime","folder":root,"route":{"runtime":"codex","model":"account-default","mode":"ask"}})).unwrap();
        store.save_json("routines.json",&json!({"schemaVersion":1,"routines":[]})).unwrap();
        let mut rt=mount(&store);
        job220_press(&mut rt,"routine-new");
        for (key, words) in [("routine-editor-name","New made-up routine"),("routine-step-0","First words")] {
            assert!(rt.accessibility_action(key,rune::accesskit::Action::SetValue,Some(rune::accesskit::ActionData::Value(words.into()))));
            rt.frame(0.016);
        }
        let (entered,started)=mpsc::channel(); let (release,held)=mpsc::channel(); let held=Mutex::new(held);
        rt.state.routines.write_gate=Some(Arc::new(move||{entered.send(()).unwrap();held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();}));
        job220_press(&mut rt,"routine-save");
        started.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(rt.accessibility_action("routine-step-0",rune::accesskit::Action::SetValue,Some(rune::accesskit::ActionData::Value("Later words".into()))));
        rt.frame(0.016);
        assert_eq!(rt.state.routines.steps[0].text,"Later words");
        release.send(()).unwrap();
        rt.state.routines.write_gate=None;
        rt.update(|s,_|wait_for_write_test(s));job220_settle(&mut rt);
        let saved=crate::routines::list(&store).unwrap();
        assert_eq!(saved["routines"].as_array().unwrap().len(),1);
        let id=saved["routines"][0]["routineId"].clone();
        assert_eq!(rt.state.routines.entry["routineId"],id);
        assert_eq!(rt.state.routines.steps[0].text,"Later words");
        job220_press(&mut rt,"routine-save");
        rt.update(|s,_|wait_for_write_test(s));job220_settle(&mut rt);
        let saved=crate::routines::list(&store).unwrap();
        assert_eq!(saved["routines"].as_array().unwrap().len(),1);
        assert_eq!(saved["routines"][0]["routineId"],id);
        assert_eq!(saved["routines"][0]["steps"][0],"Later words");
        let _=std::fs::remove_dir_all(root);
    }
    // RoutineDialog.tsx:221,755–763; App.tsx:6973–7000. A Save waits
    // only on its worker, disables its own action, and cannot close a later editor.
    #[test]
    fn job220_e_routine_save_is_held_once_and_cannot_close_a_later_editor() {
        use std::sync::{Arc, Mutex, mpsc};
        let mut s = fixture();
        let root = std::env::temp_dir().join(format!("held-routine-write-{}", locust_core::invariants::unique_nanos()));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("teammates.json", &json!({"schemaVersion":1,"teammates":[{"teammateId":"codec","name":"Codec","role":"Code & Migrations","hue":"lime","createdAt":"2026-09-05T05:00:00Z","folder":root,"route":{"runtime":"codex","model":"account-default","mode":"ask"}}]})).unwrap();
        store.save_json("routines.json", &json!({"schemaVersion":1,"routines":[]})).unwrap();
        s.routines.file = crate::routines::list(&store).unwrap();
        s.data = Some(store.clone());
        edit(&mut s, json!({"name":"First fixture routine","teammateId":"codec","steps":["Read the fixture"]}));
        let mut rt = Box::new(window(s));
        let (entered, started) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        let caller = std::thread::current().id();
        let (wake_tx, wake_rx) = mpsc::channel();
        rt.state.routines.write_job.set_waker(Arc::new(move || { let _ = wake_tx.send(()); }));
        rt.state.routines.write_gate = Some(Arc::new(move || {
            assert_ne!(caller, std::thread::current().id());
            entered.send(()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        let (read_entered, read_started) = mpsc::channel();
        let (read_release, read_held) = mpsc::channel();
        let read_held = Mutex::new(read_held);
        rt.state.routines.write_read_gate = Some(Arc::new(move || {
            assert_ne!(caller, std::thread::current().id());
            read_entered.send(()).unwrap();
            read_held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        job220_press(&mut rt, "routine-save");
        started.recv_timeout(Duration::from_secs(30)).unwrap();
        job220_settle(&mut rt);
        assert!(!element(&rt, "routine-save").focusable, "Save is off while held");
        assert!(crate::routines::list(&store).unwrap()["routines"].as_array().unwrap().is_empty());
        click(&mut rt, "routine-save");
        assert!(matches!(started.try_recv(), Err(mpsc::TryRecvError::Empty)), "a second press sent no second write");
        job220_press(&mut rt, "routine-editor-cancel");
        rt.update(|s, _| {
            edit(s, json!({"name":"Second fixture routine","teammateId":"codec","steps":["Keep this draft"]}));
            s.routines.error = "A refusal for the replacement editor.".into();
        });
        job220_settle(&mut rt);
        element(&rt, "routine-editor-name");
        assert_eq!(rt.state.routines.fields[0].text, "Second fixture routine");
        release.send(()).unwrap();
        rt.state.routines.write_gate = None;
        read_started.recv_timeout(Duration::from_secs(30)).unwrap();
        let path = store.root().join("routines.json");
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, b"broken").unwrap();
        read_release.send(()).unwrap();
        rt.state.routines.write_read_gate = None;
        // The worker's answer wakes the same mounted window without any input.
        wake_rx.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.update(|s, _| wait_for_write_test(s));
        job220_settle(&mut rt);
        element(&rt, "routine-editor-name");
        assert_eq!(rt.state.routines.fields[0].text, "Second fixture routine", "the old answer never closes or overwrites the new draft");
        assert_eq!(element(&rt, "routine-editor-error").text.as_deref(), Some("A refusal for the replacement editor."),
            "an unreadable reload of the old editor cannot overwrite the new error");
        std::fs::write(path, bytes).unwrap();
        let written = crate::routines::list(&store).unwrap();
        assert_eq!(written["routines"].as_array().unwrap().len(), 1);
        assert_eq!(written["routines"][0]["name"], "First fixture routine");
        let _ = std::fs::remove_dir_all(root);
    }

    // AutomationsScreen.tsx:398–408 and App.tsx:7125–7131.
    #[test]
    fn job220_e_confirmed_remove_keeps_the_same_row_drawn_until_its_own_reply() {
        use std::sync::{Arc, Mutex, mpsc};
        let mut s = fixture();
        let root = std::env::temp_dir().join(format!("held-routine-remove-{}", locust_core::invariants::unique_nanos()));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("routines.json", &s.routines.file).unwrap();
        s.data = Some(store.clone());
        let mut rt = Box::new(window(s));
        let (entered, started) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        let caller = std::thread::current().id();
        let (wake_tx, wake_rx) = mpsc::channel();
        rt.state.routines.write_job.set_waker(Arc::new(move || { let _ = wake_tx.send(()); }));
        rt.state.routines.write_gate = Some(Arc::new(move || {
            assert_ne!(caller, std::thread::current().id());
            entered.send(()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        job220_press(&mut rt, "routine-remove-rt_first");
        assert_eq!(element(&rt, "routine-remove-rt_first").label.as_deref(), Some(REMOVE_ARMED));
        rt.update(|s, _| {
            let (_, at) = s.routines.armed_remove.as_mut().unwrap();
            *at = at.checked_sub(REMOVE_SETTLE + Duration::from_secs(1)).unwrap();
        });
        job220_settle(&mut rt);
        job220_press(&mut rt, "routine-remove-rt_first");
        started.recv_timeout(Duration::from_secs(30)).unwrap();
        job220_settle(&mut rt);
        assert!(!element(&rt, "routine-remove-rt_first").focusable);
        element(&rt, "routine-remove-rt_second");
        assert_eq!(crate::routines::list(&store).unwrap()["routines"].as_array().unwrap().len(), 2);
        click(&mut rt, "routine-remove-rt_first");
        assert!(matches!(started.try_recv(), Err(mpsc::TryRecvError::Empty)));
        rt.update(|s, _| {
            edit(s, json!({"name":"New fixture draft","teammateId":"codec","steps":["Read the fixture"]}));
            s.routines.error = "A refusal for the new draft.".into();
        });
        job220_settle(&mut rt);
        release.send(()).unwrap();
        rt.state.routines.write_gate = None;
        // The worker's answer wakes the same mounted window without any input.
        wake_rx.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.update(|s, _| wait_for_write_test(s));
        job220_settle(&mut rt);
        assert_eq!(element(&rt, "routine-editor-error").text.as_deref(), Some("A refusal for the new draft."),
            "Remove's success cannot clear another editor's error");
        job220_press(&mut rt, "routine-editor-cancel");
        job220_settle(&mut rt);
        assert!(!rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("routine-remove-rt_first")));
        element(&rt, "routine-remove-rt_second");
        let written = crate::routines::list(&store).unwrap();
        assert_eq!(written["routines"].as_array().unwrap().len(), 1);
        assert_eq!(written["routines"][0]["routineId"], "rt_second");
        let _ = std::fs::remove_dir_all(root);
    }

    // A confirmed mutation and an unreadable follow-up list are two
    // different answers: the latter cannot clear all the visible routines.
    #[test]
    fn job220_e_routine_write_unknown_reload_keeps_the_last_drawn_shelf() {
        use std::sync::{Arc, Mutex, mpsc};
        let mut s = fixture();
        let root = std::env::temp_dir().join(format!("held-routine-reload-{}", locust_core::invariants::unique_nanos()));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("routines.json", &s.routines.file).unwrap();
        s.data = Some(store.clone());
        let mut rt = Box::new(window(s));
        let (entered, started) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        let caller = std::thread::current().id();
        let (wake_tx, wake_rx) = mpsc::channel();
        rt.state.routines.write_job.set_waker(Arc::new(move || { let _ = wake_tx.send(()); }));
        rt.state.routines.write_read_gate = Some(Arc::new(move || {
            assert_ne!(caller, std::thread::current().id());
            entered.send(()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        job220_press(&mut rt, "routine-remove-rt_first");
        assert_eq!(element(&rt, "routine-remove-rt_first").label.as_deref(), Some(REMOVE_ARMED));
        rt.update(|s, _| {
            let (_, at) = s.routines.armed_remove.as_mut().unwrap();
            *at = at.checked_sub(REMOVE_SETTLE + Duration::from_secs(1)).unwrap();
        });
        job220_settle(&mut rt);
        job220_press(&mut rt, "routine-remove-rt_first");
        started.recv_timeout(Duration::from_secs(30)).unwrap();
        job220_settle(&mut rt);
        element(&rt, "routine-remove-rt_first");
        element(&rt, "routine-remove-rt_second");
        let written = crate::routines::list(&store).unwrap();
        assert_eq!(written["routines"].as_array().unwrap().len(), 1, "the removal was acknowledged before the reload");
        std::fs::write(store.root().join("routines.json"), b"broken").unwrap();
        release.send(()).unwrap();
        rt.state.routines.write_read_gate = None;
        // The worker's answer wakes the same mounted window without any input.
        wake_rx.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.update(|s, _| wait_for_write_test(s));
        job220_settle(&mut rt);
        element(&rt, "routine-remove-rt_first");
        element(&rt, "routine-remove-rt_second");
        assert!(!rt.state.routines.error.is_empty(), "the reload could not establish a new list");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn job220_e_save_receipt_does_not_touch_the_replacement_profile() {
        use std::sync::{Arc, Mutex, mpsc};
        let mut s = fixture();
        let root = std::env::temp_dir().join(format!("held-routine-profile-{}", locust_core::invariants::unique_nanos()));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let replacement = crate::store::Store::new(root.join("other-native"), root.join("other-electron")).unwrap();
        let roster = json!({"schemaVersion":1,"teammates":[{"teammateId":"codec","name":"Codec","role":"Code & Migrations","hue":"lime","createdAt":"2026-09-05T05:00:00Z","folder":root,"route":{"runtime":"codex","model":"account-default","mode":"ask"}}]});
        store.save_json("teammates.json", &roster).unwrap();
        store.save_json("routines.json", &json!({"schemaVersion":1,"routines":[]})).unwrap();
        replacement.save_json("routines.json", &s.routines.file).unwrap();
        s.routines.file = crate::routines::list(&store).unwrap();
        s.data = Some(store.clone());
        edit(&mut s, json!({"name":"First profile routine","teammateId":"codec","steps":["Read the fixture"]}));
        let mut rt = Box::new(window(s));
        let (entered, started) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        let caller = std::thread::current().id();
        rt.state.routines.write_gate = Some(Arc::new(move || {
            assert_ne!(caller, std::thread::current().id());
            entered.send(()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        job220_press(&mut rt, "routine-save");
        started.recv_timeout(Duration::from_secs(30)).unwrap();
        job220_press(&mut rt, "routine-editor-cancel");
        rt.update(|s, _| {
            s.data = Some(replacement.clone());
            s.routines.file = crate::routines::list(&replacement).unwrap();
            edit(s, json!({"name":"Other profile draft","teammateId":"codec","steps":["Read another fixture"]}));
            s.routines.error = "The replacement profile's refusal.".into();
        });
        job220_settle(&mut rt);
        release.send(()).unwrap();
        rt.state.routines.write_gate = None;
        rt.update(|s, _| wait_for_write_test(s));
        job220_settle(&mut rt);
        assert_eq!(element(&rt, "routine-editor-error").text.as_deref(), Some("The replacement profile's refusal."));
        assert_eq!(rt.state.routines.fields[0].text, "Other profile draft");
        assert_eq!(rt.state.routines.file, crate::routines::list(&replacement).unwrap(), "no old-profile shelf lands");
        assert_eq!(crate::routines::list(&store).unwrap()["routines"][0]["name"], "First profile routine");
        let _ = std::fs::remove_dir_all(root);
    }

    // AutomationsScreen.tsx receives its routine list and finished-conversation
    // offers from the host. A delayed or unreadable update keeps the shown cards.
    #[test]
    fn job217_routine_update_keeps_the_drawn_shelf_while_the_read_is_held_and_unknown() {
        use std::sync::{Arc, Mutex, mpsc};
        let mut s = fixture();
        let root = std::env::temp_dir().join(format!("held-routine-shelf-{}", locust_core::invariants::unique_nanos()));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("routines.json", &s.routines.file).unwrap();
        s.data = Some(store.clone());
        let _ = engine(&mut s);
        let now = std::time::Instant::now();
        let runner = s.routines.engine.as_mut().unwrap();
        runner.last_tick = Some(now);
        runner.last_watch = Some(now);
        runner.last_ended = Some(now);
        s.routines.cadence = Cadence { tick: Duration::from_secs(3600), watch: Duration::from_secs(3600), ended: Duration::from_secs(3600) };
        let mut rt = Box::new(window(s));
        element(&rt, "routine-remove-rt_first");
        let (entered, started) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        let caller = std::thread::current().id();
        std::fs::write(store.root().join("routines.json"), b"broken").unwrap();
        rt.update(|s, _| {
            s.routines.shelf_gate = Some(Arc::new(move || {
                assert_ne!(caller, std::thread::current().id());
                entered.send(()).unwrap();
                held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            }));
            s.routines.engine.as_ref().unwrap().answers.lock().unwrap().push(Answer::Said(String::new()));
            poll(s);
        });
        started.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.frame(0.05);
        element(&rt, "routine-remove-rt_first");
        release.send(()).unwrap();
        rt.state.routines.shelf_gate = None;
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while rt.state.routines.shelf_job.is_pending() {
            assert!(std::time::Instant::now() < deadline, "routine snapshot did not end");
            std::thread::yield_now();
        }
        rt.update(|s, _| { poll(s); });
        rt.frame(0.05);
        element(&rt, "routine-remove-rt_first");
        assert!(!rt.state.routines.error.is_empty(), "an unknown result did not erase the card");
        // A known empty file, by contrast, really withdraws it. The offer
        // ledgers are held too, while the window still draws the old shelf.
        store.save_json("routines.json", &json!({"schemaVersion":1,"routines":[]})).unwrap();
        let (entered, started) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        rt.state.recent = vec![locust_core::engine::ConversationRow {
            id: "fixture_conversation".into(), title: "A finished fixture".into(), teammate: "codec".into(),
            started_by: "the person".into(), state: "completed".into(), updated: "2026-12-01T00:00:00Z".into(),
        }];
        rt.state.routines.read_saved = |_| None;
        rt.update(|s, _| {
            s.routines.shelf_offer_gate = Some(Arc::new(move || {
                assert_ne!(caller, std::thread::current().id());
                entered.send(()).unwrap();
                held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            }));
            s.routines.engine.as_ref().unwrap().answers.lock().unwrap().push(Answer::Said(String::new()));
            poll(s);
        });
        started.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.frame(0.05);
        element(&rt, "routine-remove-rt_first");
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while rt.state.routines.shelf_job.is_pending() {
            assert!(std::time::Instant::now() < deadline, "offer read did not end");
            std::thread::yield_now();
        }
        rt.update(|s, _| { poll(s); });
        rt.frame(0.05);
        assert!(!rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("routine-remove-rt_first")));
        assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("A finished fixture")));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn job217_a_runner_held_by_another_request_does_not_hold_the_shelf_poll() {
        use std::sync::mpsc;
        let mut s = fixture();
        let root = std::env::temp_dir().join(format!("held-routine-runner-{}", locust_core::invariants::unique_nanos()));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("routines.json", &s.routines.file).unwrap();
        s.data = Some(store);
        let now = std::time::Instant::now();
        let runner = engine(&mut s).unwrap();
        runner.last_tick = Some(now);
        runner.last_watch = Some(now);
        runner.last_ended = None;
        let held_runner = runner.runner.clone();
        s.routines.cadence = Cadence { tick: Duration::from_secs(3600), watch: Duration::from_secs(3600), ended: Duration::ZERO };
        let mut rt = Box::new(window(s));
        let (entered, started) = mpsc::channel();
        let (release, hold) = mpsc::channel();
        let lock = std::thread::spawn(move || held_runner.hold_inner_for_test(|| {
            entered.send(()).unwrap();
            // On a broken build the UI blocks until this ceiling; below we
            // require that it scheduled work while the lock was still held.
            let _ = hold.recv_timeout(Duration::from_secs(30));
        }));
        started.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.update(|s, _| { poll(s); });
        rt.frame(0.05);
        element(&rt, "routine-remove-rt_first");
        assert!(rt.state.routines.engine.as_ref().unwrap().busy.load(std::sync::atomic::Ordering::SeqCst),
            "a contended runner is unknown, not empty: check its ends on a worker");
        release.send(()).unwrap();
        lock.join().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while rt.state.routines.engine.as_ref().unwrap().busy.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(std::time::Instant::now() < deadline, "routine worker did not release");
            std::thread::yield_now();
        }
        let _ = std::fs::remove_dir_all(root);
    }

    // case: ArmedButton.tsx:42-44; AutomationsScreen.tsx:401-404 — a refresh that disables Remove withdraws its arm.
    #[test]
    fn a_review_arriving_on_refresh_withdraws_the_armed_remove() {
        let mut s = fixture();
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let scratch = Scratch(std::env::temp_dir().join(format!("locust-routine-arm-refresh-{}", std::process::id())));
        let electron = scratch.0.join("electron");
        std::fs::create_dir_all(&electron).unwrap();
        let store = crate::store::Store::new(scratch.0.join("native"), electron).unwrap();
        let mut file = s.routines.file.clone();
        file["routines"][0]["execution"] = json!({"status":"held","attemptId":"a1","step":1,"of":1});
        store.save_json("routines.json", &file).unwrap();
        s.data = Some(store);
        let mut rt = window(s);
        click(&mut rt, "routine-remove-rt_first");
        rt.frame(0.0);
        assert_eq!(element(&rt, "routine-remove-rt_first").label.as_deref(), Some(REMOVE_ARMED));

        rt.update(|s, _| reload(s));
        rt.frame(0.0);
        assert!(rt.state.routines.armed_remove.is_none(), "disabled moved from asking to waiting");
        assert_eq!(element(&rt, "routine-remove-rt_first").label.as_deref(), Some("Remove Check the release"));
        assert_eq!(rt.state.routines.file["routines"][0]["execution"]["status"], "held");
    }

    // case: shell.css:3080-3084 — a following savable row joins the hairline with a square upper corner.
    #[test]
    fn only_following_savable_rows_have_a_square_top_edge() {
        const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
        let rule = CSS.split_once(".lc-savable__row + .lc-savable__row {").unwrap().1.split_once('}').unwrap().0;
        let radius: f32 = rule.split_once("border-top-left-radius:").unwrap().1.split_once(';').unwrap().0.trim().parse().unwrap();
        let mut s = fixture();
        s.routines.file["routines"] = json!([]);
        s.routines.savable = ["first", "second"].into_iter().map(|id| SavableRow {
            row: locust_core::engine::ConversationRow {
                id: id.into(), teammate: "codec".into(), title: id.into(), started_by: "the person".into(),
                state: "completed".into(), updated: "2026-11-20T10:00:00.000Z".into(),
            },
            saved: None,
        }).collect();
        let rt = window(s);
        assert_eq!(element(&rt, "routine-savable-row-first").radius, crate::look::controls::Look::new(true).t.px("radius-control"));
        assert_eq!(element(&rt, "routine-savable-row-second").radius, radius);
    }
}

#[cfg(test)]
#[path = "routine_job104_tests.rs"]
mod job104_tests;

#[cfg(test)]
#[path = "routine_shelf_case_tests.rs"]
mod routine_shelf_case_tests;

#[cfg(test)]
#[path = "routine_dialog_parity_tests.rs"]
mod routine_dialog_parity_tests;

#[cfg(test)]
#[path = "routine_run_select_tests.rs"]
mod routine_run_select_tests;

#[cfg(test)]
mod startup_miss_tests {
    use super::*;

    fn fixture() -> (std::path::PathBuf, crate::store::Store, String) {
        let root = std::env::temp_dir().join(format!(
            "locust-startup-miss-{}",
            locust_core::native::uuid_v4().unwrap()
        ));
        let work = root.join("work");
        let electron = root.join("electron");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&electron).unwrap();
        std::fs::write(
            electron.join("routines.json"),
            json!({"schemaVersion": 1, "routines": []}).to_string(),
        )
        .unwrap();
        std::fs::write(
            electron.join("teammates.json"),
            json!({"schemaVersion": 1, "teammates": [{
                "teammateId": "codec", "name": "Codec", "hue": "blue", "role": "Custom",
                "createdAt": "2026-09-01T00:00:00.000Z",
                "folder": work.to_string_lossy(),
                "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}
            }]}).to_string(),
        )
        .unwrap();
        let store = crate::store::Store::new(root.join("native"), electron).unwrap();
        let ws = locust_core::people::workspace_id(&work);
        (root, store, ws)
    }

    #[test]
    fn startup_poll_respects_workspace_for_misses_does_not_clobber_running_and_reloads_card() {
        let (root, store, ws) = fixture();
        let three_hours_ago = (chrono::Utc::now() - chrono::Duration::hours(3))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let route = json!({"runtime": "codex", "model": "synthetic-model", "mode": "ask"});
        store
            .save_json(
                "routines.json",
                &json!({"schemaVersion": 1, "routines": [
                    {
                        "routineId": "rt_here", "name": "Here", "teammateId": "codec",
                        "route": route, "steps": ["Check."], "learnedFrom": [],
                        "createdAt": three_hours_ago, "lastRunAt": three_hours_ago, "runs": 0,
                        "workspaceId": ws, "schedule": {"kind": "every", "hours": 1}
                    },
                    {
                        "routineId": "rt_other", "name": "Elsewhere", "teammateId": "codec",
                        "route": route, "steps": ["Check."], "learnedFrom": [],
                        "createdAt": three_hours_ago, "lastRunAt": three_hours_ago, "runs": 0,
                        "workspaceId": "ws_elsewhere00000000000000000000000",
                        "schedule": {"kind": "every", "hours": 1}
                    },
                    {
                        "routineId": "rt_live", "name": "Running", "teammateId": "codec",
                        "route": route, "steps": ["Check."], "learnedFrom": [],
                        "createdAt": three_hours_ago, "runs": 0, "workspaceId": ws,
                        "execution": {
                            "attemptId": "attempt_live", "status": "running", "step": 1, "of": 1,
                            "missionId": "mission_live", "runId": "run_live", "workspaceId": ws,
                            "startedAt": three_hours_ago, "updatedAt": three_hours_ago,
                            "steps": ["Check."], "route": route
                        }
                    }
                ]}),
            )
            .unwrap();

        let mut s = State::default();
        s.data = Some(store.clone());
        s.routines.opened_at = chrono::Local::now();
        s.routines.cadence = Cadence {
            tick: Duration::ZERO,
            watch: Duration::from_secs(3600),
            ended: Duration::from_secs(3600),
        };
        open(&mut s);
        // Prevent the background tick/watch from firing on the very first poll so we can check
        // that poll itself does not synchronously clobber a running execution before reconcile.
        let now = std::time::Instant::now();
        let eng = s.routines.engine.as_mut().unwrap();
        eng.last_tick = Some(now);
        eng.last_watch = Some(now);
        s.routines.cadence.tick = Duration::from_secs(3600);
        poll(&mut s);
        let live_before_reconcile = locust_core::routines::progress::get(&store, "rt_live").unwrap().unwrap();
        assert_eq!(
            live_before_reconcile["execution"]["status"], "running",
            "startup poll must not clobber a running attempt before RoutineRunner::reconcile checks is_live"
        );

        // Now let the real startup tick run and drain updates back into s.routines.file.
        s.routines.engine.as_mut().unwrap().last_tick = None;
        s.routines.cadence.tick = Duration::ZERO;
        poll(&mut s);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while s.routines.engine.as_ref().unwrap().busy.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(std::time::Instant::now() < deadline, "timed out waiting for startup tick");
            std::thread::sleep(Duration::from_millis(10));
        }
        // Drain updates from the completed tick without triggering another tick.
        s.routines.cadence.tick = Duration::from_secs(3600);
        poll(&mut s);
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while s.routines.shelf_job.is_pending() {
            assert!(std::time::Instant::now() < deadline, "routine snapshot did not land");
            std::thread::yield_now();
        }
        land_shelf_refresh(&mut s);

        let other = locust_core::routines::progress::get(&store, "rt_other").unwrap().unwrap();
        assert!(
            other.get("missedAt").is_none(),
            "a routine belonging to another workspace must not be marked missed: {other}"
        );
        let here_in_ui = s.routines.file["routines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["routineId"] == "rt_here")
            .unwrap();
        assert!(
            here_in_ui["missedAt"].as_str().is_some_and(|t| t.ends_with('Z')),
            "the open Routines screen must reload to show the UTC missedAt recorded by startup tick: {here_in_ui}"
        );
        let _ = std::fs::remove_dir_all(root);
    }
}


#[cfg(test)]
#[path = "job249_schedule_editor_tests.rs"]
mod job249_schedule_editor_tests;
