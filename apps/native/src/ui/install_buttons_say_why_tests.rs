//! INSTALL BUTTONS SAY WHY (`renderer/src/install-buttons-say-why.test.tsx`):
//! On Home, when Node.js is missing, the panel says so ("Node.js is not on this machine, so the Install buttons cannot
//! run.") and offers a button ("Get Node.js") even after another runtime has connected; while nothing is connected,
//! Home defers uninstalled agents behind a press ("N other(s) Locust can drive...") while keeping OpenCode and any
//! already-installed agent visible; and an uninstalled agent says "ready to install", never "not installed".
//!
//! Seven of Electron’s cases use `npmIsBundled: true` (its own binary running with `ELECTRON_RUN_AS_NODE=1`);
//! those do not apply to Native, which uses system npm. The ordinary-system-Node case in that group does apply.
use super::*;
use locust_core::agents::{Auth, Found, Probe};

fn runtime(id: &str, name: &str, connected: bool) -> Found {
    Found {
        id: id.into(),
        display_name: name.into(),
        installed: connected,
        version: connected.then(|| "1.0.0".into()),
        auth: if connected { Auth::Authenticated } else { Auth::Unknown },
        ready: connected,
        status: if connected { Probe::Ready } else { Probe::Missing },
        unsupported_note: None,
        through_cli: false,
        checking: false,
    }
}

fn draw_home(found: Vec<Found>, npm_missing: bool) -> rune::Runtime<State> {
    set_npm_stand_in(Some(!npm_missing));
    let mut s = State::default();
    s.home.folder_path = Some("/Users/someone/work".into());
    s.settings_panel.agents = Some(found);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = rune::Runtime::with_text(
        s,
        |s, cx| {
            // The ordinary root observes this from Cx on every view (main.rs).
            s.reduced_motion.set(cx.is_reduced_motion());
            crate::home_panel::home_view(s, &Palette::new(true))
        },
        (1215.0, 4000.0),
        rune::Env::new(true, 1.0),
        fonts,
    );
    rt.frame(0.0);
    rt
}

fn panel(connected: usize, npm_missing: bool) -> rune::Runtime<State> {
    let runtimes = vec![
        runtime("codex", "Codex", connected > 0),
        runtime("claude", "Claude Code", false),
        runtime("opencode", "OpenCode", false),
        runtime("cursor", "Cursor", false),
        runtime("copilot", "GitHub Copilot", false),
    ];
    draw_home(runtimes, npm_missing)
}

fn words(rt: &rune::Runtime<State>) -> String {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text.or(e.label))
        .collect::<Vec<_>>()
        .join("\n")
}

// ---- when Node.js is missing ------------------------------------------------------------------------------------

#[test]
fn renders_the_panel_at_all() {
    // case: renders the panel at all
    let rt = panel(0, true);
    assert!(words(&rt).contains("Install"), "{}", words(&rt));
}

#[test]
fn says_so_even_after_a_runtime_has_connected() {
    // case: says so even after a runtime has connected
    let rt = panel(1, true);
    let said = words(&rt);
    assert!(said.contains("Node.js is not on this machine"), "{said}");
    // Which ones: Electron's npm of its own runs them all (main/bundled-npm.ts), Native's makers' installers some.
    let whole = if cfg!(windows) { "Claude Code, OpenCode and GitHub Copilot need it to install." } else { "GitHub Copilot needs it to install." };
    assert!(said.contains(whole), "{said}");
}

#[test]
fn still_says_so_when_nothing_at_all_has_connected() {
    // case: still says so when nothing at all has connected
    // Electron's npm runs every Install, so it is said whenever there is none. Here it is said of the agents on screen
    // that need it: with nothing connected that is OpenCode alone, whose own installer needs no Node.js.
    let mut rt = panel(0, true);
    assert!(!words(&rt).contains("Node.js is not on this machine"), "{}", words(&rt));
    let opencode = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("agents-install-opencode")).expect("its Install");
    assert!(opencode.focusable, "and it can be pressed");
    // The rest are a press away, and one of them does need it.
    rt.update(|s, _| s.home.others_open = true);
    rt.frame(0.05);
    assert!(words(&rt).contains("Node.js is not on this machine. GitHub Copilot needs it to install."), "{}", words(&rt));
}

#[test]
fn says_nothing_about_node_when_npm_is_there() {
    // case: says nothing about Node when npm is there
    let rt = panel(1, false);
    assert!(!words(&rt).contains("Node.js is not on this machine"), "{}", words(&rt));
}

#[test]
fn says_none_of_it_on_a_machine_that_has_its_own_node() {
    // Electron: apps/desktop/src/renderer/src/install-buttons-say-why.test.tsx:155–159.
    // case: says none of it on a machine that has its own Node
    let rt = panel(1, false);
    let said = words(&rt);
    let install = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("agents-install-opencode"))
        .expect("the ordinary system-npm Home actually draws the Install row");
    assert!(install.focusable, "system npm keeps the Home Install button available");
    let elements = rt.elements();
    let has = |key| elements.iter().any(|e| !e.exiting && e.key.as_deref() == Some(key));
    assert!(!has("agents-nodejs-missing"), "system npm leaves no panel-level missing-Node receipt");
    assert!(!has("agents-install-npm-opencode"), "system npm leaves no row-level npm refusal");
    assert!(!said.contains("the copy of npm it carries"), "{said}");
    assert!(!said.contains("Node.js is not on this machine"), "{said}");
}

#[test]
fn offers_a_way_to_get_node_that_this_app_can_actually_open() {
    // case: offers a way to get Node that this app can actually open
    let mut rt = panel(1, true);
    assert!(words(&rt).contains("Get Node.js"), "{}", words(&rt));
    let btn = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("agents-get-nodejs"))
        .expect("Get Node.js button");
    assert_eq!(btn.role, "button");
    let (x, y) = rt.find("agents-get-nodejs").expect("Get Node.js coords");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.opened_links, vec!["https://nodejs.org"]);
}

// ---- what the cold first screen does not say yet ----------------------------------------------------------------

#[test]
fn offers_the_other_agents_behind_a_press_while_none_of_them_can_help() {
    // case: offers the other agents behind a press while none of them can help
    let mut rt = panel(0, false);
    let cold = words(&rt);
    assert!(cold.contains("Locust can drive"), "{cold}");
    assert!(!cold.contains("needs a Cursor account"), "{cold}");
    assert!(cold.contains("OpenCode"), "{cold}");
    assert!(cold.contains("no account needed"), "{cold}");

    // Pressing the deferred button reveals the other agents.
    let (x, y) = rt.find("home-agents-others").expect("deferred others button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    let need=rt.elements().into_iter().find(|e|e.key.as_deref()==Some("agents-home-need-cursor")).unwrap();
    assert_eq!(need.help.as_deref(), Some("ready to install · needs a Cursor account"));
    assert!(!words(&rt).contains("needs a Cursor account"), "FirstLaunch.tsx:758–779 keeps the detail on hover");
}

#[test]
fn offers_an_agent_nobody_has_added_yet_as_ready_to_install_never_as_not_installed() {
    // case: offers an agent nobody has added yet as ready to install, never as "not installed"
    let cold = words(&panel(0, false));
    assert!(cold.contains("ready to install"), "{cold}");
    assert!(!cold.to_ascii_lowercase().contains("not installed"), "{cold}");
    let warm = words(&panel(1, false));
    assert!(!warm.to_ascii_lowercase().contains("not installed"), "{warm}");
}

#[test]
fn shows_every_agent_again_the_moment_one_of_them_works() {
    // case: shows every agent again the moment one of them works
    let rt=panel(1,false);
    let warm=words(&rt);
    let need=rt.elements().into_iter().find(|e|e.key.as_deref()==Some("agents-home-need-cursor")).unwrap();
    assert_eq!(need.help.as_deref(), Some("ready to install · needs a Cursor account"));
    assert!(!warm.contains("needs a Cursor account"), "FirstLaunch.tsx:758–779 shows the state, not the account detail");
    assert!(!warm.contains("Locust can drive"), "{warm}");
}

/// FirstLaunch.tsx:808–826 and shell.css:6345–6349: Install is the row's last cell, on the name's own line.
#[test]
fn install_ends_the_row_it_belongs_to_and_adds_no_second_line() {
    let rt = panel(1, false);
    let at = |key: &str| {
        let e = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
        e.rect
    };
    for id in ["claude", "opencode"] {
        let (row, install, need) = (at(&format!("agents-row-{id}")), at(&format!("agents-install-{id}")), at(&format!("agents-home-need-{id}")));
        let middle = |r: [f32; 4]| r[1] + r[3] / 2.0;
        assert!((middle(install) - middle(need)).abs() < 1.0, "{id}: Install {install:?} on the line of {need:?}");
        assert!((row[0] + row[2] - install[0] - install[2] - 14.0).abs() < 1.0, "{id}: at the row's right edge, inside its padding: {install:?} in {row:?}");
        assert!(row[3] < 50.0, "{id}: one line high, not {}", row[3]);
    }
}

// ---- the deferral, on a machine that HAS some of them -----------------------------------------------------------

fn with_installed() -> rune::Runtime<State> {
    let mut codex = runtime("codex", "Codex", false);
    codex.installed = true;
    codex.status = Probe::ProbeFailed;
    let runtimes = vec![
        runtime("opencode", "OpenCode", false),
        codex,
        runtime("cursor", "Cursor", false),
        runtime("copilot", "GitHub Copilot", false),
    ];
    // Electron's fixture says the checking gave up: until then an agent may still answer, and nothing is put away.
    let mut rt = draw_home(runtimes, false);
    assert!(!words(&rt).contains("Locust can drive"), "FirstLaunch.tsx:607: not while one is still being asked");
    rt.update(|s, _| s.settings_panel.agents_gave_up = true);
    rt.frame(0.05);
    rt
}

#[test]
fn draws_the_installed_one_even_while_nothing_is_connected() {
    // case: draws the installed one even while nothing is connected
    let said = words(&with_installed());
    assert!(said.contains("Codex"), "{said}");
}

#[test]
fn still_defers_the_ones_that_are_only_products_you_could_buy() {
    // case: still defers the ones that are only products you could buy
    let said = words(&with_installed());
    assert!(said.contains("Locust can drive"), "{said}");
    assert!(!said.contains("Cursor"), "{said}");
}

#[test]
fn counts_only_what_it_actually_deferred() {
    // case: counts only what it actually deferred
    let said = words(&with_installed());
    assert!(said.contains("2 others Locust can drive"), "{said}");
}

#[test]
fn home_recommends_opencode_with_a_frame_and_keeps_other_installs_quiet() {
    let look = crate::look::controls::Look::new(true);
    for npm_missing in [false, true] {
        let mut rt = panel(1, npm_missing);
        let drawn = |rt: &rune::Runtime<State>, key: &str| {
            let nodes = rt.elements();
            let (index, button) = nodes.iter().enumerate()
                .find(|(_, e)| e.key.as_deref() == Some(key)).unwrap();
            let label = nodes.iter().find(|e| e.parent == Some(index) && e.text.as_deref() == Some("Install")).unwrap();
            (button.clone(), label.clone())
        };
        let (recommended, words) = drawn(&rt, "agents-install-opencode");
        let (quiet, quiet_words) = drawn(&rt, "agents-install-claude");
        assert_eq!(recommended.border, look.c("lime-border"));
        assert_eq!(recommended.fill, look.c("bg-control"));
        assert_eq!(words.text_color, Some(look.c("lime-text")));
        assert_eq!(quiet.border_width, 0.0);
        assert_eq!(quiet.fill.a, 0.0);
        assert!((quiet.rect[2] - quiet_words.rect[2]).abs() < 0.25);
        assert!(quiet.focusable, "both run their makers' own installers, npm or no npm");
        if !npm_missing {
            for _ in 0..20 { rt.frame(0.05); } // Home finds its own height first, which moves the row
            let (x, y) = rt.find("agents-install-claude").unwrap();
            rt.pointer_move(x, y);
            for _ in 0..20 { rt.frame(0.05); } // the ink crosses over
            let (_, hot_words) = drawn(&rt, "agents-install-claude");
            assert_eq!(hot_words.text_color, Some(look.c("text-name")));
        }
    }
}

#[test]
fn home_shows_the_active_install_as_a_status_and_vendor_download_as_quiet_text() {
    let mut rt = panel(1, false);
    let (release, hold) = std::sync::mpsc::channel::<()>();
    rt.update(|s, _| {
        s.agents_install.id = Some("opencode".into());
        s.agents_install_job.request(hold, |hold| {
            let _ = hold.recv();
            ("opencode".into(), Err(locust_core::agent_install::Failure {
                what: "Fixture ended".into(), next: String::new(), command: None, restart: false,
            }))
        });
    });
    for _ in 0..20 { rt.frame(0.05); } // the button's frame fades away
    let drawn = rt.elements();
    let find = |key| drawn.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap();
    let status = find("agents-install-opencode");
    assert_eq!(status.text.as_deref(), Some("Installing…"));
    assert_eq!(status.role, "status");
    assert!(!status.focusable && status.fill.a == 0.0 && status.border_width == 0.0);
    // Cursor's page installs another program now, except on Windows: there is its install line to copy instead.
    let (key, words) = if cfg!(windows) { ("agents-get-it-cursor", "Get it ↗") } else { ("agents-copy-line-cursor", "Copy install line") };
    let download = find(key);
    assert!(download.focusable && download.fill.a == 0.0 && download.border_width == 0.0);
    assert_eq!(download.label.as_deref(), Some(words));
    drop(release);
}

#[test]
fn job231_home_checking_and_missing_dots_keep_distinct_drawn_states() {
    let mut checking = runtime("codex", "Codex", false);
    checking.installed = true;
    checking.checking = true;
    checking.status = Probe::ProbeFailed;
    let mut rt = Box::new(draw_home(vec![checking, runtime("opencode","OpenCode",false)], false));
    let dot = |rt:&rune::Runtime<State>, key:&str| rt.elements().into_iter()
        .find(|e| !e.exiting&&e.key.as_deref()==Some(key)).unwrap();
    // FirstLaunch.tsx:749–779; shell.css:7622–7635.
    let waiting = dot(&rt,"agents-checking-dot-codex");
    assert_eq!([waiting.rect[2],waiting.rect[3]],[6.0,6.0]);
    let l=crate::look::controls::Look::new(true);
    assert_eq!(waiting.fill,l.c("text-muted"));
    assert!(waiting.loop_phase.is_some());
    assert!(rt.find("agents-home-need-codex").is_none());
    let missing=dot(&rt,"agents-missing-dot-opencode");
    assert_eq!(missing.fill,l.c("lime"));
    assert!(missing.loop_phase.is_none());
    let need=dot(&rt,"agents-home-need-opencode");
    assert_eq!(need.help.as_deref(),Some("ready to install · no account needed"));
    assert!(words(&rt).contains("ready to install"));
    rt.set_system_reduced_motion(true);
    rt.frame(0.016);
    // Rune retains the previous loop registration in ElementInfo (elements.rs:330–334),
    // but the reduced-motion policy samples a static pose. Test the drawn dot, not
    // whether this bookkeeping entry has been evicted.
    let resting = dot(&rt,"agents-checking-dot-codex");
    assert!(!resting.moving);
    for _ in 0..12 { rt.frame(0.1); }
    let later = dot(&rt,"agents-checking-dot-codex");
    assert!(!later.moving);
    assert_eq!(later.rect, resting.rect);
    assert_eq!(later.opacity, resting.opacity);
    assert_eq!(later.fill, resting.fill);
}
