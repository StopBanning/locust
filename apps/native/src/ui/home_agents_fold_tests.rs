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
    // FirstLaunch.tsx:702–704: the expanded head is also Connected accounts,
    // and the Settings lede is not in Home (Screens.tsx:2344–2346).
    assert!(rt.find("home-agents-expanded-head").is_some());
    assert!(rt.find("agents-row-codex").is_some());
    assert!(rt.find("home-agents-show-all").is_none());
    assert!(shown(&rt).contains("Connected accounts"));
    assert!(!shown(&rt).contains("Each AI agent starts with this"));
}

#[test]
fn an_installed_agent_that_needs_its_sign_in_keeps_the_whole_list_open() {
    let rt = home(vec![agent("codex", "Codex CLI", true, true), agent("claude", "Claude Code", true, false)]);
    let said = shown(&rt);
    // FirstLaunch.tsx:702–704,789: both head forms share their label,
    // and the sign-in row, not a Settings lede, proves the list stays open.
    assert!(said.contains("Connected accounts"), "{said}");
    assert!(!said.contains("Each AI agent starts with this"), "{said}");
    assert!(rt.find("home-agents-expanded-head").is_some());
    assert!(rt.find("agents-sign-in-claude").is_some());
    assert!(rt.find("home-agents-show-all").is_none());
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

// case: apps/desktop/src/renderer/src/components/FirstLaunch.tsx:749-755,782-789; shell.css:6323-6372
#[test]
fn job154_home_draws_a_two_column_raised_agents_card_and_spans_the_odd_last_cell() {
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let block = |selector: &str| CSS.split_once(&format!("{selector} {{")).unwrap().1.split_once('}').unwrap().0;
    let property = |rule: &'static str, name: &str| {
        rule.split_once(&format!("  {name}: ")).unwrap().1.split_once(';').unwrap().0
    };
    let token = |s: &'static str| s.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap();
    let px = |s: &str| s.trim_end_matches("px").parse::<f32>().unwrap();
    let panel_rule = block(".lc-runtimepanel");
    let cell_rule = block(".lc-runtimecell");
    let panel_border = property(panel_rule, "border").split_whitespace().collect::<Vec<_>>();
    let seam = property(block(".lc-runtimepanel > .lc-runtimecell:nth-child(2n)"), "border-left").split_whitespace().collect::<Vec<_>>();
    let close = |got: f32, want: f32| assert!((got - want).abs() < 0.6, "got {got}, want {want}");
    assert_eq!(property(panel_rule, "grid-template-columns"), "repeat(2, minmax(0, 1fr))");
    assert_eq!(property(block(".lc-runtimepanel > .lc-runtimecell:last-child:nth-child(2n + 1)"), "grid-column"), "1 / -1");
    for dark in [true, false] {
        let mut s = home(vec![agent("codex", "Codex CLI", true, true), agent("claude", "Claude Code", true, true),
            agent("cursor", "Cursor Agent", true, false)]).state;
        s.home.agents_open = true;
        let mut rt = rune::Runtime::new(s, |s, cx| home_view(s, &Palette::new(cx.system_dark())),
            (1215.0, 1600.0), rune::Env::new(dark, 1.0));
        rt.frame(0.0);
        rt.frame(0.05);
        let nodes = rt.elements();
        let find = |key: &str| nodes.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap();
        let panel = find("home-agents-card");
        let mut pair = [find("agents-row-codex"), find("agents-row-claude")];
        pair.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
        let [first, second] = pair;
        let tokens = crate::look::tokens(dark);
        let edge = px(panel_border[0]);
        assert_eq!(panel.fill, tokens.color(token(property(panel_rule, "background"))));
        close(panel.border_width, edge);
        assert_eq!(panel.border, tokens.color(token(panel_border[2])));
        close(panel.radius, tokens.px(token(property(panel_rule, "border-radius"))));
        close(first.rect[0], panel.rect[0] + edge);
        close(first.rect[1], panel.rect[1] + edge);
        close(first.rect[1], second.rect[1]);
        close(first.rect[2], second.rect[2]);
        close(second.rect[0], first.rect[0] + first.rect[2]);
        close(first.rect[3], px(property(cell_rule, "min-height")));
        close(first.border_width, 0.0);
        close(second.border_width, px(seam[0]));
        assert_eq!(second.border, tokens.color(token(seam[2])));
        let padding = property(cell_rule, "padding").split_whitespace().collect::<Vec<_>>();
        let dot = |cell: &rune::ElementInfo| {
            let id = cell.key.as_deref().unwrap().strip_prefix("agents-row-").unwrap();
            find(&format!("agents-ready-dot-{id}"))
        };
        close(dot(first).rect[0] - first.rect[0], px(padding[1]));
        close(dot(second).rect[0] - second.rect[0], px(padding[1]) + px(seam[0]));
        close(dot(first).rect[1] + dot(first).rect[3] / 2.0, first.rect[1] + first.rect[3] / 2.0);
        let odd = find("agents-row-cursor");
        close(odd.rect[0], first.rect[0]);
        close(odd.rect[1], first.rect[1] + first.rect[3]);
        close(odd.rect[2], panel.rect[2] - edge * 2.0);
        close(odd.border_width, px(seam[0]));
        assert_eq!(odd.border, tokens.color(token(seam[2])));
        assert!(rt.find("agents-sign-in-cursor").is_some(), "the grid does not detach the working action");
        let state = nodes.iter().find(|e| e.path.starts_with(&(odd.path.clone() + "/"))
            && e.text.as_deref() == Some("not signed in")).expect("FirstLaunch.tsx:737–738,770–779 uses a compact state");
        assert!(state.help.as_deref().is_some_and(|said| said.starts_with("not signed in · installed")));
        assert!(!nodes.iter().any(|e| e.path.starts_with(&(odd.path.clone() + "/")) && e.text.as_deref() == Some("SIGN IN")));
    }
}

#[test]
fn render_job154_home_ready_reference() {
    let Some(dir) = std::env::var_os("LOCUST_JOB154_RUST_PICTURES").map(std::path::PathBuf::from) else { return };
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
    for theme in ["dark", "light"] {
        let spec = rune::tooling::AppSpec {
            fonts: crate::look::FONTS, families: crate::look::FAMILIES,
            ..rune::tooling::AppSpec::new("Home agents card reference", (1215.0, 900.0), state, crate::view)
        };
        let img = dir.join(format!("home-ready-{theme}.png"));
        let args = ["--snap", img.to_str().unwrap(), "--crop", "home-agents-card", "--theme", theme, "--at", "0.2", "--scale", "1"];
        rune::tooling::headless(rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING),
            rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
    }
}

// Electron 3f8b2e0b2: FirstLaunch.tsx:749–755,782–789; shell.css:6335–6361.
// The first TWO cells suppress border-top. The top and left strokes must be
// read separately; a maximum border width cannot distinguish them.
#[test]
fn only_later_home_runtime_cells_paint_a_top_edge() {
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let block = |selector: &str| CSS.split_once(&format!("\n{selector} {{")).unwrap().1.split('}').next().unwrap();
    let top = |rule: &str| rule.split_once("border-top: ").unwrap().1
        .split(|c: char| c == ';' || c.is_whitespace()).next().unwrap()
        .trim_end_matches("px").parse::<f32>().unwrap();
    let first_top = top(block(".lc-runtimecell:first-child,\n.lc-runtimecell:nth-child(2)"));
    let next_top = top(block(".lc-runtimecell"));
    for dark in [true, false] {
        let mut s = home(vec![agent("codex", "Codex CLI", true, true), agent("claude", "Claude Code", true, true),
            agent("cursor", "Cursor Agent", true, false)]).state;
        s.home.agents_open = true;
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let mut rt = rune::Runtime::with_text(s, |s, cx| home_view(s, &Palette::new(cx.system_dark())),
            (1215.0, 1600.0), rune::Env::new(dark, 1.0), fonts);
        rt.frame(0.0);
        rt.frame(0.05);
        let nodes = rt.elements();
        let mut cells: Vec<_> = nodes.iter().filter(|e| !e.exiting && e.key.as_deref()
            .is_some_and(|key| ["agents-row-codex","agents-row-claude","agents-row-cursor"].contains(&key))).collect();
        cells.sort_by(|a,b| a.rect[1].total_cmp(&b.rect[1]).then(a.rect[0].total_cmp(&b.rect[0])));
        assert_eq!(cells.len(), 3);
        assert_eq!(cells[0].rect[1], cells[1].rect[1]);
        assert!(cells[2].rect[1] > cells[1].rect[1]);
        for (i, cell) in cells.into_iter().enumerate() {
            let edges = rt.instances.iter().find(|instance| instance.params[1] == rune::render::KIND_RECT
                && instance.params[0] > 0.0 && instance.rect.iter().zip(cell.rect).all(|(a,b)| (*a-b).abs() <= 1.0)
                && instance.border[3] > 0.0).map(|instance| instance.uv).unwrap_or([0.0; 4]);
            assert_eq!(edges[0], if i < 2 { first_top } else { next_top },
                "runtime cell {} top edge follows Electron", i + 1);
            assert_eq!(edges[3], if i == 1 { next_top } else { 0.0 },
                "only the right cell has a left divider: cell {}, rect {:?}, drawn sides {:?}", i + 1, cell.rect, edges);
        }
    }
}

#[test]
fn job256_s10_home_does_not_call_an_installed_signed_out_cli_uninstalled() {
    let rt = Box::new(home(vec![agent("claude", "Claude Code", true, false), agent("codex", "Codex CLI", false, false)]));
    assert!(rt.find("agents-sign-in-claude").is_some());
    let head = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("agents-head-note")).unwrap();
    assert_eq!(head.text.as_deref(), Some("1 on this machine · none ready"));
    assert!(!shown(&rt).contains("none installed yet"));
}
