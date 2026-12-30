use super::*;
#[derive(Default)]
pub(super) struct Panel {
    #[cfg(test)]
    pub(super) test_resume: Option<Result<(), String>>,

    pub open: bool,
    pub tabs: Vec<Tab>,
    closing_tabs: Vec<ClosingTab>,
    resume_jobs: Vec<ResumeJob>,
    command_jobs: Vec<CommandJob>,
    #[cfg(test)]
    test_resume_work: Option<std::sync::Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>>,
    #[cfg(test)]
    test_bang: Option<std::sync::Arc<dyn Fn(&str, &terminal::TerminalContext) -> Result<own_command::Running, String> + Send + Sync>>,
    #[cfg(test)]
    test_close: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,

    pub active: usize,
    /// TerminalPanel.tsx:55–71 creates once at mount; hiding the panel keeps that mount and any pending shell.
    mounted: bool,
    open_job: Option<Latest<(OpenTerminal, OpenPermit)>>,
    speech_was_open: bool,
    opening: OpenHost,
    #[cfg(test)]
    test_open: Option<std::sync::Arc<TestOpen>>,
    pub error: Option<String>,
    pub commands: Vec<Entry>,
    command_log_cap: std::cell::Cell<Option<f32>>,
    pub preview: Option<vt100::Parser>,
    colors: std::cell::Cell<terminal::TerminalColors>,
    pub catchup: Latest<Result<usize, String>>,
    /// The turn the last catch-up was asked from, and whether the window had focus at the last poll (App.tsx 0.391:
    /// asked when a conversation is shown, and again on focus; Electron has no button that asks).
    pub asked: Option<String>,
    pub was_focused: bool,
    focus_due: bool,
    catchup_from: Option<String>,
    /// How many catch-ups the window asked for on its own.
    pub asks: u32,
    pub selection: Option<(usize, usize)>,
    /// Where a drag in the screen began; a selection exists only once the drag moves (xterm's `hasSelection`).
    pub selection_from: Option<usize>,
    pub cols: usize,
    pub origin: [f32; 2],
    mouse_capture:Option<(ScreenId,u8)>,
    last_mouse:Option<(ScreenId,Vec<u8>)>,
    mouse_wheel:f32,
    /// Each open tab's shell and whether its exit was written into it, beside `tabs` (TerminalPanel.tsx `TerminalTab`).
    pub meta: Vec<TabMeta>,
    /// The shells a new tab can run (terminal-host.ts `listShells`): the login shell here, so no chooser is drawn.
    pub shells: Vec<Shell>,
    /// The same list for drawing before a first tab is asked for: on Windows finding it starts a program.
    drawn_shells: std::cell::OnceCell<Vec<Shell>>,
    /// The shell chooser under the arrow (TerminalPanel.tsx `menuOpen`).
    pub menu: bool,
    /// The screen, how far it had got, and the refusal under it when the window last took them.
    drawn: Option<(usize, (u64, u64), Option<String>)>,
}
/// The panel keeps the mounted tab and its scrollback while the child
/// is being ended on a worker. Only the process handle moves away.
pub(super) struct Tab {
    term: Option<terminal::Terminal>,
    pub folder: std::path::PathBuf,
    pub screen: std::sync::Arc<std::sync::Mutex<terminal::LiveParser>>,
    pub exit: Option<u32>,
}
impl From<terminal::Terminal> for Tab {
    fn from(term: terminal::Terminal) -> Self {
        Self { folder: term.folder.clone(), screen: term.screen.clone(), exit: term.exit, term: Some(term) }
    }
}
impl Tab {
    fn input(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.term.as_mut().map_or(Ok(()), |term| term.input(bytes))
    }
    fn key_input(&mut self, bytes: &[u8], echo: &str) -> Result<(), String> {
        self.term.as_mut().map_or(Ok(()), |term| term.key_input(bytes, echo))
    }
    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), String> {
        self.term.as_mut().map_or(Ok(()), |term| term.resize(cols, rows))
    }
    fn poll(&mut self) -> Result<(), String> {
        if let Some(term) = self.term.as_mut() { term.poll()?; self.exit = term.exit; }
        Ok(())
    }
    fn watch(&self, wake: Option<&rune::Waker>, shown: bool) {
        let Some(term) = &self.term else { return };
        if let Some(wake) = wake { term.wake_with(wake.clone()); }
        term.watch(shown);
    }
}
type ScreenId = std::sync::Arc<std::sync::Mutex<terminal::LiveParser>>;
struct ClosingTab { screen: ScreenId, job: Latest<()> }
struct ResumeJob { mission: String, offer: Option<TerminalOffer>, job: Latest<Result<(), String>> }
struct CommandJob {
    index: usize,
    stopping: std::sync::Arc<std::sync::atomic::AtomicBool>,
    job: Latest<(Result<own_command::Running, String>, OpenPermit)>,
}

type OpenTerminal = Result<(terminal::Terminal, String), String>;
#[cfg(test)]
type TestOpen = dyn Fn(&terminal::TerminalContext, &Shell) -> Result<terminal::Terminal, String> + Send + Sync;

// A host request counts before folder resolution. The panel also intentionally
// keeps its + disabled for the duration of a request (TerminalPanel.tsx:41–54).
#[derive(Clone, Default)]
struct OpenHost(std::sync::Arc<OpenLifecycle>);
#[derive(Default)]
struct OpenLifecycle {
    opening: std::sync::Mutex<Opening>,
    settled: std::sync::Condvar,
}

#[derive(Default)]
struct Opening {
    pending: usize,
    spawning: usize,
    closing: bool,
}
struct OpenPermit(OpenHost, bool);

impl OpenHost {
    fn reserve(&self, mounted: usize) -> Result<OpenPermit, &'static str> {
        let mut opening = crate::invariants::lock(&self.0.opening);
        if opening.closing {
            return Err("Locust is closing. No terminal was started.");
        }
        if mounted.saturating_add(opening.spawning) >= MOST_TABS {
            return Err("Close a terminal tab before opening another.");
        }
        opening.pending += 1;
        opening.spawning += 1;
        Ok(OpenPermit(self.clone(), true))
    }

    fn track(&self) -> Result<OpenPermit, &'static str> {
        let mut opening = crate::invariants::lock(&self.0.opening);
        if opening.closing { return Err("Locust is closing. No terminal was started."); }
        opening.pending += 1;
        Ok(OpenPermit(self.clone(), false))
    }
    fn close(&self) {
        crate::invariants::lock(&self.0.opening).closing = true;
    }

    fn closing(&self) -> bool {
        crate::invariants::lock(&self.0.opening).closing
    }

    fn wait_for_close(&self) {
        drop(self.0.settled.wait_while(crate::invariants::lock(&self.0.opening), |held| held.pending != 0)
            .unwrap_or_else(|stale| stale.into_inner()));
    }
}

impl Drop for OpenPermit {
    fn drop(&mut self) {
        let mut opening = crate::invariants::lock(&self.0.0.opening);
        opening.pending -= 1;
        if self.1 { opening.spawning -= 1; }
        self.0.0.settled.notify_all();
    }
}

impl OpenPermit {
    fn spawn(&self, spawn: impl FnOnce() -> OpenTerminal) -> OpenTerminal {
        if self.0.closing() {
            return Err("Locust is closing. No terminal was started.".into());
        }
        let opened = spawn()?;
        if self.0.closing() {
            // Drop ends/reaps the late PTY before the permit reports it has settled.
            drop(opened);
            return Err("Locust is closing. The terminal was ended.".into());
        }
        Ok(opened)
    }
}

const OPEN_FAILED: &str = "The terminal could not be opened. Your conversations are unchanged.";
const COPY_FAILED: &str = "That selection could not be copied. Your terminal is unchanged.";

/// A shell a tab can run: terminal-host.ts's `{ id, name, file, args }`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shell {
    pub id: String,
    pub name: String,
    pub file: std::path::PathBuf,
    pub args: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct TabMeta {
    pub shell: String,
    pub exit_written: bool,
}
pub(super) struct Entry {
    key: String,
    command: String,
    running: Option<own_command::Running>,
    result: Option<own_command::ResultRow>,
    carried: bool,
}
fn key(s: &State) -> String {
    conversation_draft_key(s).unwrap_or_default()
}
// Only the creation record is needed. A shell's folder does not depend on reading the rest of the turn.
fn recorded_workspace(id: &str) -> Option<String> {
    use std::io::{BufRead, Read};
    let file = std::fs::File::open(native::find_ledger(id)?).ok()?;
    let mut line = String::new();
    std::io::BufReader::new(file.take(1024 * 1024)).read_line(&mut line).ok()?;
    let row: serde_json::Value = serde_json::from_str(&line).ok()?;
    (row["recordType"] == "mission.created" && row["metadata"]["missionId"] == id)
        .then(|| row["metadata"]["workspaceId"].as_str().map(str::to_owned))
        .flatten()
}

fn terminal_context(s: &State) -> terminal::TerminalContext {
    let selection = selected_conversation(s);
    terminal::TerminalContext {
        mission_id: s.ledger.as_ref().map(|pane| pane.snapshot.tip.as_str()).filter(|tip| !tip.is_empty())
            .or_else(|| selection.and_then(|(_, conversation)| conversation.conversation_id.as_deref()))
            .map(str::to_owned),
        teammate_id: selection.map(|(teammate, _)| teammate.id.clone()),
    }
}

#[cfg(test)]
fn folder(s: &State) -> Option<std::path::PathBuf> {
    resolve_folder(s.data.clone(), &terminal_context(s))
}

fn resolve_folder(store: Option<locust_core::store::Store>, context: &terminal::TerminalContext) -> Option<std::path::PathBuf> {
    use locust_core::{folders, people, worktrees};
    let store = store.or_else(native::store)?;
    // Resolve the selected turn through the receipt, folder registry and roster. The window's current
    // project is only the starting point before a message; opening a shell never makes a worktree.
    let result = terminal::terminal_folder(context, &terminal::TerminalFolderFacts {
        current: &|| native::open_folder().map(|path| path.to_string_lossy().into_owned()),
        mission: &recorded_workspace,
        folder_of: &|id| folders::path_of(&store, id).ok().flatten(),
        owner_of: &|id| people::owner_of(&store, id),
        teammates: &|| {
            people::team(&store).ok().and_then(|team| {
                Some(team["teammates"].as_array()?.iter().filter_map(|row| Some(terminal::TerminalTeammate {
                    teammate_id: row["teammateId"].as_str()?.to_owned(),
                    folder: row["folder"].as_str().map(str::to_owned),
                    worktree: row["worktree"] == true,
                })).collect())
            }).unwrap_or_default()
        },
        trees: &|root| {
            let Some(root) = existing_folder(root) else { return vec![]; };
            worktrees::run_git(&["worktree", "list", "--porcelain"], &root, Duration::from_secs(2)).ok()
                .map(|out| worktrees::parse_worktree_list(&out, &root, worktrees::WORKTREE_DIR)
                    .into_iter().map(|tree| (tree.teammate_id, tree.path)).collect())
                .unwrap_or_default()
        },
    })?;
    existing_folder(&result)
}

fn existing_folder(path: &str) -> Option<std::path::PathBuf> {
    let path = std::path::Path::new(path);
    if !path.is_absolute() {
        return None;
    }
    let path = path.canonicalize().ok()?;
    (path.is_dir() && !path.ancestors().any(|p| p.join("resources/app.asar").is_file())).then_some(path)
}
/// terminal-host.ts `terminalShells`: the shells available on this computer, in Electron's order.
pub(super) fn login_shells() -> Vec<Shell> {
    #[cfg(test)]
    SHELL_LISTS.with(|n| n.set(n.get() + 1));
    terminal::terminal_shells()
        .into_iter()
        .map(|one| Shell { id: one.id, name: one.name, file: one.file, args: one.args })
        .collect()
}
#[cfg(test)]
thread_local! {
    /// How often this thread asked the computer for its shells.
    static SHELL_LISTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
/// The shells for a drawing: never asked of the computer more than once.
fn shells_to_draw(s: &State) -> &[Shell] {
    if s.terminal.shells.is_empty() { s.terminal.drawn_shells.get_or_init(login_shells) } else { &s.terminal.shells }
}
/// New terminal is off at eight tabs or while a creation is outstanding (TerminalPanel.tsx:41–54,76–81).
pub(super) const MOST_TABS: usize = 8;
fn add(s: &mut State) {
    add_shell(s, None);
}

/// TerminalPanel.tsx:41–54 captures the conversation at the press; the host resolves its folder off the frame.
fn add_shell(s: &mut State, id: Option<&str>) {
    s.terminal.menu = false;
    if s.terminal.open_job.is_some() {
        return;
    }
    if let Some(why) = locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "terminal") {
        s.terminal.error = Some(why);
        return;
    }
    if s.terminal.shells.is_empty() {
        // What the panel drew already asked for, unless that found none.
        s.terminal.shells = s.terminal.drawn_shells.get().filter(|known| !known.is_empty()).cloned().unwrap_or_else(login_shells);
    }
    let shell = match id {
        Some(id) => s.terminal.shells.iter().find(|one| one.id == id),
        None => s.terminal.shells.first(),
    };
    let Some(shell) = shell.cloned() else {
        s.terminal.error = Some("That shell is unavailable. Your terminals are unchanged.".into());
        return;
    };
    let permit = match s.terminal.opening.reserve(s.terminal.tabs.len()) {
        Ok(permit) => permit,
        Err(why) => {
            s.terminal.error = Some(why.into());
            return;
        }
    };
    s.terminal.error = None;
    let context = terminal_context(s);
    let store = s.data.clone();
    let colors=s.terminal.colors.get();
    #[cfg(test)]
    let test_open = s.terminal.test_open.clone();
    let job = s.review_job.sibling();
    job.request((store, context, shell, permit), move |(store, context, shell, permit)| {
        let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            if let Some(open) = test_open {
                return permit.spawn(|| open(&context, &shell).map(|term| (term, shell.name)));
            }
            let args: Vec<&str> = shell.args.iter().map(String::as_str).collect();
            let path = resolve_folder(store, &context)
                .ok_or_else(|| "Choose a project folder first. Your terminals are unchanged.".to_owned())?;
            permit.spawn(|| terminal::Terminal::open_with_colors(&path, &shell.file, &args, colors)
                .map(|term| (term, shell.name)))
        })).unwrap_or_else(|_| Err(OPEN_FAILED.into()));
        (answer, permit)
    });
    s.terminal.open_job = Some(job);
}

fn poll_open(s: &mut State) -> bool {
    let Some((answer, _permit)) = s.terminal.open_job.as_ref().and_then(Latest::take) else {
        return false;
    };
    s.terminal.open_job = None;
    match answer {
        Ok((term, shell)) => {
            term.set_colors(s.terminal.colors.get());
            s.terminal.meta.resize_with(s.terminal.tabs.len(), TabMeta::default);
            clear_active_announcement(s);
            s.terminal.tabs.push(term.into());
            s.terminal.meta.push(TabMeta { shell, exit_written: false });
            s.terminal.active = s.terminal.tabs.len() - 1;
            s.terminal.selection = None;
        }
        Err(why) => s.terminal.error = Some(why),
    }
    true
}
/// The shell a tab runs, as its label and close button name it; a tab opened before its shell was recorded says the
/// login shell's name.
fn tab_shell(s: &State, i: usize) -> String {
    s.terminal.meta.get(i).map(|m| m.shell.clone()).filter(|n| !n.is_empty())
        .unwrap_or_else(|| shells_to_draw(s).first().map(|shell| shell.name.clone()).unwrap_or_default())
}
/// TerminalPanel.tsx's close: the tab goes and, if it was the open one, the last tab left opens (`next.at(-1)`); a tab
/// before the open one closing leaves the same tab open.
pub(super) fn close_tab(s: &mut State, i: usize) {
    let Ok(permit) = s.terminal.opening.track() else { return };
    let Some(tab) = s.terminal.tabs.get_mut(i) else { return };
    let Some(term) = tab.term.take() else { return };
    let screen = tab.screen.clone();
    let job = s.review_job.sibling();
    #[cfg(test)]
    let hold = s.terminal.test_close.clone();
    job.request((term, permit), move |(term, _permit)| {
        #[cfg(test)]
        if let Some(hold) = hold { hold(); }
        drop(term);
    });
    s.terminal.closing_tabs.push(ClosingTab { screen, job });
}

fn poll_close_tabs(s: &mut State) -> bool {
    let mut changed = false;
    let mut at = 0;
    while at < s.terminal.closing_tabs.len() {
        if s.terminal.closing_tabs[at].job.take().is_none() { at += 1; continue; }
        let closed = s.terminal.closing_tabs.swap_remove(at);
        if let Some(i) = s.terminal.tabs.iter().position(|tab| std::sync::Arc::ptr_eq(&tab.screen, &closed.screen)) {
            finish_close_tab(s, i);
        }
        changed = true;
    }
    changed
}

#[cfg(test)]
fn wait_closed(s: &mut State) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !s.terminal.closing_tabs.is_empty() {
        assert!(std::time::Instant::now() < deadline, "the shell did not close");
        poll_close_tabs(s);
        std::thread::yield_now();
    }
}
fn finish_close_tab(s: &mut State, i: usize) {
    s.terminal.tabs.remove(i);
    if i < s.terminal.meta.len() { s.terminal.meta.remove(i); }
    let left = s.terminal.tabs.len();
    if i == s.terminal.active {
        s.terminal.active = left.saturating_sub(1);
        s.terminal.selection = None;
    } else if i < s.terminal.active { s.terminal.active -= 1; }
}
/// App.tsx:3030,9379–9380,10383 at 3f8b2e0b2: the title-bar gate is the
/// run held for the shown key, including a settled run reopened in the thread.
/// A first send owns the slot before its ledger lands. Saved turns on the
/// selected teammate alone are history, not an entry for the shown key.
pub(super) fn has_shown_run(s: &State) -> bool {
    s.ledger.is_some() || selected_conversation(s).is_some_and(|(teammate, conversation)| {
        s.flight.as_ref().is_some_and(|flight| {
            flight.teammate_id == teammate.id && flight.conversation_id == conversation.conversation_id
        })
    })
}

/// TerminalToggle.tsx: the terminal glyph in the toolbar, as `.lc-headicon` (shell.css:15856-15889 at 3f8b2e0b2) draws
/// it: 30 square with a 15 glyph (TerminalToggle.tsx:16) and the control radius (tokens.css:583), transparent in muted
/// ink; under the pointer the hover surface and primary ink; open, the strong hover surface and primary ink; refused,
/// at 40% and not pressable; on keyboard focus a 2-point ring in the strong border, 1 out.
pub(super) fn toggle(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let refusal = locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "terminal");
    let open = s.terminal.open && refusal.is_none();
    let label = match refusal {
        None => "Terminal".to_owned(),
        Some(_) => "Terminal, set by your organization".to_owned(),
    };
    let help = refusal.clone().unwrap_or_else(|| "Terminal (Ctrl+`)".into());
    // M1, M2 and M3: the header icons' one look, fade and press (look::controls::head_glyph).
    let e = crate::look::controls::head_glyph(&l, &crate::look::icons::TERMINAL, label, help, open, refusal.is_some())
        .key("terminal-toggle")
        // `aria-keyshortcuts="Control+`"` (TerminalToggle.tsx:12).
        .shortcut_hint("Control+`")
        .checked(open);
    if refusal.is_some() { e } else { e.on_press(toggle_open) }
}
/// The toggle's press, and Ctrl+` from anywhere in the window (App.tsx `toggleTerminal`): nothing while the
/// organization has turned the terminal off.
pub(super) fn toggle_open(s: &mut State) {
    if locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "terminal").is_some() {
        return;
    }
    s.terminal.open = !s.terminal.open;
    s.terminal.menu = false;
    close_competing_panes(s);
    if s.terminal.open && !s.terminal.mounted {
        s.terminal.mounted = true;
        if s.terminal.tabs.is_empty() {
            add(s);
        }
    }
}
/// App.tsx:2093–2111 clears the competing panes and returns to the workroom on either toggle.
/// App.tsx:9939–9944,10024–10033 keeps the active comparison or Home in that workroom.
pub(super) fn close_competing_panes(s: &mut State) {
    crate::invariants::lock(&s.browser.host).open = false;
    if !shown_in_workroom(s.page) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
    crate::changes_panel::close(s);
    s.inspector_open = false;
    crate::review_changes::leave(s);
    s.beside = None;
    crate::reply_actions::cancel_file_open(s);
    s.file_view = None;
    crate::reply_actions::release_document(s);
    s.file_view_folder = None;
    s.file_view_draft = None;
    s.file_view_history = Default::default();
    crate::side_chat::hide(s);
    s.cloud.open = false;
    s.background_runs.open = false;
}
/// App.tsx:9939–9944,11250–11252: Home and a comparison are also part of the workroom.
pub(super) fn shown_in_workroom(page: crate::pages::Page) -> bool {
    matches!(page, crate::pages::Page::Conversation | crate::pages::Page::Compare | crate::pages::Page::Home)
}
/// terminalKeys.ts `isTerminalToggle`: Ctrl and the backquote key (` or, shifted, ~) on every platform; never with Alt,
/// or with Command or the Windows key.
pub(super) fn is_toggle_key(event: &KeyEvent) -> bool {
    let backquote = match &event.key {
        Key::Command(c) => matches!(c, '`' | '~'),
        Key::Text(t) => t == "`" || t == "~",
        _ => false,
    };
    backquote && event.mods.ctrl && !event.mods.alt && !event.mods.logo
}
pub(super) fn run_command(s: &mut State) {
    let command = own_command::bang(&s.draft.text)
        .unwrap_or_default()
        .to_owned();
    let Ok(permit) = s.terminal.opening.track() else { return };
    let index = s.terminal.commands.len();
    let origin = key(s);
    let store = s.data.clone();
    let context = terminal_context(s);
    let stopping = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopped = stopping.clone();
    let job = s.review_job.sibling();
    #[cfg(test)]
    let stand_in = s.terminal.test_bang.clone();
    job.request((command.clone(), store, context, permit), move |(command, store, context, permit)| {
        let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if permit.0.closing() { return Err("Locust is closing. Nothing was run.".into()); }
            #[cfg(test)]
            let result = if let Some(run) = stand_in { run(&command, &context) } else { start_bang(&command, store, &context, &stopped) };
            #[cfg(not(test))]
            let result = start_bang(&command, store, &context, &stopped);
            let mut r = result?;
            if permit.0.closing() { drop(r); return Err("Locust is closing. The command was ended.".into()); }
            if stopped.load(std::sync::atomic::Ordering::Acquire) { r.stop(); }
            Ok(r)
        })).unwrap_or_else(|_| Err("That command could not be started. Nothing was run.".into()));
        (answer, permit)
    });
    s.terminal.commands.push(Entry { key: origin, command, running: None, result: None, carried: false });
    s.terminal.command_jobs.push(CommandJob { index, stopping, job });
    s.draft.clear();
}

fn start_bang(command: &str, store: Option<locust_core::store::Store>, context: &terminal::TerminalContext, stopped: &std::sync::atomic::AtomicBool) -> Result<own_command::Running, String> {
    let folder = resolve_folder(store, context);
    own_command::validate(command, folder.as_deref())?;
    let folder = folder.as_deref().ok_or_else(|| "Choose a folder first. Nothing was run.".to_owned())?;
    if stopped.load(std::sync::atomic::Ordering::Acquire) { return Err("That command could not be started. Nothing was run.".into()); }
    own_command::Running::start(command, folder)
}

fn stop_command(s: &mut State, index: usize) {
    use std::sync::atomic::Ordering;
    if let Some(held) = s.terminal.command_jobs.iter().find(|worked| worked.index == index) {
        held.stopping.store(true, Ordering::Release);
        return;
    }
    let Ok(permit) = s.terminal.opening.track() else { return };
    let Some(running) = s.terminal.commands.get_mut(index).and_then(|e| e.running.take()) else { return };
    let job = s.review_job.sibling();
    job.request((running, permit), |(mut running, permit)| {
        let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| { running.stop(); running }))
            .map_err(|_| "That command could not be stopped.".into());
        (answer, permit)
    });
    s.terminal.command_jobs.push(CommandJob { index, stopping: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)), job });
}

fn poll_command_jobs(s: &mut State) -> bool {
    let mut changed = false;
    let mut at = 0;
    while at < s.terminal.command_jobs.len() {
        let Some((answer, _permit)) = s.terminal.command_jobs[at].job.take() else { at += 1; continue; };
        let held = s.terminal.command_jobs.swap_remove(at);
        match answer {
            Ok(running) => {
                let needs_stop = held.stopping.load(std::sync::atomic::Ordering::Acquire) && !running.stopped;
                s.terminal.commands[held.index].running = Some(running);
                if needs_stop { stop_command(s, held.index); }
            }
            Err(why) => {
                let stopped = held.stopping.load(std::sync::atomic::Ordering::Acquire);
                s.terminal.commands[held.index].result = Some(own_command::ResultRow {
                    output: if stopped { String::new() } else { why }, omitted: None,
                    exit: if stopped { None } else { Some(1) }, stopped, elapsed: 0,
                });
            }
        }
        changed = true;
    }
    changed
}
/// A recovery redraw keeps the same owned terminal host and outstanding receipts.
pub(super) fn keep_workers(old: &mut Panel, fresh: &mut Panel) {
    fresh.tabs = std::mem::take(&mut old.tabs);
    fresh.commands = std::mem::take(&mut old.commands);
    fresh.meta = std::mem::take(&mut old.meta);
    fresh.active = old.active;
    fresh.open_job = old.open_job.take();
    fresh.opening = std::mem::take(&mut old.opening);
    fresh.closing_tabs = std::mem::take(&mut old.closing_tabs);
    fresh.resume_jobs = std::mem::take(&mut old.resume_jobs);
    fresh.command_jobs = std::mem::take(&mut old.command_jobs);
    fresh.mounted = old.mounted;
}

/// End every tab and bang command (Electron `createTerminalHost(...).dispose`).
pub(super) fn dispose(s: &mut State) {
    s.terminal.opening.close();
    for entry in &mut s.terminal.commands {
        if let Some(running) = &mut entry.running {
            running.stop();
        }
    }
    s.terminal.commands.clear();
    s.terminal.command_jobs.clear();
    s.terminal.closing_tabs.clear();
    s.terminal.resume_jobs.clear();
    // Clear any queued/landed result before waiting; a spawn already on a worker
    // still holds its permit until its PTY has been ended on that worker.
    s.terminal.open_job = None;
    s.terminal.tabs.clear();
    s.terminal.opening.wait_for_close();
    s.terminal.mounted = false;
    s.terminal.open = false;
    s.terminal.error = None;
    s.terminal.selection = None;
    s.terminal.preview = None;
}

/// The settled conversation on screen whose terminal can be read back (App.tsx `catchUpId`): its newest turn, on
/// Claude Code or Codex, not running.
pub(super) fn catch_up_id(s: &State) -> Option<String> {
    let pane = s.ledger.as_ref()?;
    let latest = pane.snapshot.turn_metas.last()?;
    (!turn_running(s) && matches!(latest.runtime.as_str(), "claude" | "codex") && !pane.snapshot.tip.is_empty())
        .then(|| pane.snapshot.tip.clone())
}

/// WHAT HAPPENED IN THE TERMINAL COMES BACK (App.tsx 0.391): what the person did in the terminal is asked for when the
/// conversation is shown, and again whenever the window comes back into focus on it, so the promise the terminal
/// offer makes ("What you do there comes back into this conversation") is kept without a press.
fn ask_terminal_back(s: &mut State, can_ask: bool) {
    let focus_back = s.window_focused && !s.terminal.was_focused;
    s.terminal.was_focused = s.window_focused;
    let Some(id) = catch_up_id(s) else {
        s.terminal.focus_due = false;
        return;
    };
    s.terminal.focus_due |= focus_back;
    if can_ask && (s.terminal.asked.as_deref() != Some(id.as_str()) || s.terminal.focus_due) {
        s.terminal.focus_due = false;
        s.terminal.asked = Some(id.clone());
        s.terminal.catchup_from = s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.clone());
        s.terminal.asks += 1;
        s.terminal.catchup.request(id, |id| runtime_terminal::catch_up(&id));
    }
}

pub(super) fn poll_workers(s: &mut State) -> bool {
    poll_open(s) | poll_close_tabs(s) | poll_command_jobs(s)
}
/// Losing the active screen clears only its live region; expected typed
/// echo is independent of focus, and other tabs keep their own output.
pub(super) fn clear_active_announcement(s: &State) {
    if let Some(t) = s.terminal.tabs.get(s.terminal.active) {
        crate::invariants::lock(&t.screen).clear_announcement();
    }
}
pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = poll_workers(s);
    let shown = s.terminal.open && shown_in_workroom(page_shown(s));
    for (i, t) in s.terminal.tabs.iter().enumerate() {
        t.watch(s.send_waker.as_ref(), shown && i == s.terminal.active);
    }
    if !s.terminal.open && s.terminal.speech_was_open {
        clear_active_announcement(s);
    }
    s.terminal.speech_was_open = s.terminal.open;
    // Take a landed answer before sending another request. Latest would otherwise drop it.
    let can_ask = !s.terminal.catchup.is_pending();
    if can_ask && let Some(result) = s.terminal.catchup.take() {
        let from = s.terminal.catchup_from.take();
        let pane = s.ledger.as_mut().filter(|pane| from.is_some() && from == pane.conversation.conversation_id);
        // As App.tsx's catch-up: nothing said for none or a failed read, and only into the conversation it was asked
        // from, still on screen.
        if let (Ok(n @ 1..), Some(pane)) = (result, pane) {
            // The settled conversation normally stops reading its ledger. Read it again, so the imported turns show.
            pane.due = 0.;
            s.composer_note = Some(format!("Brought back {n} terminal turns."));
        }
        changed = true;
    }
    ask_terminal_back(s, can_ask);
    s.terminal.meta.resize_with(s.terminal.tabs.len(), TabMeta::default);
    for (t, meta) in s.terminal.tabs.iter_mut().zip(&mut s.terminal.meta) {
        if let Err(e) = t.poll() {
            s.terminal.error = Some(e);
        }
        // TerminalPanel.tsx:146: the shell's end is written into its own scrollback, once.
        if let Some(code) = t.exit
            && !meta.exit_written
        {
            crate::invariants::lock(&t.screen).process(exit_line(code).as_bytes());
            meta.exit_written = true;
            changed = true;
        }
    }
    if s.terminal.open && let Some(t) = s.terminal.tabs.get(s.terminal.active) {
        crate::invariants::lock(&t.screen).publish_announcement();
    }
    for e in &mut s.terminal.commands {
        if let Some(r) = &mut e.running {
            if let Some(wake) = &s.send_waker { r.wake_with(wake.clone()); }
            match r.poll() {
                Ok(Some(result)) => {
                    e.result = Some(result);
                    e.running = None;
                    changed = true;
                }
                Err(message) => s.terminal.error = Some(message),
                _ => {}
            }
        }
    }
    // Drawn again only for something new: this said "changed" at every look while the terminal was open, and each one
    // built the whole window, a piece of text for every cell of the screen included.
    let now = shown.then(|| {
        let screen = s.terminal.tabs.get(s.terminal.active).map(|t| {
            (std::sync::Arc::as_ptr(&t.screen) as usize, crate::invariants::lock(&t.screen).changes())
        });
        let (screen, at) = screen.unwrap_or_default();
        (screen, at, s.terminal.error.clone())
    });
    if now.is_some() && now != s.terminal.drawn { changed = true; }
    s.terminal.drawn = now;
    changed
}
const ENDING_LOOK: Duration = Duration::from_millis(100);
/// A shell or a command whose output has ended is looked at again until it is seen to end: that comes a moment later, and
/// nothing announces it.
pub(super) fn wake_for_endings(s: &State, tx: &mut Tx) {
    let ending = s.terminal.tabs.iter().any(|t| t.term.as_ref().is_some_and(terminal::Terminal::ending))
        || s.terminal.commands.iter().any(|e| e.running.as_ref().is_some_and(own_command::Running::ending));
    if ending { tx.wake_after(ENDING_LOOK); }
}
/// Electron keeps these entries locally and carries finished output with the next message once.
fn carrying(s: &State) -> Vec<(usize,String)> {
    let key = key(s);
    let mut blocks = vec![];
    for (i,e) in s.terminal.commands.iter().enumerate() {
        if e.key != key || e.carried {
            continue;
        }
        if let Some(r) = &e.result {
            let how = if r.stopped {
                "stopped before it finished".into()
            } else {
                r.exit
                    .map(|c| format!("exit {c}"))
                    .unwrap_or_else(|| "ended".into())
            };
            blocks.push((i,format!(
                "The person's command and its output ({how}):\n!{}\n{}{}",
                e.command,
                if r.output.is_empty() {
                    "(no output)"
                } else {
                    &r.output
                },
                r.omitted
                    .as_ref()
                    .map(|n| format!("\n{n}"))
                    .unwrap_or_default()
            )));
        }
    }
    blocks
}
fn with_carry(prompt:String, blocks:Vec<(usize,String)>)->String {
    if blocks.is_empty(){prompt}else{
        format!("{}\n\n{prompt}",blocks.into_iter().map(|(_,text)|text).collect::<Vec<_>>().join("\n\n"))
    }
}
pub(super) fn preview_carry(s:&State,prompt:String)->String {with_carry(prompt,carrying(s))}
pub(super) fn carry(s:&mut State,prompt:String)->String {
    let blocks=carrying(s);
    for (index,_) in &blocks {s.terminal.commands[*index].carried=true;}
    with_carry(prompt,blocks)
}
/// Keep every command's output from the message about to go, which is not the person's own next one. They stay in their
/// places: a running command is found by its position.
pub(super) fn hold_carried(s: &mut State) -> Vec<bool> {
    s.terminal.commands.iter_mut().map(|entry| std::mem::replace(&mut entry.carried, true)).collect()
}
pub(super) fn release_carried(s: &mut State, held: Vec<bool>) {
    for (entry, carried) in s.terminal.commands.iter_mut().zip(held) { entry.carried = carried; }
}
/// .lc-commandlog uses the regular width token even in Electron's compact shell.
pub(super) fn read_command_cap(s: &State, cx: &mut Cx<State>) {
    if !s.terminal.commands.is_empty() || s.own_commands.ask.is_some() {
        s.terminal.command_log_cap.set(cx.layout_with("app-body", |r| (r[2] * 0.68).clamp(760.0, 840.0)));
    }
}

pub(super) fn commands(s: &State, p: &Palette) -> El {
    commands_with_cap(s,p,None)
}
pub(super) fn commands_with_cap(s: &State,p: &Palette,cap:Option<f32>)->El {
    let l = crate::look::controls::Look::of(p);
    let mut out = col()
        .key("command-log")
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        // CommandEntry uses the same bubble/column edge as the person's message
        // (OwnCommand.tsx:47–48); this log already sits in the measured column.
        .gap(l.t.px("space-4"));
    if own_command::bang(&s.draft.text).is_some() {
        out = out.child(
            text(own_command::MODE_NOTE)
                .font(type_::LABEL)
                // OwnCommand.tsx:5–10; shell.css:24853–24859.
                .color(l.c("text-muted"))
                .w_full()
                .wrap()
                .role("status"),
        );
    }
    // A folder's command asks before its `!` lines run (CommandAsk, above the box as Electron draws it).
    if let Some(card) = crate::own_commands_ui::ask_card(s, p) {
        out = out.child(card);
    }
    let space = l.t.px("space-2");
    let card_radius = l.t.px("radius-card");
    let mono = l.ty.mono.lh(l.ty.mono.size * type_::LEADING);
    let said = locust_core::workspace_settings::ask_sizes(&s.settings_panel.settings.reply_size).said;
    let conversation = key(s);
    let entries = s.terminal.commands.iter().enumerate().filter(|(_, e)| e.key == conversation && !e.carried);
    if entries.clone().next().is_some() {
        out = out.pb(l.t.px("space-3"));
    }
    for (i, e) in entries {
        // OwnCommand.tsx: the person's entry takes at most 78% and its bubble takes all that remains.
        let mut entry = col().key(format!("command-entry-{i}")).items_end().shrink().gap(space).child(
            col().key(format!("command-bubble-{i}")).px(l.t.px("space-6")).py(l.t.px("space-5"))
                .radius(card_radius).fill(l.c("bg-bubble-user"))
                .child(text(format!("!{}", e.command)).font(type_::said(said)).color(l.c("text-primary"))
                    .shrink().wrap_anywhere().selectable(true)),
        );
        let mut bar = row().key(format!("command-bar-{i}")).center_y().gap(l.t.px("space-3"));
        let status = if let Some(r) = &e.result {
            if !r.output.is_empty() {
                entry = entry.child(
                    col().key(format!("command-output-{i}")).max_h(240.0).shrink()
                        .padding(l.t.px("space-4") + 1.0).radius(card_radius).fill(l.c("bg-raised"))
                        .border(1.0, l.c("border-card")).scroll_xy()
                        .child(text(r.output.clone()).font(mono).color(l.c("text-primary")).wrap().selectable(true)),
                );
            }
            if let Some(n) = &r.omitted {
                entry = entry.child(text(n.clone()).key(format!("command-omitted-{i}"))
                    .font(type_::COMMAND_NOTE).color(l.c("text-muted")).wrap());
            }
            if r.stopped { "Stopped".into() }
            else { r.exit.map(|c| format!("Exit {c}")).unwrap_or_else(|| "Ended".into()) }
        } else {
            "Running".into()
        };
        bar = bar.child(text(status).key(format!("command-status-{i}")).font(mono).color(l.c("text-muted")));
        if e.result.is_none() {
            bar = bar.child(
                crate::look::controls::button(&l, "Stop", crate::look::controls::Tone::Neutral, false)
                    .key(format!("command-stop-{i}")).label("Stop this command")
                    .on_press(move |s: &mut State| stop_command(s, i)),
            );
        }
        let entry = entry.child(bar);
        out = out.child(row().w_full().justify_end()
            .child(row().key(format!("command-width-{i}")).w_frac(0.78).justify_end().child(entry)));
    }
    // The log already scrolls. At an enlarged, short logical viewport,
    // bound that scroll seat rather than push the composer beneath the window.
    let out=out.max_w(s.terminal.command_log_cap.get().unwrap_or(840.0));
    let mut lane=row().w_full().justify_center();
    if let Some(cap)=cap {
        lane=lane.min_h(0.0).max_h(cap).child(out.max_h(cap));
    } else {
        lane=lane.child(out);
    }
    lane
}
/// The words the end of a shell writes into its tab (TerminalPanel.tsx:146).
pub(super) fn exit_line(code: u32) -> String {
    format!("\r\n[Shell exited: {code}]\r\n")
}
/// TerminalPanel.tsx `colors()` (TerminalPanel.tsx:12-20): xterm's theme from the window's tokens. The sixteen base
/// colours are black = `--lc-bg-app`, red, green, yellow = amber, blue, magenta = violet, cyan = blue, white =
/// `--lc-text-secondary`, and the bright eight the same accents, with bright black = `--lc-text-muted` and bright
/// white = `--lc-text-primary`.
// Use exactly the foreground, ground, and cursor applied by grid below
// (TerminalPanel.tsx:12–20,115,160), including a changed System appearance.
// A tiny color receipt, not a screen/parser lock; hidden tabs follow too.
pub(super) fn observe_theme(s:&State,p:&Palette) {
    let l=crate::look::controls::Look::of(p);
    let rgb=|color:Color| [color.r,color.g,color.b].map(|v|(rune::color::srgb_encode(v).clamp(0.,1.)*255.).round() as u8);
    let foreground=rgb(l.c("text-primary"));
    let colors=terminal::TerminalColors{foreground,background:rgb(l.c("bg-chrome")),cursor:foreground};
    if s.terminal.colors.replace(colors)!=colors {
        for tab in &s.terminal.tabs {if let Some(term)=&tab.term{term.set_colors(colors);}}
    }
}

pub(super) fn ansi_base(l: &crate::look::controls::Look, n: u8) -> Color {
    const NAMES: [&str; 16] = [
        "bg-app", "red", "green", "amber", "blue", "violet", "blue", "text-secondary",
        "text-muted", "red", "green", "amber", "blue", "violet", "blue", "text-primary",
    ];
    l.c(NAMES[n as usize & 15])
}
fn ansi(l: &crate::look::controls::Look, c: vt100::Color, default: Color) -> Color {
    match c {
        vt100::Color::Default => default,
        vt100::Color::Rgb(r, g, b) => color(&format!("#{r:02x}{g:02x}{b:02x}")),
        vt100::Color::Idx(n) if n < 16 => ansi_base(l, n),
        // The 240 above sixteen are xterm's own: a 6x6x6 cube, then 24 greys.
        vt100::Color::Idx(n) if n >= 232 => {
            let v = 8 + (n - 232) * 10;
            color(&format!("#{v:02x}{v:02x}{v:02x}"))
        }
        vt100::Color::Idx(n) => {
            let n = n - 16;
            let f = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            let (r, g, b) = (f(n / 36), f(n / 6 % 6), f(n % 6));
            color(&format!("#{r:02x}{g:02x}{b:02x}"))
        }
    }
}
/// One cell's width and one row's height: the code font at xterm's 13 (TerminalPanel.tsx:115), measured, not assumed.
pub(super) fn cell_size() -> (f32, f32) {
    let w = rune::text::advance("W", type_::TERMINAL_SCREEN);
    let h = rune::text::measure("W", &[], type_::TERMINAL_SCREEN, None).1;
    (w.max(1.0), h.max(1.0))
}
/// Where `http://` and `https://` links sit in a line of cells (xterm's WebLinksAddon, TerminalPanel.tsx:118-125):
/// each link's first and last column, and its address.
pub(super) fn links_in(line: &[String]) -> Vec<(usize, usize, String)> {
    let mut found = vec![];
    let mut x = 0;
    while x < line.len() {
        let rest: String = line[x..].iter().map(|c| if c.is_empty() { " " } else { c.as_str() }).take(8).collect();
        if rest.to_ascii_lowercase().starts_with("http://") || rest.to_ascii_lowercase().starts_with("https://") {
            let end = (x..line.len()).find(|&i| line[i].is_empty() || line[i].chars().all(char::is_whitespace)).unwrap_or(line.len());
            let url: String = line[x..end].concat();
            let url = url.trim_end_matches(['.', ',', ')', ';', ':', '\'', '"']).to_owned();
            let last = x + url.chars().count().max(1) - 1;
            found.push((x, last.min(end.saturating_sub(1)), url));
            x = end;
        } else {
            x += 1;
        }
    }
    found
}
/// What pressing a terminal link does (TerminalPanel.tsx `link`): only HTTP and HTTPS open, in the browser, and a
/// failure says the shell is unchanged.
pub(super) fn open_link(s: &mut State, url: &str, tx: &mut Tx) {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        s.terminal.error = Some("Only HTTP and HTTPS links can open from a terminal. Your shell is unchanged.".into());
        return;
    }
    if tx.open_url(url).is_err() {
        s.terminal.error = Some("The browser could not be opened. Your shell is unchanged.".into());
    }
}
fn grid(screen: &vt100::Screen, l: &crate::look::controls::Look, selection: Option<(usize, usize)>, reporting:bool) -> El {
    let (rows, cols) = screen.size();
    let (cell_w, cell_h) = cell_size();
    // xterm's theme (TerminalPanel.tsx:15-16): primary ink on the chrome ground, primary selection ink on the selected
    // ground, and a primary cursor whose accent is the ground.
    let (ink, ground) = (l.c("text-primary"), l.c("bg-chrome"));
    // xterm 6.0.0 AccessibilityManager.ts:65–73,177–196: expose each
    // visible buffer row once (including an empty row), not one glyph per
    // accessibility node. The position is in the retained buffer, not the
    // viewport; drawing and pointer handling of the individual cells stay.
    let history = screen.scrollback_len();
    let first = history.saturating_sub(screen.scrollback());
    let total = history + usize::from(rows.get());
    let mut out = col().gap(0.).role("list").key("terminal-output");
    for (y, spoken) in screen.rows(0, cols.get()).enumerate() {
        let position = first + y + 1;
        let y = y as u16;
        let words: Vec<String> = (0..cols.get()).map(|x| screen.cell(y, x).map(|c| c.contents().to_owned()).unwrap_or_default()).collect();
        let links = links_in(&words);
        let mut line = row().gap(0.).h(cell_h).role("listitem")
            .label(if spoken.is_empty() { "\u{a0}".to_owned() } else { spoken })
            .position_in_set(position, total);
        for x in 0..cols.get() {
            if let Some(c) = screen.cell(y, x) {
                if c.is_wide_continuation() {
                    continue;
                }
                let mut fg = ansi(l, c.fgcolor(), ink);
                let mut bg = ansi(l, c.bgcolor(), ground);
                if c.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if selection.is_some_and(|(a, b)| {
                    (a.min(b)..=a.max(b)).contains(&(y as usize * cols.get() as usize + x as usize))
                }) {
                    bg = l.c("bg-selected");
                    fg = ink;
                }
                if !screen.hide_cursor() && screen.cursor_position() == (y, x) {
                    bg = ink;
                    fg = ground;
                }
                let style = rune::TextStyle {
                    weight: if c.bold() { 700. } else { 400. },
                    italic: c.italic(),
                    ..type_::TERMINAL_SCREEN
                };
                let mut cell = text(if c.contents().is_empty() {
                    " ".into()
                } else {
                    c.contents().to_owned()
                })
                .font(style)
                .color(fg)
                .fill(bg)
                .w(if c.is_wide() { cell_w * 2. } else { cell_w })
                .h(cell_h)
                .a11y_hidden();
                if !reporting && let Some((_, _, url)) = links.iter().find(|(a, b, _)| (*a..=*b).contains(&(x as usize))) {
                    let url = url.clone();
                    cell = cell.cursor(rune::Cursor::Pointer).on_press_tx(move |s: &mut State, tx: &mut Tx| open_link(s, &url, tx));
                }
                line = line.child(cell);
            }
        }
        out = out.child(line);
    }
    out
}
/// The words between two cells of the screen, either way round, each row on its own line.
fn selected_words(screen: &vt100::Screen, a: usize, b: usize) -> String {
    let cols = screen.size().1.get() as usize;
    let mut out = String::new();
    for pos in a.min(b)..=a.max(b) {
        if pos > a.min(b) && pos % cols == 0 {
            out.push('\n');
        }
        if let Some(c) = screen.cell((pos / cols) as u16, (pos % cols) as u16) {
            // The second half of a wide letter: the letter is already there.
            if c.is_wide_continuation() {
                continue;
            }
            out.push_str(if c.contents().is_empty() { " " } else { c.contents() });
        }
    }
    out
}

fn input(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    // Ctrl+` is the window's, to close the terminal it is typing in; the shell never sees it.
    if is_toggle_key(event) {
        return false;
    }
    // Nor the Escape that puts the shell menu away (main.rs `on_key`).
    if s.terminal.menu && event.key == Key::Escape {
        return false;
    }
    let Some(t) = s.terminal.tabs.get_mut(s.terminal.active) else {
        return false;
    };
    // TerminalPanel.tsx:130-143: Copy is the window's only while something is selected; with nothing selected the
    // chord goes on to the shell (Ctrl+C, an interrupt, off macOS).
    if event.is_command('c') && !event.mods.alt && s.terminal.selection.is_some() {
        let parser = crate::invariants::lock(&t.screen);
        let words = s.terminal.selection.map(|(a, b)| selected_words(parser.screen(), a, b)).unwrap_or_default();
        tx.copy_with_status(words, |s: &mut State, written, _| {
            if !written {
                s.terminal.error = Some(COPY_FAILED.into());
            }
        });
        return true;
    }
    // Paste (Cmd+V, Ctrl+V off macOS) reads the clipboard and gives the shell all of it in one write. Rune hands an
    // element's own `on_paste` nothing unless it is the window's root, so the terminal asks for the clipboard itself.
    if event.is_command('v') {
        tx.read_clipboard(|s: &mut State, content: &rune::ClipboardContent, _: &mut Tx| paste_into(s, content.text()));
        return true;
    }
    if matches!(event.key, Key::PageUp | Key::PageDown) {
        let mut parser = crate::invariants::lock(&t.screen);
        let offset = parser.screen().scrollback();
        parser
            .screen_mut()
            .set_scrollback(if event.key == Key::PageUp {
                offset + 20
            } else {
                offset.saturating_sub(20)
            });
        return true;
    }
    let data = match &event.key {
        Key::Text(v) => {
            if event.mods.ctrl && v.len() == 1 {
                vec![v.as_bytes()[0] & 31]
            } else {
                v.as_bytes().to_vec()
            }
        }
        // A Ctrl chord the window did not take is the shell's control character (xterm's own keys).
        Key::Command(c) if event.mods.ctrl && c.is_ascii_alphabetic() => vec![(*c as u8) & 31],
        Key::Enter => b"\r".to_vec(),
        Key::Backspace => vec![127],
        Key::Tab => vec![9],
        Key::Escape => vec![27],
        Key::Up => b"\x1b[A".to_vec(),
        Key::Down => b"\x1b[B".to_vec(),
        Key::Right => b"\x1b[C".to_vec(),
        Key::Left => b"\x1b[D".to_vec(),
        _ => return false,
    };
    let echo = match &event.key {
        Key::Text(words) if !event.mods.ctrl && !event.mods.cmd => words.as_str(),
        _ => "",
    };
    if let Err(e) = t.key_input(&data, echo) {
        s.terminal.error = Some(e);
    }
    true
}
/// What was pasted, to the open tab's shell as typed, bracketed when the program there asked for it.
fn paste_into(s: &mut State, data: &str) {
    if let Some(t) = s.terminal.tabs.get_mut(s.terminal.active) {
        let bracketed = crate::invariants::lock(&t.screen).screen().bracketed_paste();
        let wire = if bracketed { format!("\x1b[200~{data}\x1b[201~") } else { data.to_owned() };
        if let Err(e) = t.key_input(wire.as_bytes(), data) {
            s.terminal.error = Some(e);
        }
    }
}
/// The terminal's width: `.lc-shell.has-changes { --lc-viewer-width: clamp(520px, 42vw, 900px) }` (shell.css:7885-7887
/// at 3f8b2e0b2), which App.tsx puts on the shell whenever the terminal is open on the workroom (App.tsx:9366-9371).
/// Unknown, the window is taken as narrow, and the panel has the clamp's least.
pub(super) fn panel_width(window: Option<f32>) -> f32 {
    (window.unwrap_or(0.) * 0.42).clamp(520., 900.)
}
/// `.lc-viewer__action` / `.lc-viewer__close` (shell.css:21173-21190 at 3f8b2e0b2): a 13 glyph in 3 of padding with
/// the control radius, transparent in muted ink; under the pointer, primary ink on the control fill.
fn head_action(l: &crate::look::controls::Look, icon: &'static rune::Icon, key: &str, name: &str, help: &str, disabled: bool) -> El {
    row()
        .key(key.to_owned())
        .padding(3.)
        .radius(l.t.px("radius-control"))
        .hover(l.c("bg-control"))
        .hover_group()
        .cursor(rune::Cursor::Pointer)
        .child(crate::look::controls::glyph(l, icon, 13., Some(l.c("text-muted"))).group_color(l.c("text-primary")))
        .role("button")
        .label(name.to_owned())
        .help(help.to_owned())
        .focusable(!disabled)
        .disabled(disabled)
}
/// The panel with the window's width unknown: the clamp's least (tests; the app passes the window, `view_in`).
#[cfg(test)]
pub(super) fn view(s: &State, p: &Palette) -> El {
    view_in(s, p, None)
}
/// TerminalPanel.tsx in `.lc-viewer.lc-terminal`: the head (name, spacer, New terminal, the shell chooser when there
/// is more than one shell, Hide), the tab strip, a message, then the open tab's screen. `window` is the window's width,
/// for the panel's share of it; in the compact layout the panel floats over the right edge with the drawer's shadow
/// (shell.css:9834-9841 at 3f8b2e0b2).
fn mouse_reporting(s:&State)->bool {
    s.terminal.tabs.get(s.terminal.active).is_some_and(|t|t.term.is_some()&&t.exit.is_none()&&
        crate::invariants::lock(&t.screen).mouse_mode().protocol!=terminal::MouseProtocol::Off)
}
fn force_selection(mods:rune::Mods)->bool {
    // SelectionService.ts:401–406 uses Shift outside macOS. The requested
    // native Option escape also works on macOS (xterm's optional setting).
    if cfg!(target_os="macos"){mods.alt}else{mods.shift}
}
fn mouse_send(s:&mut State,point:[f32;2],cell_w:f32,cell_h:f32,action:terminal::MouseAction,button:u8,mods:rune::Mods){
    use terminal::{MouseAction as A, MouseEvent,MouseModifiers};
    let Some(t)=s.terminal.tabs.get_mut(s.terminal.active)else{return};
    let mut local=[point[0]-s.terminal.origin[0],point[1]-s.terminal.origin[1]];
    let (rows,cols,mode)={
        let parser=crate::invariants::lock(&t.screen);
        let (r,c)=parser.screen().size();
        (r.get(),c.get(),parser.mouse_mode())
    };
    let width=f32::from(cols)*cell_w;
    let height=f32::from(rows)*cell_h;
    // xterm 6 MouseService.ts:29–40 clamps document-level drag/release
    // to the edges of the real canvas, so a release outside cannot strand
    // a button in the program. Leave new presses outside the grid alone.
    if matches!(action,A::Drag|A::Release) {
        local[0]=local[0].clamp(0.,(width-1.).max(0.));
        local[1]=local[1].clamp(0.,(height-1.).max(0.));
    } else if local[0]<0.||local[1]<0.||local[0]>=width||local[1]>=height{return}
    let event=MouseEvent{action,button,
        cell:[(local[0]/cell_w).floor() as u16+1,(local[1]/cell_h).floor() as u16+1],
        // CoreMouseService.ts:289–291 increments cells only; SGR pixel
        // coordinates remain MouseService's zero-based floor.
        pixel:[local[0].floor() as u16,local[1].floor() as u16],
        mods:MouseModifiers{shift:mods.shift,alt:mods.alt,ctrl:mods.ctrl}};
    let Some(packet)=mode.report(event)else{return};
    if matches!(action,A::Drag|A::Move)&&s.terminal.last_mouse.as_ref().is_some_and(|(screen,old)|std::sync::Arc::ptr_eq(screen,&t.screen)&&old==&packet){return}
    if let Err(e)=t.input(&packet){s.terminal.error=Some(e);return}
    s.terminal.last_mouse=Some((t.screen.clone(),packet));
}
fn drag_terminal(s:&mut State,d:&mut rune::Drag,tx:&mut Tx,cell_w:f32,cell_h:f32){
    use terminal::MouseAction as A;
    let point=d.window_point();
    let button=match tx.button(){rune::PointerButton::Primary=>0,rune::PointerButton::Middle=>1,rune::PointerButton::Secondary=>2,_=>return};
    if d.phase==rune::Phase::Down{
        s.terminal.mouse_capture=None;
        s.terminal.selection_from=None;
        if mouse_reporting(s)&&!force_selection(tx.mods()) {
            let Some(tab)=s.terminal.tabs.get(s.terminal.active)else{return};
            s.terminal.mouse_capture=Some((tab.screen.clone(),button));
            s.terminal.selection=None;
            tx.focus_key("terminal-screen");
            mouse_send(s,point,cell_w,cell_h,A::Press,button,tx.mods());
            return
        }
    }else if let Some((screen,held_button))=s.terminal.mouse_capture.clone(){
        if d.phase==rune::Phase::Up{s.terminal.mouse_capture=None;}
        // A changed tab never receives another terminal's release or drag.
        if s.terminal.tabs.get(s.terminal.active).is_some_and(|t|std::sync::Arc::ptr_eq(&screen,&t.screen)){
            mouse_send(s,point,cell_w,cell_h,if d.phase==rune::Phase::Up{A::Release}else{A::Drag},held_button,tx.mods());
        }
        return
    }
    if button!=0{return}
    let x=((point[0]-s.terminal.origin[0])/cell_w).max(0.) as usize;
    let y=((point[1]-s.terminal.origin[1])/cell_h).max(0.) as usize;
    let pos=y*s.terminal.cols.max(1)+x.min(s.terminal.cols.saturating_sub(1));
    if d.phase==rune::Phase::Down{
        s.terminal.selection=None;s.terminal.selection_from=Some(pos);
    }else if let Some(a)=s.terminal.selection_from{
        s.terminal.selection=(a!=pos||s.terminal.selection.is_some()).then_some((a,pos));
        if d.phase==rune::Phase::Up{s.terminal.selection_from=None;}
    }
}

pub(super) fn view_in(s: &State, p: &Palette, window: Option<f32>) -> El {
    view_with_width(s,p,panel_width(window))
}
pub(super) fn view_with_width(s: &State,p: &Palette,width:f32) -> El {
    observe_theme(s,p);
    let l = crate::look::controls::Look::of(p);
    let opening = s.terminal.open_job.is_some();
    let cannot_create = opening || s.terminal.tabs.len() >= MOST_TABS;
    let shells = shells_to_draw(s);
    let first = shells.first().map(|one| format!(" ({})", one.name)).unwrap_or_default();
    // `.lc-viewer__head` (shell.css:21152-21159): 6 between, 8 by 12 of padding, a hairline under it, muted ink.
    let mut head = row()
        .w_full()
        .center_y()
        .gap(l.t.px("space-3"))
        .py(l.t.px("space-4"))
        .px(l.t.px("space-5"))
        .border_sides([0., 0., 1., 0.], l.c("border-hairline"))
        // `.lc-viewer__name`: primary ink at the body size, one line.
        .child(text("Terminal").font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING)).color(l.c("text-primary")).truncate())
        .child(rune::spacer());
    let mut plus = head_action(&l, &crate::look::icons::PLUS, "terminal-new", "New terminal", &format!("New terminal{first}"), cannot_create);
    if !cannot_create {
        plus = plus.on_press(add);
    }
    head = head.child(plus);
    if shells.len() > 1 {
        let mut arrow = head_action(&l, &crate::look::icons::CHEVRON_DOWN, "terminal-shells", "New terminal with a shell", "Choose a shell", cannot_create)
            .expanded(s.terminal.menu);
        if !cannot_create {
            arrow = arrow.on_press(|s: &mut State| {
                if s.terminal.open_job.is_none() && s.terminal.tabs.len() < MOST_TABS {
                    s.terminal.menu = !s.terminal.menu;
                }
            });
        }
        head = head.child(arrow);
    }
    head = head.child(
        head_action(&l, &crate::look::icons::CLOSE, "terminal-hide", "Hide terminal", "Hide terminal (shells keep running)", false)
            .on_press(|s: &mut State| { clear_active_announcement(s); s.terminal.menu = false; s.terminal.open = false; }),
    );
    // `.lc-terminal__tabs`: a strip that scrolls sideways, a hairline under it; each tab and its close at 8 of padding.
    let mut tabs = row().key("terminal-tabs").w_full().scroll_x().border_sides([0., 0., 1., 0.], l.c("border-hairline"))
        .role("tablist").label("Terminals").focus_group();
    for (i, t) in s.terminal.tabs.iter().enumerate() {
        let shell = tab_shell(s, i);
        let path = t.folder.to_string_lossy().into_owned();
        let leaf = t.folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
        let on = i == s.terminal.active;
        let words = format!("{shell} · {leaf}");
        // The tab itself, not its place: one before it may have closed since this was drawn.
        let pressed = t.screen.clone();
        let tab = row()
            .key(format!("terminal-tab-{i}"))
            .padding(8.)
            .max_w(220.)
            .child(text(words.clone()).font(type_::BODY_INHERITED).color(l.c(if on { "text-primary" } else { "text-muted" })).truncate())
            .role("tab")
            .label(words)
            .help(format!("{shell} · {path}"))
            .focus_selected(on)
            .focusable(true)
            .cursor(rune::Cursor::Pointer)
            .on_press(move |s: &mut State| {
                let Some(i) = s.terminal.tabs.iter().position(|tab| std::sync::Arc::ptr_eq(&tab.screen, &pressed)) else { return };
                if s.terminal.active != i && let Some(old) = s.terminal.tabs.get(s.terminal.active) {
                    crate::invariants::lock(&old.screen).clear_announcement();
                }
                s.terminal.active = i;
                s.terminal.selection = None;
            });
        let tab = if on { tab.fill(l.c("bg-selected")) } else { tab };
        let screen = t.screen.clone();
        let close = row()
            .key(format!("terminal-close-{i}"))
            .padding(8.)
            .child(crate::look::controls::glyph(&l, &crate::look::icons::CLOSE, 12., Some(l.c("text-muted"))))
            .role("button")
            .label(format!("Close {shell} terminal"))
            .help("Close terminal and end its shell")
            .focusable(true)
            .cursor(rune::Cursor::Pointer)
            .on_press(move |s: &mut State| {
                if let Some(index) = s.terminal.tabs.iter().position(|tab| std::sync::Arc::ptr_eq(&tab.screen, &screen)) {
                    close_tab(s, index);
                }
            });
        tabs = tabs.child(row().child(tab).child(close));
    }
    let (cell_w, cell_h) = cell_size();
    let active_words = s.terminal.tabs.get(s.terminal.active).map(|t| {
        let leaf = t.folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        format!("{} · {leaf}", tab_shell(s, s.terminal.active))
    });
    // `.lc-terminal__screen`: the rest of the panel, 8 of padding, nothing showing past it.
    let reporting=mouse_reporting(s);
    let mut body = col()
        .key("terminal-screen")
        .grow(1.)
        .min_h(0.)
        .padding(8.)
        .clip_rounded(crate::look::shape::TERMINAL_PANEL_VIEW_IN_TERMINAL_SCREEN)
        .focusable(true)
        .on_key(input)
        .on_wheel(move |s: &mut State, e: rune::WheelEvent, _: &mut Tx| {
            if mouse_reporting(s){
                let protocol=s.terminal.tabs.get(s.terminal.active).map(|t|crate::invariants::lock(&t.screen).mouse_mode().protocol);
                if protocol!=Some(terminal::MouseProtocol::Press) {
                    let scale=if e.precise&&e.dy.abs()<50.{0.3}else{1.};
                    let speed=if e.mods.alt||e.mods.ctrl||e.mods.shift{5.}else{1.};
                    s.terminal.mouse_wheel+=e.dy/cell_h*scale*speed;
                    if s.terminal.mouse_wheel.abs()>=1. {
                        s.terminal.mouse_wheel=s.terminal.mouse_wheel.fract();
                        let point=[s.terminal.origin[0]+e.x-8.,s.terminal.origin[1]+e.y-8.];
                        mouse_send(s,point,cell_w,cell_h,if e.dy>0.{terminal::MouseAction::WheelUp}else{terminal::MouseAction::WheelDown},0,e.mods);
                    }
                    return true
                }
            }
            let Some(t) = s.terminal.tabs.get(s.terminal.active) else { return false };
            let rows = (e.dy / cell_h).round() as isize;
            if rows == 0 {
                return true;
            }
            let mut parser = crate::invariants::lock(&t.screen);
            let offset = parser.screen().scrollback() as isize;
            parser.screen_mut().set_scrollback((offset + rows).max(0) as usize);
            true
        })
        .on_drag(move |s: &mut State, d: &mut rune::Drag, tx: &mut Tx| {
            drag_terminal(s,d,tx,cell_w,cell_h);
        })
        .on_pointer_move_local(move |s:&mut State,e:rune::PointerEvent,tx:&mut Tx|{
            if s.terminal.mouse_capture.is_none()&&s.terminal.selection_from.is_none()&&mouse_reporting(s){
                mouse_send(s,[e.window_x,e.window_y],cell_w,cell_h,terminal::MouseAction::Move,3,tx.mods());
            }
        })
        .on_layout(move |s: &mut State, [x, y, w, h]| {
            // The cells inside the screen's own 8 of padding.
            let (w, h) = ((w - 16.).max(0.), (h - 16.).max(0.));
            s.terminal.origin = [x + 8., y + 8.];
            s.terminal.cols = (w / cell_w) as usize;
            if let Some(t) = s.terminal.tabs.get_mut(s.terminal.active)
                && let Err(e) = t.resize(((w / cell_w) as u16).max(1), ((h / cell_h) as u16).max(1))
            {
                s.terminal.error = Some(e);
            }
        });
    if reporting {
        body=body.pointer_buttons([rune::PointerButton::Middle,rune::PointerButton::Secondary]);
    }
    if let Some(words) = active_words {
        body = body.role("tabpanel").label(words);
    }
    // `.lc-terminal__message` (shell.css:24668): 12 of padding, 13 in secondary ink; an error is an alert.
    let message = |words: String, alert: bool| {
        let words = text(words).font(type_::BODY).color(l.c("text-secondary")).w_full().wrap();
        el().w_full().padding(12.).child(if alert { words.role("alert") } else { words })
    };
    let mut panel = col().h_full().min_h(0.).fill(l.c("bg-chrome")).child(head).child(tabs);
    if let Some(error) = &s.terminal.error {
        panel = panel.child(message(error.clone(), true));
    }
    if let Some(t) = s.terminal.tabs.get(s.terminal.active) {
        // TerminalPanel.tsx:161–165: visibility of this tab requests
        // terminal.focus(), not a new request on each output or resize.
        // The screen Arc is the tab's stable identity even when an earlier
        // tab is removed and its list index changes.
        body = body.focus_on_change(format!("terminal:{:p}", std::sync::Arc::as_ptr(&t.screen)));
        let screen = t.screen.clone();
        body = body.on_focus_change(move |_: &mut State, within, _| {
            if !within { crate::invariants::lock(&screen).clear_announcement(); }
        });
        let parser = crate::invariants::lock(&t.screen);
        let (revision, announcement) = parser.pending_announcement();
        body = body.child(grid(parser.screen(), &l, s.terminal.selection, reporting))
            // A semantic-only, zero-paint region: actual terminal cells stay
            // untouched. User requests polite rather than xterm's assertive.
            .child(el().absolute(0., 0.).w(1.).h(1.).key("terminal-announcement").role("group")
                .child(el().w(1.).h(1.).key(format!("terminal-speech-{revision}"))
                    .role("status").live_region(rune::LiveRegion::Polite).label(announcement)));
        panel = panel.child(body);
    } else if let Some(parser) = &s.terminal.preview {
        panel = panel.child(body.child(grid(parser.screen(), &l, None,false)));
    } else {
        let empty = if opening { "Opening terminal…" } else { "Open a terminal with +. New tabs use the conversation’s folder." };
        panel = panel.child(message(empty.into(), false));
    }
    if s.terminal.menu && shells.len() > 1 {
        panel = panel.child(crate::window_glass::frosted_surface(s, p.dark, shell_menu(&l, &shells)));
    }
    // `.lc-viewer` (shell.css:20883-20903): its width, never flexing, a hairline down its left edge, the chrome ground.
    // Every box is `box-sizing: border-box` (shell.css:11-14 at 3f8b2e0b2), so the content sits inside the 1-point edge.
    let viewer = panel.key("terminal-panel").w(width).pl(1.).border_sides([1., 0., 0., 0.], l.c("border-hairline"))
        .role("complementary").label("Terminal panel");
    if s.layout_compact.get() {
        let mut floating = viewer.pin(None, Some(0.), Some(0.), Some(0.)).raise();
        for shadow in l.t.shadows("shadow-drawer") {
            floating = floating.box_shadow(shadow);
        }
        floating
    } else {
        viewer
    }
}
/// `.lc-terminal__menu` (shell.css:7921-7958 at 3f8b2e0b2): a raised menu 4 under the arrow, at least 190 wide, 4 of
/// padding, the hairline, the control radius and the dropdown shadow; each shell 6 by 10, secondary at 13, primary on
/// the control fill under the pointer.
fn shell_menu(l: &crate::look::controls::Look, shells: &[Shell]) -> El {
    let mut menu = col()
        .key("terminal-shell-menu")
        .pin(None, Some(0.), Some(l.t.px("space-5")), None)
        .mt(4.)
        .min_w(190.)
        .padding(4.)
        .border(1., l.c("border-hairline"))
        .radius(l.t.px("radius-control"))
        .fill(l.c("bg-raised"))
        .raise()
        .role("menu")
        .label("Shells")
        .on_press_outside(|s: &mut State, target, _| {
            // The arrow opens and closes it by itself.
            if target.is_some_and(|path| path.split('/').any(|part| part == "terminal-shells")) { return; }
            s.terminal.menu = false;
        });
    for shadow in l.t.shadows("shadow-dropdown") {
        menu = menu.box_shadow(shadow);
    }
    for shell in shells {
        let id = shell.id.clone();
        menu = menu.child(
            row()
                .key(format!("terminal-shell-{}", shell.id))
                .py(6.)
                .px(10.)
                .radius(l.t.px("radius-control"))
                .hover(l.c("bg-control"))
                .hover_group()
                .child(text(shell.name.clone()).font(type_::BODY).color(l.c("text-secondary")).group_color(l.c("text-primary")))
                .role("menuitem")
                .label(shell.name.clone())
                .on_press(move |s: &mut State| {
                    s.terminal.menu = false;
                    add_shell(s, Some(&id));
                }),
        );
    }
    menu
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn scene(s: &mut State) {
    composer_base_scene(s, false);
    s.terminal.open = true;
    let mut p = terminal::parser(24, 43);
    p.process(b"$ printf 'hello'\r\n\x1b[32mhello\x1b[0m\r\n$ ");
    s.terminal.preview = Some(p);
    seed_command_scene(s);
}

#[cfg(any(test, feature = "tooling"))]
/// Add a completed command without running a process, for the port's picture fixture.
pub(super) fn seed_command_scene(s: &mut State) {
    s.terminal.commands.push(Entry {
        key: key(s),
        command: "printf hello".into(),
        running: None,
        result: Some(own_command::ResultRow {
            output: "hello".into(),
            omitted: None,
            exit: Some(0),
            stopped: false,
            elapsed: 45,
        }),
        carried: false,
    });
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}

/// What opening the conversation in a terminal offers (OpenInTerminal.tsx `TerminalOffer`): whose interface opens, the
/// hover saying what it means, and why it cannot be pressed now, when it cannot.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TerminalOffer {
    pub runtime_name: String,
    pub label: String,
    pub title: String,
    pub disabled: Option<String>,
    comes_back: bool,
}

impl TerminalOffer {
    /// What is said once it opened in `place`: whether what happens there comes back.
    pub(super) fn opened(&self, place: &str) -> String {
        if self.comes_back {
            format!("Opened in {place}. What you do there comes back here when you return.")
        } else {
            format!("Opened in {place}. Locust won't see what happens there.")
        }
    }
}

/// The offer for a conversation (OpenInTerminal.tsx `terminalOffer`): none where there is no terminal to open -- no
/// turn yet, a runtime with no interface of its own to resume in (Antigravity only through its CLI), or a model of the
/// person's own, which runs on settings only Locust hands OpenCode.
pub(super) fn terminal_offer(
    runtime: Option<&str>,
    model: Option<&str>,
    mission_id: Option<&str>,
    running: bool,
    teammate_name: Option<&str>,
    antigravity_cli: bool,
) -> Option<TerminalOffer> {
    const RESUMABLE: &[&str] = &["codex", "claude", "copilot", "cursor", "opencode", "muse"];
    const COMES_BACK: &[&str] = &["codex", "claude"];
    mission_id?;
    let runtime = runtime.filter(|r| locust_core::route_at_start::is_mission_runtime(r))?;
    if !RESUMABLE.contains(&runtime) && !(runtime == "antigravity" && antigravity_cli) {
        return None;
    }
    if model.is_some_and(locust_core::own_models::is_own_route_model) {
        return None;
    }
    let runtime_name = locust_core::inspector::runtime_display_name(runtime).to_owned();
    let whose = teammate_name.map_or_else(|| "this folder".to_owned(), |name| format!("{name}'s folder"));
    let comes_back = COMES_BACK.contains(&runtime);
    let afterwards = if comes_back { "What you do there comes back into this conversation" } else { "Locust won't see what you do there" };
    Some(TerminalOffer {
        label: format!("Open in {runtime_name}, in a terminal"),
        title: format!(
            "Open in {runtime_name}, in a terminal\nThe same session, in {whose}. {afterwards}, and it runs with {runtime_name}'s own permissions, not this conversation's mode."
        ),
        disabled: running.then(|| {
            format!("Available when {} finishes: Locust's run and a terminal can't share one session at once.", teammate_name.unwrap_or("this run"))
        }),
        runtime_name,
        comes_back,
    })
}

/// The offer for the conversation on screen (App.tsx `shownTerminal`), from its latest turn.
pub(super) fn shown_terminal(s: &State) -> Option<TerminalOffer> {
    let pane = s.ledger.as_ref()?;
    let latest = pane.snapshot.turn_metas.last();
    let mission_id = latest.map(|m| m.mission_id.as_str()).filter(|id| !id.is_empty());
    let runtime = latest.map(|m| m.runtime.as_str()).filter(|r| !r.is_empty());
    let model = latest.map(|m| m.model.as_str()).filter(|m| !m.is_empty());
    let name = selected_conversation(s).map(|(t, _)| t.name.clone());
    // Antigravity's own window has no session to open; its CLI has.
    let antigravity_cli = s.settings_panel.agents.as_ref()
        .is_some_and(|agents| agents.iter().any(|found| found.id == "antigravity" && found.through_cli));
    terminal_offer(runtime, model, mission_id, turn_running(s), name.as_deref(), antigravity_cli)
}

/// Open in terminal, from the More actions menu: the conversation's session resumed in its runtime's own interface.
/// Whether it opens, and the reason when it does not, is Electron's `terminalRequestFor`
/// (`runtime_terminal::terminal_request_for`), over what this window knows of the conversation.
pub(super) fn open_in_terminal(s: &mut State, _tx: &mut Tx) {
    let Some(open_id) = s.ledger.as_ref().map(|pane| pane.snapshot.tip.clone()) else { return };
    if s.terminal.resume_jobs.iter().any(|job| job.mission == open_id) { return; }
    s.row_notices.begin_terminal();
    let offer = shown_terminal(s);
    let running = turn_running(s);
    let owner = selected_conversation(s).map(|(t, _)| (t.id.clone(), t.name.clone()));
    let context = terminal_context(s);
    let store = s.data.clone();
    #[cfg(test)]
    let answer = s.terminal.test_resume.clone();
    #[cfg(test)]
    let stand_in = s.terminal.test_resume_work.clone();
    let job = s.review_job.sibling();
    job.request((open_id.clone(), running, owner, context, store), move |(open_id, running, owner, context, store)| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            if let Some(answer) = answer { return answer; }
            #[cfg(test)]
            if let Some(resume) = stand_in { return resume(&open_id); }
            resume_terminal(open_id, running, owner, context, store)
        })).unwrap_or_else(|_| Err("The terminal could not be opened. The conversation is here, as it was.".into()))
    });
    s.terminal.resume_jobs.push(ResumeJob { mission: open_id, offer, job });
}

pub(super) fn poll_resume(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    let mut at = 0;
    while at < s.terminal.resume_jobs.len() {
        let Some(answer) = s.terminal.resume_jobs[at].job.take() else { at += 1; continue; };
        let held = s.terminal.resume_jobs.swap_remove(at);
        match answer {
            Ok(()) => s.row_notices.success(held.offer.as_ref().map(|o| o.opened("Terminal")).unwrap_or_else(|| "Opened in Terminal.".into()), tx),
            Err(e) => s.row_notices.refuse_terminal(e, tx),
        }
        changed = true;
    }
    changed
}

fn resume_terminal(open_id: String, running: bool, owner: Option<(String, String)>,
    context: terminal::TerminalContext, store: Option<locust_core::store::Store>) -> Result<(), String> {
    // index.ts:5469–5484: the host's active set is the authority,
    // not just the window's last running picture. The old shown-live
    // check still refuses a press made while the shown run was active.
    let newest = native::real_tip(&open_id).ok();
    let live = locust_core::engine_api::api().running_now()?;
    let running = running || live.iter().any(|id| id == &open_id || newest.as_ref() == Some(id));
    let place = if running { None } else { resolve_folder(store, &context).map(|f| f.to_string_lossy().into_owned()) };
    // The conversation's newest run, read from the ledger once, and only when it is asked for.
    let loaded = std::cell::OnceCell::new();
    let ledger = || loaded.get_or_init(|| newest.as_ref().and_then(|newest| runtime_terminal::mission(newest).ok())).as_ref();
    let resume = || {
        let request = runtime_terminal::terminal_request_for(
            &open_id,
            &runtime_terminal::TerminalFacts {
                live: &|_| running,
                mission: &|_| {
                    let (m, rows) = ledger()?;
                    Some(runtime_terminal::TerminalMission {
                        runtime: m["runtime"].as_str()?.to_owned(),
                        model: m["model"].as_str().unwrap_or_default().to_owned(),
                        session: runtime_terminal::session(rows),
                    })
                },
                owner_of: &|_| owner.clone(),
                // A teammate's runs happen in its folder, as the engine resolves it for a turn.
                cwd_for: &|_| place.clone(),
                workspace_path: place.clone().unwrap_or_default(),
                launch_for: &|runtime| {
                    let command = runtime_terminal::terminal_command(runtime);
                    let found = crate::runtime::find_executable(command).ok()?;
                    Some(runtime_terminal::TerminalLaunch {
                        command_name: command.to_owned(),
                        executable_path: found.to_string_lossy().into_owned(),
                        prefix_args: Vec::new(),
                        env: None,
                    })
                },
            },
        )?;
        runtime_terminal::folder_to_open(place.clone())?;
        let store = native::store().ok_or("Native data folder is unavailable.")?;
        let file = std::path::Path::new(&request.launch.executable_path);
        let tip = ledger().and_then(|(m, _)| m["missionId"].as_str()).unwrap_or(&open_id);
        let args = runtime_terminal::conversation_resume_args(&request.runtime, &request.session_id, file, &store, tip)
            .ok_or("This conversation has no session its runtime can resume in a terminal.")?;
        let account = ledger().and_then(|(m, _)| m["resolvedRouteId"].as_str()).and_then(locust_core::agent_accounts::account_from_route);
        let env = native::account_launch_env(&store, &request.runtime, account)?;
        let env_pairs: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let dir = store.attachments_dir().map_err(|e| e.to_string())?;
        let script = dir.join(format!("terminal-{}.command", native::uuid_v4().map_err(|e| e.to_string())?));
        runtime_terminal::open_with_env(file, &args, std::path::Path::new(&request.cwd), &script, &store, &env_pairs)
    };
    resume()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn own_command_carries_once_and_stays_in_its_conversation() {
        let mut s = State::default();
        scene(&mut s);
        let prompt = carry(&mut s, "next".into());
        assert_eq!(
            prompt,
            "The person's command and its output (exit 0):\n!printf hello\nhello\n\nnext"
        );
        assert_eq!(carry(&mut s, "again".into()), "again");
        s.terminal.commands[0].carried = false;
        s.terminal.commands[0].key = "another".into();
        assert_eq!(carry(&mut s, "here".into()), "here");
    }
    #[test]
    fn command_mode_escapes_without_sending() {
        let mut s = State::default();
        s.draft.replace_text("!printf hi");
        let mut tx = Tx::default();
        let event = KeyEvent {
            key: Key::Escape,
            mods: Default::default(),
        };
        assert!(composer_input_key(&mut s, &event, &mut tx));
        assert_eq!(s.draft.text, "printf hi");
    }
    #[test]
    fn dispose_clears_tabs_and_commands() {
        let mut s = State::default();
        scene(&mut s);
        assert!(s.terminal.open);
        assert!(!s.terminal.commands.is_empty());
        dispose(&mut s);
        assert!(!s.terminal.open);
        assert!(s.terminal.tabs.is_empty());
        assert!(s.terminal.commands.is_empty());
        assert!(s.terminal.preview.is_none());
    }
}

#[cfg(test)]
#[path = "head_icons_tests.rs"]
mod head_icons_tests;

#[cfg(test)]
#[path = "terminal_first_tests.rs"]
mod terminal_first_tests;

#[cfg(test)]
#[path = "command_mode_tests.rs"]
mod command_mode_tests;

#[cfg(test)]
#[path = "terminal_offer_tests.rs"]
mod terminal_offer_tests;

#[cfg(test)]
#[path = "terminal_request_tests.rs"]
mod terminal_request_tests;

#[cfg(test)]
#[path = "command_carry_tests.rs"]
mod command_carry_tests;

#[cfg(test)]
#[path = "terminal_comes_back_tests.rs"]
mod terminal_comes_back_tests;

#[cfg(test)]
#[path = "terminal_install_folder_refusal_tests.rs"]
mod terminal_install_folder_refusal_tests;

#[cfg(test)]
#[path = "terminal_workspace_and_catchup_tests.rs"]
mod terminal_workspace_and_catchup_tests;

#[cfg(test)]
#[path = "terminal_panel_opening_tests.rs"]
mod terminal_panel_opening_tests;

#[cfg(test)]
#[path = "terminal_panel_port_tests.rs"]
mod terminal_panel_port_tests;

#[cfg(all(test, unix))]
#[path = "terminal_host_lifetime_tests.rs"]
mod terminal_host_lifetime_tests;

#[cfg(test)]
#[path = "terminal_toggle_port_tests.rs"]
mod terminal_toggle_port_tests;

#[cfg(test)]
#[path = "own_command_port_tests.rs"]
mod own_command_port_tests;

#[cfg(test)]
#[path = "terminal_a11y_tests.rs"]
mod terminal_a11y_tests;

#[cfg(test)]
#[path = "job241_c3.rs"]
mod job241_c3;

#[cfg(all(test, unix))]
#[path = "terminal_wake_tests.rs"]
mod terminal_wake_tests;
