//! The form on Settings › Connectors (Electron `AddConnector.tsx`), drawn and pressed: what it offers, what it sends
//! to the agents, what each said, and Undo. The agents are a test's own: no real CLI runs.
use super::*;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use rune::Runtime;

/// Claude Code and Codex installed; each has nothing yet, and every add and remove succeeds. Every run is kept.
struct Fake {
    calls: Mutex<Vec<Vec<String>>>,
    /// Agents that already have one by the name asked about.
    had: Vec<&'static str>,
    /// Agents that refuse the next one they are given, once.
    refuse: Mutex<Vec<&'static str>>,
}

impl connector_add::Runner for Fake {
    fn run(&self, exe: &Path, args: &[String], _limit: std::time::Duration) -> Result<connector_add::Ran, ()> {
        let mut words = vec![exe.to_string_lossy().into_owned()];
        words.extend(args.iter().cloned());
        self.calls.lock().unwrap().push(words);
        let had = self.had.iter().any(|agent| exe.ends_with(agent));
        let mut exit = if args.iter().any(|a| a == "get") && !had { 1 } else { 0 };
        let mut refuse = self.refuse.lock().unwrap();
        if args.iter().any(|a| a == "add") && let Some(at) = refuse.iter().position(|agent| exe.ends_with(agent)) {
            refuse.remove(at);
            exit = 1;
        }
        Ok(connector_add::Ran { exit: Some(exit), ..Default::default() })
    }
}

impl Agents for Fake {
    fn launch(&self, agent: &str) -> Option<Launch> {
        matches!(agent, "claude" | "codex").then(|| Launch { executable: PathBuf::from(format!("/bin/{agent}")), prefix_args: Vec::new() })
    }
    fn runner(&self) -> &dyn connector_add::Runner {
        self
    }
}

fn drawn(installed: &[&str]) -> (Arc<Fake>, Runtime<State>) {
    drawn_with(installed, Vec::new())
}

fn drawn_with(installed: &[&str], had: Vec<&'static str>) -> (Arc<Fake>, Runtime<State>) {
    let fake = Arc::new(Fake { calls: Mutex::new(Vec::new()), had, refuse: Mutex::new(Vec::new()) });
    let mut s = State::default();
    s.connectors.add.test_agents = Some(fake.clone());
    s.connectors.add.installed = Some(installed.iter().map(|a| (*a).to_owned()).collect());
    let mut rt = Runtime::new(s, |s, _| section(s, &Palette::new(true)), (720.0, 900.0), rune::Env::new(true, 1.0));
    settle(&mut rt);
    (fake, rt)
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    settle(rt);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// Until the agents' answer lands, as the window's poll takes it.
fn answered(rt: &mut Runtime<State>) {
    for _ in 0..1000 {
        let mut landed = false;
        rt.update(|s, _| landed = poll(s) && s.connectors.add.busy.is_none());
        if landed {
            settle(rt);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the agents never answered");
}

fn label_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    let (x, y) = rt.find(key)?;
    rt.elements().iter().find(|e| e.key.as_deref().is_some_and(|k| k.ends_with(key)) && e.rect[0] <= x && x <= e.rect[0] + e.rect[2] && e.rect[1] <= y && y <= e.rect[1] + e.rect[3]).and_then(|e| e.label.clone())
}

#[test]
fn offers_nothing_when_no_agent_that_can_take_one_is_installed() {
    let (fake, mut rt) = drawn(&[]);
    assert!(rt.find("add-connector-none").is_some());
    click(&mut rt, "add-connector-start");
    assert!(!rt.state.connectors.add.open, "a button with nothing to offer opens nothing");
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn adds_to_every_agent_chosen_says_what_each_said_and_undo_takes_it_back() {
    let (fake, mut rt) = drawn(&["claude", "codex"]);
    assert!(rt.find("add-connector-none").is_none());
    click(&mut rt, "add-connector-start");
    assert!(rt.find("add-connector-form").is_some());
    // Every installed agent is chosen until one is turned off.
    assert_eq!(label_of(&rt, "add-connector-add").as_deref(), Some("Add to 2 agents"));
    rt.update(|s, _| s.connectors.add.name = TextEdit::new("rea"));
    rt.state.connectors.add.value = TextEdit::new("npx -y rea-agents@6.3.0 mcp");
    click(&mut rt, "add-connector-add");
    answered(&mut rt);
    // Each agent was asked first, then given it in its own words.
    let calls = fake.calls.lock().unwrap().clone();
    assert!(calls.contains(&vec!["/bin/claude".into(), "mcp".into(), "get".into(), "rea".into()]), "{calls:?}");
    assert!(calls.iter().any(|c| c[0] == "/bin/codex" && c[1..].join(" ") == "mcp add rea -- npx -y rea-agents@6.3.0 mcp"), "{calls:?}");
    // All of it done: the form goes, and what each said stays.
    assert!(rt.find("add-connector-form").is_none());
    assert_eq!(label_of(&rt, "add-connector-result-claude").as_deref(), Some("Added"));
    assert_eq!(label_of(&rt, "add-connector-result-codex").as_deref(), Some("Added"));
    assert_eq!(label_of(&rt, "add-connector-start").as_deref(), Some("Add another…"));
    click(&mut rt, "add-connector-undo");
    answered(&mut rt);
    assert_eq!(label_of(&rt, "add-connector-result-claude").as_deref(), Some("Taken back"));
    assert!(fake.calls.lock().unwrap().iter().any(|c| c[0] == "/bin/claude" && c[1..].join(" ") == "mcp remove --scope user rea"));
    // Nothing is left to take back.
    assert!(rt.find("add-connector-undo").is_none());
}

#[test]
fn an_agent_turned_off_is_not_given_it_and_a_name_that_is_not_one_reaches_no_agent() {
    let (fake, mut rt) = drawn(&["claude", "codex"]);
    click(&mut rt, "add-connector-start");
    click(&mut rt, "add-connector-agent-codex");
    assert_eq!(label_of(&rt, "add-connector-add").as_deref(), Some("Add to 1 agent"));
    rt.state.connectors.add.name = TextEdit::new("two words");
    rt.state.connectors.add.value = TextEdit::new("npx x");
    click(&mut rt, "add-connector-add");
    assert_eq!(rt.state.connectors.add.problem.as_deref(), Some("A name is letters, digits, - and _, up to 64, starting with a letter or digit."));
    assert!(rt.find("add-connector-problem").is_some());
    assert!(fake.calls.lock().unwrap().is_empty());
    rt.state.connectors.add.name = TextEdit::new("rea");
    click(&mut rt, "add-connector-add");
    answered(&mut rt);
    let calls = fake.calls.lock().unwrap().clone();
    assert!(calls.iter().all(|c| c[0] == "/bin/claude"), "{calls:?}");
    // With every agent turned off, it asks for one, and nobody is run.
    click(&mut rt, "add-connector-start");
    click(&mut rt, "add-connector-agent-claude");
    assert_eq!(label_of(&rt, "add-connector-add").as_deref(), Some("Add to 0 agents"));
    let before = fake.calls.lock().unwrap().len();
    rt.state.connectors.add.name = TextEdit::new("rea");
    rt.state.connectors.add.value = TextEdit::new("npx x");
    rt.update(|s, _| add(s));
    assert_eq!(rt.state.connectors.add.problem.as_deref(), Some("Choose at least one agent."));
    assert_eq!(rt.state.connectors.add.busy, None);
    assert_eq!(fake.calls.lock().unwrap().len(), before);
}

#[test]
fn undo_takes_it_back_only_from_the_agents_just_given_it() {
    let (fake, mut rt) = drawn_with(&["claude", "codex"], vec!["codex"]);
    click(&mut rt, "add-connector-start");
    rt.update(|s, _| s.connectors.add.name = TextEdit::new("rea"));
    rt.state.connectors.add.value = TextEdit::new("npx -y rea-agents@6.3.0 mcp");
    click(&mut rt, "add-connector-add");
    answered(&mut rt);
    assert_eq!(label_of(&rt, "add-connector-result-codex").as_deref(), Some("Had one"));
    click(&mut rt, "add-connector-undo");
    answered(&mut rt);
    let removes: Vec<_> = fake.calls.lock().unwrap().iter().filter(|c| c.iter().any(|w| w == "remove")).cloned().collect();
    // Codex keeps the one it had: only Claude Code is asked to remove.
    assert_eq!(removes.len(), 1, "{removes:?}");
    assert_eq!(removes[0][0], "/bin/claude");
    assert_eq!(label_of(&rt, "add-connector-result-codex").as_deref(), Some("Had one"));
}

/// One agent took it and one refused: Add again goes to the one that refused, and Undo still reaches both.
#[test]
fn a_second_press_of_add_asks_only_those_without_it_and_undo_reaches_everyone_given_it() {
    let (fake, mut rt) = drawn(&["claude", "codex"]);
    fake.refuse.lock().unwrap().push("codex");
    click(&mut rt, "add-connector-start");
    rt.update(|s, _| s.connectors.add.name = TextEdit::new("rea"));
    rt.state.connectors.add.value = TextEdit::new("npx -y rea-agents@6.3.0 mcp");
    click(&mut rt, "add-connector-add");
    answered(&mut rt);
    assert_eq!(label_of(&rt, "add-connector-result-claude").as_deref(), Some("Added"));
    assert_eq!(label_of(&rt, "add-connector-result-codex").as_deref(), Some("Not added"));
    let before = fake.calls.lock().unwrap().len();
    rt.update(|s, _| add(s));
    answered(&mut rt);
    assert!(fake.calls.lock().unwrap()[before..].iter().all(|c| c[0] == "/bin/codex"), "Claude Code already has it");
    assert_eq!(label_of(&rt, "add-connector-result-claude").as_deref(), Some("Added"));
    assert_eq!(label_of(&rt, "add-connector-result-codex").as_deref(), Some("Added"));
    click(&mut rt, "add-connector-undo");
    answered(&mut rt);
    let removes = fake.calls.lock().unwrap().iter().filter(|c| c.iter().any(|w| w == "remove")).count();
    assert_eq!(removes, 2, "both were given it, so both are asked to take it back");
}

/// An agent installed while Locust is open is offered when the page is opened again.
#[test]
fn an_agent_installed_since_is_found_when_the_page_is_opened_again() {
    let (_fake, mut rt) = drawn(&["claude"]);
    rt.update(|s, _| request_installed(s));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while rt.state.connectors.add.installed.as_ref().is_none_or(|found| found.len() < 2) {
        rt.update(|s, _| { poll(s); });
        assert!(std::time::Instant::now() < until, "the agents were never looked for");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(rt.state.connectors.add.installed, Some(vec!["claude".to_owned(), "codex".to_owned()]));
}

#[test]
fn a_result_row_says_its_state_and_why() {
    let row = |outcome, said: Option<&str>, undo| Row { result: AgentResult { agent: "claude".into(), outcome, said: said.map(str::to_owned) }, undo };
    assert_eq!(row_words(&row(Outcome::Added, None, false)), ("Added", "good", None));
    assert_eq!(row_words(&row(Outcome::Had, None, false)), ("Had one", "muted", Some("It already has a connector by this name, and keeps its own.".into())));
    assert_eq!(row_words(&row(Outcome::Failed, Some("Error: x"), false)), ("Not added", "amber", Some("Error: x".into())));
    assert_eq!(row_words(&row(Outcome::Failed, None, true)).0, "Not taken back");
    assert_eq!(row_words(&row(Outcome::Removed, None, true)), ("Taken back", "muted", None));
    assert_eq!(row_words(&row(Outcome::Kept, Some("OpenCode has no command"), true)), ("Still has it", "amber", Some("OpenCode has no command".into())));
}

/// A second fixture opening Settings does not replace the first fixture's
/// discovery or command runner. In particular it must not consume its Add.
#[inline(never)]
fn boxed_connector(had: Vec<&'static str>) -> (Arc<Fake>, Box<Runtime<State>>) {
    let (fake, rt) = drawn_with(&["claude"], had);
    (fake, Box::new(rt))
}

#[test]
fn job244_connector_workers_belong_to_the_window_that_pressed() {
    let (first, mut rt) = boxed_connector(vec![]);
    // Hold the other stand-in across this press, without serializing the
    // fixtures. Its registry has the connector already; the first does not.
    let (other, other_window) = boxed_connector(vec!["claude"]);
    click(&mut rt, "add-connector-start");
    rt.update(|s, _| {
        s.connectors.add.name = TextEdit::new("docs");
        s.connectors.add.value = TextEdit::new("npx example");
    });
    click(&mut rt, "add-connector-add");
    answered(&mut rt);
    assert_eq!(label_of(&rt, "add-connector-result-claude").as_deref(), Some("Added"));
    assert!(first.calls.lock().unwrap().iter().any(|c| c.iter().any(|word| word == "add")));
    assert!(other.calls.lock().unwrap().is_empty());
    drop(other_window);
}

// AddConnector.tsx:53–85,87–113 and Screens.tsx:2713–2717.
// Only the outside CLI and its list response are fake. The actual connector
// form, worker, parser, refresh request, and displayed rows remain real.
struct Job247DiskCli(PathBuf);
impl connector_add::Runner for Job247DiskCli {
    fn run(&self, exe: &Path, args: &[String], _: std::time::Duration) -> Result<connector_add::Ran, ()> {
        assert!(exe.ends_with("claude"));
        let args: Vec<_> = args.iter().map(String::as_str).collect();
        let old = std::fs::read_to_string(&self.0).unwrap();
        let exit = match args.as_slice() {
            ["mcp", "get", "fixture"] => if old.contains("fixture: ") { 0 } else { 1 },
            ["mcp", "add", "--scope", "user", "--transport", "http", "fixture", "https://fixture.example.invalid/mcp"] => {
                std::fs::write(&self.0, format!("{old}fixture: https://fixture.example.invalid/mcp - Connected\n")).unwrap();
                0
            }
            ["mcp", "remove", "--scope", "user", "fixture"] => {
                let kept = old.lines().filter(|line| !line.starts_with("fixture: ")).collect::<Vec<_>>().join("\n");
                std::fs::write(&self.0, format!("{kept}\n")).unwrap();
                0
            }
            _ => panic!("unexpected fixture connector arguments"),
        };
        Ok(connector_add::Ran { exit: Some(exit), ..Default::default() })
    }
}
impl Agents for Job247DiskCli {
    fn launch(&self, agent: &str) -> Option<Launch> {
        (agent == "claude").then(|| Launch { executable: PathBuf::from("/bin/claude"), prefix_args: vec![] })
    }
    fn runner(&self) -> &dyn connector_add::Runner { self }
}
struct Job247ConnectorDir(PathBuf);
impl Drop for Job247ConnectorDir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

#[inline(never)]
fn job247_connector_window(cli: Arc<Job247DiskCli>, reader: Arc<locust_core::connector_reader::Reader>) ->
    Box<Runtime<State>> {
    let mut s = State::default();
    s.demo = true;
    s.browser.initialized = true;
    s.connectors.add.test_agents = Some(cli);
    s.connectors.reader = Some(reader);
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Connectors);
    crate::connectors_section::request(&mut s, false);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Box::new(Runtime::with_text(s, |s,_| crate::settings_panel::view(s, &Palette::new(true)),
        (1215.0, 1600.0), rune::Env::new(true, 1.0), fonts));
    rt.frame(0.0);
    job247_connector_until(&mut rt, |s| s.connectors.add.installed.is_some() && !s.connectors.reading);
    rt
}
fn job247_connector_until(rt: &mut Runtime<State>, done: fn(&State) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !done(&rt.state) {
        rt.update_if(|s, _| crate::connectors_section::poll(s));
        assert!(std::time::Instant::now() < deadline, "connector receipt did not arrive");
        std::thread::yield_now();
    }
    rt.invalidate(); settle(rt);
}
fn job247_disk_listing(path: &Path) -> locust_core::connector_reader::Read {
    let words = std::fs::read_to_string(path).unwrap();
    locust_core::connector_reader::Read::Text(if words.trim().is_empty() { "No MCP servers configured.".into() } else { words })
}

#[test]
fn job247_connector_add_during_held_health_read_refreshes_once_and_undo_reaches_fresh_window() {
    use std::sync::{atomic::{AtomicUsize, AtomicI64, Ordering}, mpsc};
    use locust_core::connector_reader::{Reader, TTL_MS};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = Job247ConnectorDir(std::env::temp_dir().join(format!("locust-job247-connector-{}-{}",
        std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))));
    std::fs::create_dir_all(&root.0).unwrap();
    let file = root.0.join("fixture-cli-list");
    std::fs::write(&file, "").unwrap();
    let cli = Arc::new(Job247DiskCli(file.clone()));
    let count = Arc::new(AtomicUsize::new(0));
    let clock = Arc::new(AtomicI64::new(100_000));
    let (entered, calls) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = Mutex::new(held);
    let read = {
        let count = count.clone(); let file = file.clone();
        Box::new(move |_: std::time::Duration| {
            let n = count.fetch_add(1, Ordering::Relaxed);
            let answer = job247_disk_listing(&file);
            // The old snapshot has already been captured; also hold the
            // subsequent read to inspect what is drawn between receipts.
            if n == 1 || n == 2 {
                entered.send(n).unwrap();
                held.lock().unwrap().recv_timeout(std::time::Duration::from_secs(30)).unwrap();
            }
            Some(answer)
        })
    };
    let reader = Arc::new(Reader::new(read, Box::new({
        let clock = clock.clone(); move || clock.load(Ordering::Relaxed)
    })));
    let mut rt = job247_connector_window(cli.clone(), reader);
    assert!(rt.find("connector-empty-note").is_some());
    // A change outside the app is noticed by a Check again after its TTL.
    std::fs::write(&file, "older: https://older.example.invalid/mcp - Connected\n").unwrap();
    clock.fetch_add(TTL_MS + 1, Ordering::Relaxed);
    click(&mut rt, "connectors-check-again");
    assert_eq!(calls.recv_timeout(std::time::Duration::from_secs(30)).unwrap(), 1);
    click(&mut rt, "add-connector-start");
    click(&mut rt, "add-connector-name");
    rt.paste("fixture"); settle(&mut rt);
    click(&mut rt, "add-connector-url");
    click(&mut rt, "add-connector-value");
    rt.paste("https://fixture.example.invalid/mcp"); settle(&mut rt);
    click(&mut rt, "add-connector-add");
    job247_connector_until(&mut rt, |s| s.connectors.add.busy.is_none());
    assert!(std::fs::read_to_string(&file).unwrap().contains("fixture: "));
    assert!(rt.find("connector-fixture-name").is_none());
    release.send(()).unwrap();
    // Consume just the old receipt, which must ask once for a new one.
    // A bounded test-channel receive is not a new timer in the app.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        rt.update_if(|s, _| crate::connectors_section::poll(s));
        if let Ok(entered) = calls.try_recv() {
            assert_eq!(entered, 2);
            break;
        }
        assert!(rt.state.connectors.reading, "the Add's required fresh list was lost");
        assert!(std::time::Instant::now() < until, "fresh connector listing not requested");
        std::thread::yield_now();
    }
    rt.invalidate(); settle(&mut rt);
    assert!(rt.find("connector-empty-note").is_some(), "keep the last drawn list until the current reading");
    assert!(rt.find("connector-older-name").is_none(), "do not publish the older, invalidated snapshot");
    release.send(()).unwrap();
    job247_connector_until(&mut rt, |s| !s.connectors.reading);
    assert!(rt.find("connector-fixture-name").is_some());
    assert!(rt.find("connector-older-name").is_some());
    assert_eq!(count.load(Ordering::Relaxed), 3, "one replacement read");

    let fresh_reader = || Arc::new(Reader::new(Box::new({
        let file = file.clone(); move |_| Some(job247_disk_listing(&file))
    }), Box::new(|| 100_000)));
    let fresh = job247_connector_window(cli.clone(), fresh_reader());
    assert!(fresh.find("connector-fixture-name").is_some());
    drop(fresh);
    click(&mut rt, "add-connector-undo");
    job247_connector_until(&mut rt, |s| s.connectors.add.busy.is_none() && !s.connectors.reading);
    assert!(!std::fs::read_to_string(&file).unwrap().contains("fixture: "));
    assert!(rt.find("connector-fixture-name").is_none());
    assert!(rt.find("connector-older-name").is_some());
    drop(rt);
    let fresh = job247_connector_window(cli, fresh_reader());
    assert!(fresh.find("connector-older-name").is_some());
    assert!(fresh.find("connector-fixture-name").is_none());
}

/// Only opening the page looks for the agents. The reading of the connectors after an Add does not ask again (F3913).
#[test]
fn an_add_does_not_look_for_the_agents_again() {
    let (_fake, mut rt) = drawn(&["claude"]);
    click(&mut rt, "add-connector-start");
    rt.update(|s, _| s.connectors.add.name = TextEdit::new("rea"));
    rt.state.connectors.add.value = TextEdit::new("npx -y rea-agents@6.3.0 mcp");
    click(&mut rt, "add-connector-add");
    answered(&mut rt);
    assert_eq!(label_of(&rt, "add-connector-result-claude").as_deref(), Some("Added"));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while rt.state.connectors.add.installed_job.is_pending() {
        assert!(std::time::Instant::now() < until, "a look for the agents never ended");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    rt.update(|s, _| { poll(s); });
    assert_eq!(rt.state.connectors.add.installed, Some(vec!["claude".to_owned()]), "the agents were looked for again");
}
