use super::*;
use crate::boot_view::BootPre;
use rune::{Env, Runtime};

fn receipt(phase: BootPhase) -> BootView {
    let answered = phase != BootPhase::Probing;
    BootView {
        phase,
        preamble: vec![BootPre { key: "locust".into(), value: "0.1.0 · darwin".into(), tag: None, tone: "lime" }],
        rows: vec![
            BootRow {
                bin: "codex".into(), product: "Codex".into(), started_at: 0,
                result: answered.then(|| "ready · 0.50.0".into()),
                tone: if answered { "ready" } else { "pending" },
                elapsed: "6.1s".into(), stalled: !answered,
            },
            BootRow {
                bin: "claude".into(), product: "Claude Code".into(), started_at: 0,
                result: Some("ready to install".into()), tone: "missing", elapsed: "0.2s".into(), stalled: false,
            },
            BootRow {
                bin: "opencode".into(), product: "OpenCode".into(), started_at: 0, result: Some("ready".into()),
                tone: "ready", elapsed: "0.1s".into(), stalled: false,
            },
        ],
        progress: "checking 2 of 3 AI agents ".into(),
        summary: if answered {
            "2 ready · 1 needs you · nothing pooled, proxied, or sent anywhere you have not connected".into()
        } else {
            String::new()
        },
        all_answered: answered,
    }
}

fn preview(phase: BootPhase, tube: &str, reduced: bool) -> State {
    let mut s = State::default();
    s.appearance = Some(true);
    crate::pages::show(&mut s, crate::pages::Page::Boot);
    s.home.boot_view = Some(receipt(phase));
    s.settings_panel.settings.tube = tube.into();
    s.reduced_motion.set(reduced);
    s
}

fn window(phase: BootPhase, tube: &str, reduced: bool) -> Runtime<State> {
    let mut rt = Runtime::new(preview(phase, tube, reduced), |s, _| {
        super::super::boot_view_ui(s, &Palette::new(true))
    }, (820.0, 580.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn words(rt: &Runtime<State>, said: &str) -> bool {
    rt.elements().iter().any(|item| item.text.as_deref() == Some(said))
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key}")).rect
}

// No named Electron case: BootScreen.tsx:129–174, shell.css:19296–19337,19417–19459,19762–19776.
#[test]
fn the_existing_boot_mount_draws_the_monitor_and_not_first_launch_choices() {
    let rt = window(BootPhase::Settled, "off", true);
    assert_eq!(rect(&rt, "boot-bezel")[2..], [758.0, 534.0]);
    assert_eq!(rect(&rt, "boot-glass")[2..], [724.0, 500.0]);
    assert_eq!(rect(&rt, "boot-mark")[2], 158.0);
    assert_eq!(rect(&rt, "boot-wordmark")[2], 286.0);
    assert_eq!(rect(&rt, "boot-led")[2..], [5.0, 5.0]);
    assert!(!words(&rt, "Continue"));
    assert!(!words(&rt, "Connected accounts"));
}

// case: gives every row flex: none, so max-height is not overruled by flex-shrink
#[test]
fn the_probe_rows_keep_their_height_when_the_log_is_too_long_to_fit() {
    let mut rt = window(BootPhase::Probing, "off", true);
    fill_log(&mut rt);
    assert_eq!(rect(&rt, "boot-row-row-21")[3], 20.0);
    assert_eq!(rect(&rt, "boot-row-row-22")[3], 20.0);
}

fn fill_log(rt: &mut Runtime<State>) {
    rt.update(|s, _| {
        let view = s.home.boot_view.as_mut().unwrap();
        let row = view.rows[0].clone();
        view.rows = (0..24).map(|i| BootRow { bin: format!("row-{i}"), ..row.clone() }).collect();
    });
    rt.frame(0.0);
}

// case: scrolls the terminal and does not clip it
#[test]
fn the_terminal_scrolls_to_the_latest_line() {
    let mut rt = window(BootPhase::Probing, "off", true);
    fill_log(&mut rt);
    assert_eq!(rt.scroll_at_bottom("boot-terminal"), Some(true));
    assert!(rect(&rt, "boot-row-row-23")[1] < rect(&rt, "boot-glass")[1] + 500.0);
}

// case: centres the settled table rather than leaving it hanging from the top
#[test]
fn the_settled_table_is_centered_inside_the_terminal() {
    let rt = window(BootPhase::Settled, "off", true);
    let terminal = rect(&rt, "boot-terminal");
    let first = rect(&rt, "boot-row-codex");
    let summary = rect(&rt, "boot-summary");
    let above = first[1] - terminal[1];
    let below = terminal[1] + terminal[3] - summary[1] - summary[3];
    assert!(above > 16.0, "{above} is more than the padding");
    assert!((above - below + 4.0).abs() < 1.0, "centred with 16 above and 20 below: {above}, {below}");
    assert!(words(&rt, "ready · 0.50.0"));
    assert!(!words(&rt, "--version"));
    assert!(!words(&rt, "0.1.0 · darwin"));
}

// case: stops every infinite animation when the screen dissolves
#[test]
fn the_dissolving_monitor_keeps_no_periodic_wake() {
    assert!(moving_tube(false, BootPhase::Settled));
    assert!(!moving_tube(false, BootPhase::Dissolving));
    let mut rt = window(BootPhase::Dissolving, "full", false);
    rt.frame(1.0);
    assert_eq!(rt.wake_deadline(), None);
}

// case: makes reduced motion instant, not absent
#[test]
fn reduced_motion_keeps_the_settled_receipt_without_periodic_frames() {
    let mut rt = window(BootPhase::Probing, "full", true);
    assert!(words(&rt, "still waiting · 6.1s"));
    rt.update(|s, _| s.home.boot_view = Some(receipt(BootPhase::Settled)));
    rt.frame(0.0);
    assert!(words(&rt, "Codex"));
    assert!(words(&rt, "ready to install"));
    assert!(!words(&rt, "still waiting · 6.1s"));
    assert_eq!(rt.wake_deadline(), None);
}

// case: does not let an absence shine
#[test]
fn a_missing_runtime_gets_only_the_neutral_dot() {
    let rt = window(BootPhase::Settled, "off", true);
    let elements = rt.elements();
    let dot = elements.iter().find(|item| item.key.as_deref() == Some("boot-dot-claude")).unwrap();
    assert_eq!(dot.fill, Look::new(true).c("neutral"));
    assert_eq!(dot.rect[2..], [6.0, 6.0]);
    let name = rect(&rt, "boot-name-claude");
    // Width-zero prompt still leaves a gap on each side, shell.css:19562–19566,19623–19629.
    assert_eq!(name[0] - dot.rect[0] - dot.rect[2], 16.0);
}

// No named Electron case: the three effect settings in shell.css:19340–19407.
#[test]
fn turn_off_the_tube_keeps_status_and_removes_decorations() {
    for (tube, scan, glare) in [("off", false, false), ("subtle", true, false), ("full", true, true)] {
        let rt = window(BootPhase::Settled, tube, true);
        let elements = rt.elements();
        let shown = |key| elements.iter().any(|item| item.key.as_deref() == Some(key));
        assert_eq!(shown("boot-scan"), scan);
        assert_eq!(shown("boot-sweep"), scan);
        assert_eq!(shown("boot-glare"), glare);
        assert!(words(&rt, "ready to install"));
    }
}

// No named Electron case: the whole pane's onClick at BootScreen.tsx:123–127 and SplashApp.tsx:71–77.
#[test]
fn clicking_the_pane_dismisses_only_boot_without_changing_the_discovery_receipt() {
    let mut rt = window(BootPhase::Settled, "off", true);
    let held = rt.state.home.boot_view.clone();
    let (x, y) = rt.find("boot-wordmark").expect("the real boot screen");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Boot));
    assert_eq!(rt.state.home.boot_view, held);
}

// Electron a-face-rests-behind-other-windows.test.ts:190–198; windowPresence.ts:39–50.
// case: never holds the loading window: its motion says Locust is starting, focused or not
#[test]
fn real_boot_window_sweep_and_activity_keep_their_clock_while_unfocused() {
    let mut s = preview(BootPhase::Probing, "full", false);
    s.browser.initialized = true;
    let mut rt = Runtime::new(s, crate::view, (1100.0, 780.0), Env::new(true, 1.0));
    rt.window_focus(false);
    rt.frame(0.0);
    let scan = rt.presented("boot-sweep").expect("real startup monitor draws its scan").0;
    let wait = rt.presented("boot-wait-codex").expect("running probe light").1;
    assert!(rt.wake_deadline().is_some(), "a visible loading window asks for a wake even behind another window");
    rt.frame(0.15);
    assert_ne!(rt.presented("boot-sweep").unwrap().0, scan, "the startup scan continues moving");
    assert_ne!(rt.presented("boot-wait-codex").unwrap().1, wait, "the probe light continues pulsing");
    rt.set_live_visible(false);
    rt.frame(0.15);
    assert_eq!(rt.wake_deadline(), None, "a hidden startup window requests no motion wake");
}

// case: SplashApp.tsx:66–79; BootScreen.tsx:123–130; shell.css:19311–19330,19876–19888.
#[test]
fn the_startup_monitor_is_the_whole_window_and_dismisses_to_the_workroom() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let splash = css.split_once(".lc-splash {").unwrap().1.split_once('}').unwrap().0;
    assert!(splash.contains("justify-content: center") && splash.contains("background: transparent"));
    assert!(css.contains(".lc-splash .lc-boot {\n  padding: 0;"));
    let bezel_css = css.split_once(".lc-boot__bezel {").unwrap().1.split_once('}').unwrap().0;
    let skin = css.split_once(".lc-boot__screen {").unwrap().1.split_once('}').unwrap().0;
    let px = |block: &str, key: &str| -> f32 {
        block.lines().map(str::trim).find_map(|line| line.strip_prefix(key))
            .unwrap().trim().trim_end_matches("px;").parse().unwrap()
    };
    let log_css = css.split_once(".lc-boot__terminal {").unwrap().1.split_once('}').unwrap().0;
    assert_eq!(TERMINAL.size, px(log_css, "font-size:"));
    let mut state = preview(BootPhase::Settled, "off", true);
    state.browser.initialized = true;
    let mut rt = Runtime::new(state, crate::view, (1219.0, 800.0), Env::new(true, 1.0));
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(rect(&rt, "boot-pane"), [0.0, 0.0, 1219.0, 800.0]);
    assert!(rt.find("app-body").is_none() && rt.find("app-window").is_none());
    let bezel = rect(&rt, "boot-bezel");
    let glass = rect(&rt, "boot-glass");
    let chrome = 2.0 * (px(bezel_css, "padding:") + 1.0);
    assert!(bezel_css.contains("border: 1px solid var(--lc-border-hairline)"));
    assert_eq!(bezel[2..], [px(skin, "width:") + chrome, px(skin, "height:") + chrome]);
    assert_eq!(glass[2..], [px(skin, "width:"), px(skin, "height:")]);
    assert!((bezel[0] * 2.0 + bezel[2] - 1219.0).abs() <= 1.0);
    assert!((bezel[1] * 2.0 + bezel[3] - 800.0).abs() <= 1.0);
    rt.pointer_down(12.0, 12.0);
    rt.pointer_up(12.0, 12.0);
    rt.settle_all();
    rt.frame(0.0);
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Boot));
    assert!(rt.find("app-body").is_some());
}

// SplashApp.tsx:68–70 (3f8b2e0b2): the loading window always draws the Full tube; the saved tube decides only whether
// the startup splash is shown at all.
#[test]
fn the_startup_splash_draws_the_full_tube_whatever_tube_is_saved() {
    let mut s = preview(BootPhase::Settled, "off", true);
    s.home.boot_started = Some(std::time::Instant::now());
    let mut rt = Runtime::new(s, |s, _| super::super::boot_view_ui(s, &Palette::new(true)), (820.0, 580.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let shown = |key: &str| rt.elements().iter().any(|item| item.key.as_deref() == Some(key));
    assert!(shown("boot-scan") && shown("boot-glare"), "the startup splash is the Full tube even with Off saved");
}

// SplashApp.tsx:71–77 (3f8b2e0b2): dismissing the splash shows the app where it was, not a page of its own choosing.
#[test]
fn clicking_the_startup_splash_returns_to_the_page_it_was_started_over() {
    let mut s = preview(BootPhase::Settled, "off", true);
    s.home.boot_started = Some(std::time::Instant::now());
    s.home.boot_next = Some(crate::pages::Page::Home);
    let mut rt = Runtime::new(s, |s, _| super::super::boot_view_ui(s, &Palette::new(true)), (820.0, 580.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = rt.find("boot-wordmark").expect("the real boot screen");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Home), "back to the page the splash covered");
    assert!(rt.state.home.boot_started.is_none(), "the startup splash is over");
}
