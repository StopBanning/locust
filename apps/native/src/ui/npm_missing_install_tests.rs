//! The Install a NOT INSTALLED row offers while npm cannot be run (Electron Screens.tsx `npmMissing`, index.ts
//! `npmSeen`): pressed, it starts nothing, and the row says why in Electron's words, its line still there to copy. With
//! npm there, or never asked, it installs as before; and an install that finishes drops the remembered answer.
//!
//! The row is GitHub Copilot's, which has no installer but npm's; what the three with one of their makers' do is at the end.
use super::*;
use locust_core::agents::{Auth, Probe};
use locust_core::npm_check::NPM_MISSING;

fn window(npm: Option<bool>) -> rune::Runtime<State> {
    window_at(npm, 1100.0, false)
}

fn window_at(npm: Option<bool>, width: f32, whole_settings: bool) -> rune::Runtime<State> {
    window_of(("copilot", "GitHub Copilot"), npm, width, whole_settings)
}

fn window_of((id, name): (&str, &str), npm: Option<bool>, width: f32, whole_settings: bool) -> rune::Runtime<State> {
    NPM_STAND_IN.with(|c| c.set(npm));
    let mut s = State::default();
    s.settings_panel.agents = Some(vec![Found {
        id: id.into(),
        display_name: name.into(),
        installed: false,
        version: None,
        auth: Auth::NotApplicable,
        ready: false,
        status: Probe::Missing,
        unsupported_note: None,
        through_cli: false,
        checking: false,
    }]);
    if whole_settings {
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    }
    let view: fn(&State, &mut rune::Cx<State>) -> El = if whole_settings {
        |s, _| crate::settings_panel::view(s, &Palette::new(true))
    } else {
        |s, _| section(s, &Palette::new(true))
    };
    let mut rt = rune::Runtime::with_text(s, view, (width, 1400.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    settle(&mut rt);
    rt
}
fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..40 {
        rt.frame(0.016);
    }
}
fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}
/// Whether the row's Install can be reached (a greyed control cannot be focused).
fn install_offered(rt: &rune::Runtime<State>) -> bool {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("agents-install-copilot")).expect("an Install on the row").focusable
}
fn words(rt: &rune::Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join(" | ")
}

// apps/desktop/src/shared/a-first-run-names-no-terminal.test.ts:26
// case: shows the npm line only where the row has no working Install
#[test]
fn shows_the_npm_line_only_where_the_row_has_no_working_install() {
    // Screens.tsx:2434–2440 puts the manual command in the row only if there is no
    // working Install. Screens.tsx:2491–2506 draws the disabled button when npm is missing.
    for (npm, shows_command) in [(Some(true), false), (Some(false), true)] {
        let rt = window(npm);
        assert_eq!(install_offered(&rt), !shows_command);
        assert_eq!(rt.find("agents-copy-install-copilot").is_some(), shows_command);
        assert_eq!(words(&rt).contains("npm install -g @github/copilot"), shows_command);
    }
    NPM_STAND_IN.with(|c| c.set(None));
}

#[test]
fn an_install_npm_cannot_run_starts_nothing_and_says_why() {
    let mut rt = window(Some(false));
    assert!(words(&rt).contains(NPM_MISSING), "{}", words(&rt));
    assert!(!install_offered(&rt), "Install is greyed");
    press(&mut rt, "agents-install-copilot");
    assert!(rt.state.agents_install.id.is_none() && !rt.state.agents_install_job.is_pending(), "nothing was started");
    assert!(words(&rt).contains("npm install -g @github/copilot"), "the line is still there to run by hand: {}", words(&rt));
}

// Node.js was put in by hand: the answer from before it is not kept until a restart.
#[test]
fn check_again_and_the_node_page_both_ask_npm_again() {
    let mut rt = window(Some(false));
    press(&mut rt, "agents-check-again");
    assert_eq!(NPM_STAND_IN.with(|c| c.get()), None, "Check again drops what npm said");
    let mut rt = window(Some(false));
    press(&mut rt, "agents-get-nodejs");
    assert_eq!(rt.state.opened_links, [locust_core::published_links::NODE_LINK]);
    assert!(rt.state.agents_install.vendor_visit == VendorVisit::Opened, "coming back from its page asks everything again");
    NPM_STAND_IN.with(|c| c.set(None));
}

/// After one failed install the note went, and every next Install ran an npm that is not there.
#[cfg(not(windows))]
#[test]
fn a_failed_install_without_npm_still_knows_there_is_no_npm() {
    let mut rt = window_of(("opencode", "OpenCode"), Some(false), 1100.0, false);
    press(&mut rt, "agents-install-opencode");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.agents_install.outcome.is_none() && std::time::Instant::now() < until {
        rt.update(|s, _| { poll(s); });
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(rt.state.agents_install.outcome.as_ref().is_some_and(|(_, outcome)| outcome.is_err()));
    assert!(npm_missing(), "the next Install goes by the maker's own line again");
    NPM_STAND_IN.with(|c| c.set(None));
}

#[test]
fn with_npm_there_or_never_asked_install_runs_and_its_end_asks_npm_again() {
    for npm in [Some(true), None] {
        let mut rt = window(npm);
        assert!(!words(&rt).contains(NPM_MISSING));
        assert!(install_offered(&rt));
        press(&mut rt, "agents-install-copilot");
        assert_eq!(rt.state.agents_install.id.as_deref(), Some("copilot"));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while rt.state.agents_install.outcome.is_none() && std::time::Instant::now() < until {
            rt.update(|s, _| {
                poll(s);
            });
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(rt.state.agents_install.outcome.is_some(), "the install ended");
        assert_eq!(NPM_STAND_IN.with(|c| c.get()), None, "an install that finished drops what npm said");
    }
}

#[test]
fn disabled_install_buttons_show_electrons_reason_when_hovered() {
    let screens = include_str!("../../../desktop/src/renderer/src/components/Screens.tsx");
    let first_launch = include_str!("../../../desktop/src/renderer/src/components/FirstLaunch.tsx");
    let missing = "Node.js is not on this machine, and this installs through npm.";
    assert!(screens.contains(missing) && first_launch.contains(missing));
    assert!(screens.contains("Waiting for the ${installing} install to finish"));
    let mut rt = window(Some(true));
    let (release, hold) = std::sync::mpsc::channel::<()>();
    rt.update(|s, _| {
        s.agents_install.id = Some("codex".into());
        s.agents_install_job.request(hold, |hold| {
            let _ = hold.recv();
            ("codex".into(), Err(locust_core::agent_install::Failure {
                what: "Fixture ended".into(), next: String::new(), command: None, restart: false,
            }))
        });
    });
    for (npm, expected) in [(false, missing), (true, "Waiting for the codex install to finish")] {
        set_npm_stand_in(Some(npm));
        rt.invalidate();
        settle(&mut rt);
        assert!(!install_offered(&rt));
        let (x, y) = rt.find("agents-install-copilot").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(1.0);
        assert_eq!(rt.help_tooltip().map(|(text, _)| text), Some(expected));
        rt.pointer_leave();
        rt.frame(0.0);
    }
    drop(release);
    set_npm_stand_in(None);
}

#[test]
fn settings_install_paints_the_runtime_button_instead_of_the_generic_control() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let base = css.split_once("\n.lc-runtimecell__install {").unwrap().1.split_once('}').unwrap().0;
    let hover = css.split_once(".lc-runtimecell__install:hover:not(:disabled) {").unwrap().1.split_once('}').unwrap().0;
    let disabled = css.split_once(".lc-runtimecell__install:disabled {").unwrap().1.split_once('}').unwrap().0;
    assert!(base.contains("padding: 4px 12px;") && base.contains("background: var(--lc-bg-control);"));
    assert!(hover.contains("border-color: var(--lc-border-hover);"));
    assert!(disabled.contains("color: var(--lc-text-muted);"));
    let l = crate::look::controls::Look::new(true);
    for missing in [false, true] {
        let mut rt = window(Some(!missing));
        let key = "agents-install-copilot";
        let button = |rt: &rune::Runtime<State>| rt.elements().into_iter()
            .find(|e| e.key.as_deref() == Some(key)).unwrap();
        let ink = |rt: &rune::Runtime<State>| {
            let parent = button(rt).path;
            rt.elements().into_iter().find(|e| e.path.starts_with(&format!("{parent}/"))
                && e.text.as_deref() == Some("Install")).unwrap()
        };
        let at_rest = button(&rt);
        let label = ink(&rt);
        assert!((at_rest.rect[2] - label.rect[2] - 26.0).abs() < 0.25);
        assert!((at_rest.rect[3] - label.rect[3] - 10.0).abs() < 0.25);
        assert_eq!(at_rest.opacity, 1.0);
        assert_eq!(at_rest.fill, l.c("bg-control"));
        assert_eq!(at_rest.radius, l.t.px("radius-control"));
        assert_eq!(at_rest.border, l.c("border-control"));
        assert_eq!(at_rest.focusable, !missing);
        assert_eq!(label.text_color, Some(l.c(if missing { "text-muted" } else { "text-control-fg" })));
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert_eq!(button(&rt).border, l.c(if missing { "border-control" } else { "border-hover" }));
        assert_eq!(ink(&rt).text_color, Some(l.c(if missing { "text-muted" } else { "text-primary" })));
        let painted = rt.painted_fill(key).unwrap().premul(1.0);
        assert!(painted.into_iter().zip(l.c("bg-control").premul(1.0)).all(|(a, b)| (a-b).abs() < 0.002));
    }
    set_npm_stand_in(None);
}

#[test]
fn settings_places_install_beside_status_and_reports_progress_then_refusal() {
    for width in [1240.0, 947.0] {
        let mut rt = window_at(Some(true), width, true);
        let (release, hold) = std::sync::mpsc::channel();
        rt.update(|s, _| {
            s.agents_install.id = Some("copilot".into());
            s.agents_install.started = Some(std::time::Instant::now());
            s.agents_install_job.request(hold, |hold| {
                hold.recv().unwrap();
                ("copilot".into(), Err(locust_core::agent_install::Failure {
                    what: "npm could not reach the registry.".into(),
                    next: "Check this machine's connection and try again.".into(),
                    command: None, restart: false,
                }))
            });
        });
        let (wake, woke) = std::sync::mpsc::channel();
        rt.state.agents_install_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
        rt.settle_all();
        rt.frame(0.0);
        let all = rt.elements();
        let get = |key| all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap();
        let button = get("agents-install-copilot");
        let progress = get("agents-install-line-copilot");
        let tag = get("agents-status-copilot");
        assert_eq!(button.parent, tag.parent);
        assert!(button.rect[0] >= tag.rect[0] + tag.rect[2]);
        assert!(progress.rect[0] + progress.rect[2] <= tag.rect[0]);
        assert_eq!(progress.text.as_deref(), Some("0s · checking for npm…"));

        let (tick, ticked) = std::sync::mpsc::channel();
        rt.state.agents_install.clock.set_waker(std::sync::Arc::new(move || { let _ = tick.send(()); }));
        rt.update(|s, _| {
            s.agents_install.started = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(2));
            *s.agents_install.line.lock().unwrap() = "fetching @github/copilot".into();
            s.agents_install.clock.request((), |()| ());
        });
        ticked.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        rt.update(|s, _| { poll(s); });
        rt.frame(0.0);
        // The clock keeps running while the test does: a slow machine may read 3s or more here, never less than 2s.
        let said = words(&rt);
        let (before, _) = said.split_once("s · fetching @github/copilot").expect(&said);
        let secs: u64 = before.rsplit(|c: char| !c.is_ascii_digit()).next().unwrap().parse().unwrap();
        assert!((2..60).contains(&secs), "{said}");
        release.send(()).unwrap();
        woke.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        rt.update(|s, _| { poll(s); });
        rt.settle_all();
        rt.frame(0.0);
        assert!(!rt.state.agents_install.clock.is_pending());
        assert!(rt.find("agents-install-line-copilot").is_none());
        let all = rt.elements();
        let get = |key| all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap();
        let list = get("agents-settings-list");
        let refusal = get("agents-install-refusal");
        assert!(refusal.rect[1] >= list.rect[1] + list.rect[3]);
        assert_eq!(refusal.text.as_deref(), Some("npm could not reach the registry. Check this machine's connection and try again."));
    }
}

/// Runs nothing: keeps what it was asked to.
struct Kept(std::sync::Mutex<Vec<(String, Vec<String>)>>);
impl locust_core::agent_install::Run for Kept {
    fn run(&self, command: &str, args: &[String], on_line: &mut dyn FnMut(&str)) -> (Option<i32>, String) {
        self.0.lock().unwrap().push((command.to_owned(), args.to_vec()));
        on_line("Setting up Claude Code...");
        (Some(0), String::new())
    }
}

/// Electron installs with the npm it carries (main/bundled-npm.ts:1-20) where a computer has none. Here the maker's own
/// installer does it, so a newcomer's Install works there too, and nothing on the row sends them for Node.
#[cfg(not(windows))]
#[test]
fn with_no_npm_an_agent_whose_maker_has_an_installer_installs_all_the_same() {
    for (id, name) in [("claude", "Claude Code"), ("codex", "Codex CLI"), ("opencode", "OpenCode")] {
        let mut rt = window_of((id, name), Some(false), 1100.0, false);
        let key = format!("agents-install-{id}");
        let said = words(&rt);
        assert!(!said.contains("Node.js") && !said.contains("npm"), "{said}");
        assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(&key) && e.focusable), "{name}");
        // The line is there to read before it runs.
        let (x, y) = rt.find(&key).unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(1.0);
        let line = locust_core::agents::maker_line(id).unwrap();
        assert_eq!(rt.help_tooltip().unwrap().0, format!("Runs {name}\u{2019}s own installer: {line}"));

        let kept: &'static Kept = Box::leak(Box::new(Kept(Default::default())));
        struct Lent(&'static Kept);
        impl locust_core::agent_install::Run for Lent {
            fn run(&self, command: &str, args: &[String], on_line: &mut dyn FnMut(&str)) -> (Option<i32>, String) { self.0.run(command, args, on_line) }
        }
        let installer = locust_core::agent_install::Installer::new(std::sync::Arc::new(Lent(kept)), Box::new(|_| true), None, "macos");
        use_installer(Box::leak(Box::new(installer)));
        press(&mut rt, &key);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while rt.state.agents_install.outcome.is_none() && std::time::Instant::now() < until {
            rt.update(|s, _| { poll(s); });
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(rt.state.agents_install.outcome, Some((id.to_owned(), Ok(()))));
        assert_eq!(*kept.0.lock().unwrap(), [("bash".to_owned(), ["-o", "pipefail", "-c", line].map(str::to_owned).to_vec())]);
    }
    set_npm_stand_in(None);
}

#[test]
fn job233_install_output_is_bounded_disclosure_while_running_and_after_refusal() {
    use locust_core::agent_install::{Installer,Run};
    struct Held(std::sync::Mutex<std::sync::mpsc::Receiver<()>>);
    impl Run for Held {
        fn run(&self,_:&str,_:&[String],on_line:&mut dyn FnMut(&str))->(Option<i32>,String){
            for n in 0..503 {on_line(&format!("made-up-line-{n:03}"));}
            self.0.lock().unwrap().recv().unwrap();
            (Some(2),"made-up install refused".into())
        }
    }
    let (release,hold)=std::sync::mpsc::channel();
    let installer=Box::leak(Box::new(Installer::new(std::sync::Arc::new(Held(std::sync::Mutex::new(hold))),Box::new(|_|false),None,"macos")));
    use_installer(installer);
    NPM_STAND_IN.with(|c|c.set(Some(true)));
    let mut s=State::default();
    s.home.others_open=true;
    s.settings_panel.agents=Some(vec![Found{id:"opencode".into(),display_name:"OpenCode".into(),installed:false,version:None,auth:Auth::NotApplicable,ready:false,status:Probe::Missing,unsupported_note:None,through_cli:false,checking:false}]);
    let mut rt=Box::new(rune::Runtime::with_text(s,|s,_|home_section(s,&Palette::new(true)),(1220.0,1400.0),rune::Env::new(true,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    settle(&mut rt);
    press(&mut rt,"agents-install-opencode");
    let deadline=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while rt.state.agents_install.shown_log.len()<500 && std::time::Instant::now()<deadline {
        rt.update(|s,_|{poll(s);});
        std::thread::yield_now();
    }
    settle(&mut rt);
    assert_eq!(rt.state.agents_install.shown_log.len(),500);
    press(&mut rt,"agents-install-output-toggle-opencode");
    settle(&mut rt);
    let drawn=words(&rt);
    assert!(rt.find("agents-install-output-opencode").is_some(),"{drawn}");
    assert!(drawn.contains("made-up-line-003")&&drawn.contains("made-up-line-502"));
    assert!(!drawn.contains("made-up-line-000"));
    press(&mut rt,"agents-install-output-toggle-opencode");
    settle(&mut rt);
    assert!(rt.find("agents-install-output-opencode").is_none());
    release.send(()).unwrap();
    while rt.state.agents_install.outcome.is_none() && std::time::Instant::now()<deadline {
        rt.update(|s,_|{poll(s);});
        std::thread::yield_now();
    }
    settle(&mut rt);
    assert!(rt.state.agents_install.outcome.as_ref().is_some_and(|(_,result)|result.is_err()));
    press(&mut rt,"agents-install-output-toggle-opencode");
    settle(&mut rt);
    assert!(words(&rt).contains("made-up-line-502"));
    INSTALL_STAND_IN.with(|c|c.set(None));
    NPM_STAND_IN.with(|c|c.set(None));
}

/// Cursor's own program is installed by a line run in a terminal: the button says it was copied, and coming back from
/// the terminal looks for the agent again, as coming back from a download page does.
#[cfg(not(windows))]
#[test]
fn copying_cursors_install_line_says_so_and_looks_again_afterwards() {
    let key = "agents-copy-line-cursor";
    let line = agents::by_hand_line("cursor").unwrap();
    for on_home in [false, true] {
        let mut rt = window_of(("cursor", "Cursor"), None, 1100.0, false);
        if on_home {
            // Home keeps an agent that is not installed behind its own line until that is opened.
            rt.state.home.others_open = true;
            rt = rune::Runtime::with_text(rt.state, |s: &State, _| home_section(s, &Palette::new(true)), (1100.0, 1400.0),
                rune::Env::new(true, 1.0), rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
            settle(&mut rt);
        }
        let board = rune::clipboard::memory();
        rt.use_clipboard(&board);
        assert!(!words(&rt).contains("Copied"));
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no copy button, on Home: {on_home}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..3 { rt.frame(0.016); }
        assert_eq!(board.text().as_deref().map(String::as_str), Some(line));
        assert!(words(&rt).contains("Copied"), "on Home: {on_home}: {}", words(&rt));
        assert!(rt.state.agents_install.vendor_visit == VendorVisit::Opened, "on Home: {on_home}");
    }
}
