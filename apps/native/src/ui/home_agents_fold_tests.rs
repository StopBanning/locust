//! FirstLaunch.tsx's folded accounts line, drawn headless: with a team and every installed agent ready, Home's accounts
//! are one line, and Show all opens the list again.
use super::*;
use locust_core::agents::{Auth, Found, Probe};

fn agent(id: &str, name: &str, installed: bool, ready: bool) -> Found {
    Found { id: id.into(), display_name: name.into(), installed, version: None, auth: if ready { Auth::Authenticated } else { Auth::Unknown }, ready,
        status: if ready { Probe::Ready } else if installed { Probe::AuthRequired } else { Probe::Missing }, unsupported_note: None, through_cli: false, checking: false }
}

fn home(found: Vec<Found>) -> rune::Runtime<State> {
    let mut s = State::default();
    crate::team_scene(&mut s);
    // Home is drawn only on the Home page; its presses check that they are still there (home_panel.rs).
    crate::pages::show(&mut s, crate::pages::Page::Home);
    s.settings_panel.agents = Some(found);
    let mut rt = rune::Runtime::new(s, |s, _| home_view(s, &Palette::new(true)), (1215.0, 1600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn shown(rt: &rune::Runtime<State>) -> String {
    rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

#[test]
fn with_a_team_and_every_installed_agent_ready_the_accounts_are_one_line() {
    let rt = home(vec![agent("codex", "Codex CLI", true, true), agent("claude", "Claude Code", true, true), agent("cursor", "Cursor Agent", false, false)]);
    let said = shown(&rt);
    assert!(said.contains("Connected accounts"), "{said}");
    assert!(said.contains("2 ready"), "{said}");
    assert!(!said.contains(&format!("Each AI agent starts with this {}", locust_core::machine_words::this_machine().computer)), "the whole list is folded: {said}");
    assert!(rt.find("home-agents-show-all").is_some());
}

#[test]
fn show_all_opens_the_whole_list_again() {
    let mut rt = home(vec![agent("codex", "Codex CLI", true, true)]);
    let (x, y) = rt.find("home-agents-show-all").expect("Show all");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.state.home.agents_open);
    assert!(shown(&rt).contains(&format!("Each AI agent starts with this {}", locust_core::machine_words::this_machine().computer)));
}

#[test]
fn an_installed_agent_that_needs_its_sign_in_keeps_the_whole_list_open() {
    let said = shown(&home(vec![agent("codex", "Codex CLI", true, true), agent("claude", "Claude Code", true, false)]));
    assert!(!said.contains("Connected accounts"), "{said}");
    assert!(said.contains(&format!("Each AI agent starts with this {}", locust_core::machine_words::this_machine().computer)), "{said}");
}

// case: FirstLaunch.tsx:309,782-789; shell.css:6404-6408,7637-7639 — Home only offers first sign-in.
#[test]
fn job153_home_shows_ready_with_short_version_but_only_signed_out_agents_can_sign_in() {
    const HOME: &str = include_str!("../../../desktop/src/renderer/src/components/FirstLaunch.tsx");
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    assert!(HOME.contains("Ready · ${shortVersion(runtime.version)}") && HOME.contains("<SignInButton runtime={runtime.id} />"));
    let mut codex = agent("codex", "Codex CLI", true, true);
    codex.version = Some("1.0.0-aBc123".into());
    let mut open = agent("opencode", "OpenCode", true, true);
    open.auth = Auth::NotApplicable;
    let rt = home(vec![codex, open, agent("claude", "Claude Code", true, false)]);
    let read = |id: &str| rt.elements().into_iter().filter(|e| e.path.contains(&format!("/agents-row-{id}/"))).filter_map(|e| e.text).collect::<Vec<_>>();
    let ready = read("codex");
    assert!(!ready.iter().any(|s| s == "Sign in again"), "Home is FirstLaunch, not Settings: {ready:?}");
    assert!(ready.iter().any(|s| s == "Ready · 1.0.0"), "{ready:?}");
    assert!(!ready.iter().any(|s| s == "1.0.0-aBc123" || s == "READY"), "say the version once: {ready:?}");
    assert!(read("opencode").iter().any(|s| s == "Ready"), "no version is simply Ready");
    let version = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("agents-ready-version-codex")).unwrap();
    let css = CSS.split_once(".lc-runtimecell.is-ready .lc-runtimecell__version {").unwrap().1;
    let ink = css.split_once("color: var(--lc-").unwrap().1.split_once(')').unwrap().0;
    assert_eq!(version.text_color, Some(crate::look::tokens(true).color(ink)));
    assert!(rt.find("agents-sign-in-claude").is_some(), "the Home call site keeps plain Sign in");
}

#[test]
fn render_job153_home_reference() {
    let Some(dir) = std::env::var_os("LOCUST_JOB153_RUST_PICTURES").map(std::path::PathBuf::from) else { return };
    let state = || {
        let mut s = State::default();
        crate::pages::show(&mut s, crate::pages::Page::Home);
        let mut codex = agent("codex", "Codex CLI", true, true);
        codex.version = Some("1.0.0".into());
        let mut claude = agent("claude", "Claude Code", true, false);
        claude.version = Some("1.0.0".into());
        s.settings_panel.agents = Some(vec![codex, claude]);
        s.home.agents_open = true;
        s
    };
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("FirstLaunch agent evidence", (1215.0, 900.0), state,
            |s, cx| home_view(s, &Palette::new(cx.system_dark())))
    };
    let img = dir.join("signin-home.png");
    let args = ["--snap", img.to_str().unwrap(), "--crop", "agents-row-codex", "--theme", "dark", "--at", "0.2", "--scale", "1"];
    rune::tooling::headless(rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING),
        rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}
