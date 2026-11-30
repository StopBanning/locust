//! Home's folded "Connected accounts" line: how many are ready and whose marks it draws (FirstLaunch.tsx). Electron has
//! no test for this line; these measure what its code decides. Each row's `connected` is
//! `runtimeIsUsable(runtime) && integrationOf(runtime.id) !== 'planned'` ("the SAME question the rail footer asks"),
//! the count is `connectedRuntimeCount(runtimes)`, the marks are `shown.filter((row) => row.connected)`, and `shown`
//! leaves the planned rows out, so an installed Gemini (planned, ready from its version alone) is neither counted nor
//! drawn. On 29 Nov Rust's Home said "9 ready" beside Electron's "8 ready", the ninth mark Gemini's star.
use super::{home_agents, Palette, State};
use locust_core::agents::{Auth, Found, Probe};

fn agent(id: &str, ready: bool, status: Probe) -> Found {
    Found {
        id: id.into(),
        display_name: id.into(),
        installed: true,
        version: Some("1.0.0".into()),
        auth: Auth::Authenticated,
        ready,
        status,
        unsupported_note: None,
        through_cli: false,
        checking: false,
    }
}

fn home(found: Vec<Found>) -> rune::Runtime<State> {
    let mut state = State::default();
    state.settings_panel.agents = Some(found);
    let mut rt = rune::Runtime::new(state, |s, _| home_agents(s, &Palette::new(true)), (900.0, 200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn words(rt: &rune::Runtime<State>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

fn marks(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.key.and_then(|k| k.strip_prefix("home-agents-mark-").map(str::to_owned)))
        .collect()
}

/// The 29 Nov machine: eight agents Electron counts and an installed Gemini, which probes ready from its version.
const EIGHT: [&str; 8] = ["codex", "claude", "cursor", "opencode", "copilot", "muse", "antigravity", "apple"];

#[test]
fn home_counts_and_marks_only_the_agents_electron_counts_never_a_planned_gemini() {
    let mut found: Vec<Found> = EIGHT.iter().map(|id| agent(id, true, Probe::Ready)).collect();
    found.push(agent("gemini", true, Probe::Ready));
    let rt = home(found);
    assert_eq!(words(&rt, "home-agents-ready").as_deref(), Some("8 ready"));
    assert_eq!(marks(&rt), EIGHT.map(str::to_owned).to_vec(), "the marks are the counted agents, in discovery's order");
}

#[test]
fn with_a_team_a_checking_agent_whose_probe_says_ready_is_not_marked_until_its_status_is_ready() {
    // `connected` is runtimeIsUsable: `runtime.ready && runtime.status === 'ready'`, and the marks are
    // `shown.filter((row) => row.connected)`. With a team the line folds while an agent is still being checked; a Codex
    // whose probe answered ready but whose status is not yet ready is in `shown`, not `connected`: no mark, not counted.
    let mut codex = agent("codex", true, Probe::Unknown);
    codex.checking = true;
    let mut state = State::default();
    state.teammates = vec![super::Teammate {
        id: "tm_wren".into(),
        name: "Wren".into(),
        role: "Code & Migrations".into(),
        runtime: Some("codex".into()),
        model: None,
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    }];
    state.settings_panel.agents = Some(vec![codex, agent("claude", true, Probe::Ready), agent("cursor", true, Probe::Ready)]);
    let mut rt = rune::Runtime::new(state, |s, _| home_agents(s, &Palette::new(true)), (900.0, 200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(words(&rt, "home-agents-ready").as_deref(), Some("2 ready"));
    assert_eq!(marks(&rt), vec!["claude".to_owned(), "cursor".to_owned()]);
}

#[test]
fn home_defers_the_others_while_nothing_electron_counts_is_connected() {
    // FirstLaunch.tsx `deferOthers = connected === 0 && !checkingAny && ...`, its `connected` connectedRuntimeCount: a
    // Gemini ready from its version and a Codex whose probe says ready but whose status went offline count as none.
    use crate::agents_section::home_should_defer;
    let none = [agent("codex", true, Probe::Offline), agent("gemini", true, Probe::Ready)];
    assert!(home_should_defer(&none, false, false));
    assert!(!home_should_defer(&[agent("codex", true, Probe::Ready)], false, false));
}

#[test]
fn home_says_the_same_number_as_the_sidebar_foot() {
    // FirstLaunch.tsx: "so the two numbers on this screen cannot disagree" -- both read connectedRuntimeCount.
    let found = vec![agent("codex", true, Probe::Ready), agent("gemini", true, Probe::Ready), agent("antigravity", true, Probe::Ready)];
    let rt = home(found.clone());
    assert_eq!(words(&rt, "home-agents-ready").as_deref(), Some("2 ready"));
    assert_eq!(locust_core::agents::connected_count(&found), 2);
}

#[test]
fn an_agent_that_is_not_installed_is_never_named_as_being_checked() {
    // FirstLaunch.tsx:517 `checkingAny = shown.some((row) => row.runtime.installed && row.status.tag === 'CHECKING' && ...)`:
    // with a team the line folds; a probe still running for an agent that is not installed is not named on it, while
    // the same agent installed is ("· checking cursor").
    let folded = |cursor: Found| {
        let mut state = State::default();
        state.teammates = vec![super::Teammate {
            id: "tm_wren".into(),
            name: "Wren".into(),
            role: "Code & Migrations".into(),
            runtime: Some("claude".into()),
            model: None,
            account: None,
            busy: false,
            runs_in: "ask".into(),
            folder: None,
        }];
        state.settings_panel.agents = Some(vec![agent("claude", true, Probe::Ready), agent("codex", true, Probe::Ready), cursor]);
        let mut rt = rune::Runtime::new(state, |s, _| home_agents(s, &Palette::new(true)), (900.0, 200.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join(" ")
    };
    let mut cursor = agent("cursor", false, Probe::Unknown);
    cursor.checking = true;
    let installed = folded(cursor.clone());
    assert!(installed.contains("2 ready") && installed.contains("checking cursor"), "{installed}");
    cursor.installed = false;
    let absent = folded(cursor);
    assert!(absent.contains("2 ready") && !absent.contains("checking"), "{absent}");
}
