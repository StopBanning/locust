//! The title bar rows of the 30 Nov redraw audit (`reference/redraw-audit/half-2.md`, "### TitleBar"), measured on the
//! title bar as drawn against Electron's stylesheet (`shell.css` beside this app; the rules read here are 3f8b2e0b2's
//! word for word, named by selector and their 3f8b2e0b2 line). TitleBar.tsx draws what needs you, then
//! `{runningCount} running` behind a pulsing dot whenever `runningCount > 0`.
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

/// What `prop` is in the last rule written exactly `selector { … }` that sets it.
fn css(selector: &str, prop: &str) -> String {
    let head = format!("\n{selector} {{");
    let mut before = SHELL_CSS.len();
    while let Some(at) = SHELL_CSS[..before].rfind(&head) {
        let rest = &SHELL_CSS[at + head.len()..];
        let mut body = rest[..rest.find('}').unwrap()].to_owned();
        while let Some(open) = body.find("/*") {
            let close = body[open..].find("*/").map_or(body.len(), |c| open + c + 2);
            body.replace_range(open..close, "");
        }
        if let Some(value) = body.split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
            return value.trim().to_owned();
        }
        before = at;
    }
    panic!("no {prop} in {selector}")
}

fn token(name: &str) -> String {
    let key = format!("--lc-{name}:");
    let at = TOKENS_CSS.find(&key).unwrap_or_else(|| panic!("no {key}"));
    TOKENS_CSS[at + key.len()..].split(';').next().unwrap().trim().to_owned()
}

fn var(value: &str) -> Option<&str> {
    value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')'))
}

fn length(value: &str) -> f32 {
    if let Some(name) = var(value) {
        return length(&token(name));
    }
    if value == "0" { 0.0 } else { value.strip_suffix("px").unwrap_or_else(|| panic!("{value}")).parse().unwrap() }
}

fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return colour(&token(name));
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

fn fonts() -> rune::text::TextSystem {
    rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"))
}

/// The title bar, dark, with two things waiting and `running` turns running.
fn bar(running: usize) -> Runtime<(State, usize)> {
    let mut s = State::default();
    s.home.folder_path = Some("/work/tides".into());
    let mut rt = Runtime::with_text((s, running), |(s, running), _| title_bar_with_needs_you(s, &Palette::new(true), false, *running, 2, true),
        (1000.0, 60.0), Env::new(true, 1.0), fonts());
    rt.frame(0.0);
    rt
}

fn info(rt: &Runtime<(State, usize)>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn right(r: [f32; 4]) -> f32 {
    r[0] + r[2]
}

fn close(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.5, "{what}: {a:.3} against Electron's {b:.3}");
}

/// A text's laid-out width against the width its words measure: the layout keeps whole points, up to one under.
fn as_wide(a: f32, b: f32, what: &str) {
    assert!(a >= b - 1.0 && a < b + 0.5, "{what}: {a:.3} against Electron's {b:.3}");
}

fn mono(size: f32) -> rune::TextStyle {
    rune::TextStyle { size, weight: 400.0, ..crate::look::type_::BODY }.mono()
}

/// The instance an element's own box draws in: (fill, border), premultiplied.
fn painted(rt: &Runtime<(State, usize)>, rect: [f32; 4]) -> Option<([f32; 4], [f32; 4])> {
    rt.instances.iter()
        .find(|i| (0..4).all(|k| (i.rect[k] - rect[k]).abs() < 0.75) && i.params[1] != rune::render::KIND_GLYPH)
        .map(|i| (i.fill, i.border))
}

fn near(a: [f32; 4], b: Color, what: &str) {
    let b = b.premul(1.0);
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 4e-3), "{what}: {a:?} against Electron's {b:?}");
}

// `.lc-needsyou` (shell.css:107 at 3f8b2e0b2): mono caption in `--lc-amber-text`, at the face's own weight; its
// `.lc-dot lc-tone-amber` (:470, :19019) a 6 dot in the same amber.
#[test]
fn what_needs_you_is_said_in_amber_mono_caption() {
    assert_eq!(css(".lc-needsyou", "font-family"), "var(--lc-font-mono)");
    let size = length(&css(".lc-needsyou", "font-size"));
    let ink = colour(&css(".lc-needsyou", "color"));
    let amber = colour(&css(".lc-tone-amber.lc-tone-amber", "color"));
    let dot = length(&css(".lc-dot", "width"));
    let rt = bar(1);
    let words = info(&rt, "titlebar-needs-you-words");
    assert_eq!(words.text.as_deref(), Some("2 need you"));
    assert_eq!(words.text_color, Some(ink));
    as_wide(words.rect[2], fonts().measure("2 need you", mono(size), 1.0).0, "11.5 mono at 400");
    let mark = info(&rt, "titlebar-needs-you-dot");
    assert_eq!((mark.rect[2], mark.rect[3], mark.fill), (dot, dot, amber));
}

// `.lc-needsyou` (shell.css:107 at 3f8b2e0b2): gap 6, padding 3 4, `margin: 0 calc(-1 * var(--lc-space-2))`, a 1
// transparent edge that turns `--lc-border-strong` under the pointer (:123) with no fill, radius 7; in
// `.lc-titlebar__right` (:83), 12 apart from what is running.
#[test]
fn what_needs_you_shows_an_edge_only_under_the_pointer() {
    let gap = length(&css(".lc-needsyou", "gap"));
    let pad: Vec<f32> = css(".lc-needsyou", "padding").split_whitespace().map(length).collect();
    let edge = css(".lc-needsyou", "border");
    let edge: Vec<&str> = edge.split_whitespace().collect();
    assert_eq!(edge[1..], ["solid", "transparent"]);
    let edge = length(edge[0]);
    let radius = length(&css(".lc-needsyou", "border-radius"));
    let margin = css(".lc-needsyou", "margin");
    assert_eq!(margin, "0 calc(-1 * var(--lc-space-2))");
    let out = length("var(--lc-space-2)");
    let hover = colour(&css(".lc-needsyou:hover", "border-color"));
    let apart = length(&css(".lc-titlebar__right", "gap"));
    let mut rt = bar(1);
    let chip = info(&rt, "titlebar-needs-you");
    let mark = info(&rt, "titlebar-needs-you-dot").rect;
    let words = info(&rt, "titlebar-needs-you-words").rect;
    let running = info(&rt, "titlebar-running").rect;
    assert_eq!(chip.radius, radius);
    close(mark[0] - chip.rect[0], edge + pad[1], "the edge and 4 before the dot");
    close(words[0] - right(mark), gap, "6 between");
    close(right(chip.rect) - right(words), edge + pad[1], "4 and the edge after the words");
    close(chip.rect[3], 2.0 * (edge + pad[0]) + words[3].max(mark[3]), "3 and the edge above and under");
    close(running[0] - right(chip.rect), apart - out, "12 apart, the chip drawn 4 out");
    let (fill, border) = painted(&rt, chip.rect).unwrap_or(([0.0; 4], [0.0; 4]));
    assert_eq!((fill[3], border[3]), (0.0, 0.0), "nothing drawn at rest");
    rt.pointer_move(chip.rect[0] + chip.rect[2] / 2.0, chip.rect[1] + chip.rect[3] / 2.0);
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    let (fill, border) = painted(&rt, info(&rt, "titlebar-needs-you").rect).expect("an edge under the pointer");
    near(border, hover, "the edge under the pointer");
    assert_eq!(fill[3], 0.0, "no fill under the pointer");
}

// `.lc-runstate` (shell.css:92 at 3f8b2e0b2) gap 6, mono caption, muted; `.lc-dot is-pulsing lc-tone-live`: 6,
// `--lc-text-primary` (:19011), `lcPulse 1.6s` (:478) from shell.css's keyframes (:7641), which come after tokens.css's
// (main.tsx imports tokens.css first) and so are the ones drawn: 1, 0.28 at half way, 1.
#[test]
fn the_running_dot_is_text_primary_and_pulses_down_to_0_28() {
    let gap = length(&css(".lc-runstate", "gap"));
    let size = length(&css(".lc-runstate", "font-size"));
    let words_ink = colour(&css(".lc-runstate", "color"));
    let live = colour(&css(".lc-tone-live.lc-tone-live", "color"));
    let dot = length(&css(".lc-dot", "width"));
    assert_eq!(css(".lc-dot.is-pulsing", "animation"), "lcPulse 1.6s infinite");
    let frames = &SHELL_CSS[SHELL_CSS.rfind("@keyframes lcPulse {").unwrap()..];
    let low: f32 = frames.split("50% { opacity: ").nth(1).unwrap().split(';').next().unwrap().parse().unwrap();
    assert_eq!(low, 0.28, "as read");
    let mut rt = bar(4);
    let mark = info(&rt, "titlebar-working-dot");
    let words = info(&rt, "titlebar-running-words");
    assert_eq!(words.text.as_deref(), Some("4 running"));
    assert_eq!(words.text_color, Some(words_ink));
    as_wide(words.rect[2], fonts().measure("4 running", mono(size), 1.0).0, "mono caption");
    assert_eq!((mark.rect[2], mark.rect[3], mark.fill), (dot, dot, live));
    close(words.rect[0] - right(mark.rect), gap, "6 between the dot and the words");
    let alpha = |rt: &Runtime<(State, usize)>| painted(rt, info(rt, "titlebar-working-dot").rect).expect("the dot").0[3];
    assert!((alpha(&rt) - 1.0).abs() < 0.05, "starts whole: {}", alpha(&rt));
    for _ in 0..48 {
        rt.frame(1.0 / 60.0);
    }
    assert!((alpha(&rt) - low).abs() < 0.05, "half way through 1.6s: {}", alpha(&rt));
    for _ in 0..48 {
        rt.frame(1.0 / 60.0);
    }
    assert!((alpha(&rt) - 1.0).abs() < 0.05, "whole again at 1.6s: {}", alpha(&rt));
}

// TitleBar.tsx: nothing is said of running turns while none run (`runningCount > 0 &&`).
#[test]
fn nothing_running_says_nothing() {
    let rt = bar(0);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("titlebar-running")
        && !e.text.as_deref().is_some_and(|t| t.ends_with("running"))));
}

fn window_info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)
        && (key == "titlebar" || e.path.contains("/titlebar/"))).unwrap_or_else(|| panic!("no title-bar {key}"))
}

fn settle_title(rt: &mut Runtime<State>) {
    for _ in 0..30 { rt.frame(1.0 / 60.0); }
}

fn title_controls(rt: &Runtime<State>) -> [[f32; 4]; 2] {
    ["browser-toggle", "terminal-toggle"].map(|key| window_info(rt, key).rect)
}

fn filter_for_scout(s: &mut State) {
    s.sidebar_face_filter = Some("scout".into()); // Argon is the only working teammate in the mounted team scene.
}

fn test_window() -> Runtime<State> {
    let mut s = State::default();
    crate::home_panel::home_reference_scene(&mut s);
    let mut rt = Runtime::with_text(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0), fonts());
    settle_title(&mut rt);
    rt
}

fn pin_title_position(rt: &Runtime<State>, expected: [[f32; 4]; 2]) {
    let [browser, terminal] = title_controls(rt);
    let [want_browser, want_terminal] = expected;
    close(browser[0], want_browser[0], "Browser x stays in the common title bar");
    close(terminal[0], want_terminal[0], "Terminal x stays in the common title bar");
    close(terminal[0] - right(browser), length(&css(".lc-titlebar__right", "gap")), "title-bar icon gap");
    close(browser[2], length(&css(".lc-headicon", "width")), "Browser width");
    close(terminal[2], length(&css(".lc-headicon", "width")), "Terminal width");
    let count = window_info(rt, "titlebar-running-words");
    assert_eq!(count.text.as_deref(), Some("1 running"));
    let pad = css(".lc-titlebar", "padding");
    let trailing = length(pad.split_whitespace().last().unwrap());
    let bar = window_info(rt, "titlebar");
    close(right(bar.rect) - right(count.rect), trailing, "global running badge to window edge");
}

// App.tsx:7258,9436–9447 and TitleBar.tsx:34–48: the global live count, not the visible
// sidebar list, precedes the same right-anchored title-bar actions on all screens.
#[test]
fn routines_title_actions_stay_put_when_sidebar_filters_out_the_working_teammate() {
    let mut rt = test_window();
    assert_eq!(rt.state.page, pages::Page::Home);
    let start = title_controls(&rt);
    for page in [pages::Page::Routines, pages::Page::Settings, pages::Page::Home] {
        rt.update(move |s, _| {
            crate::pages::show(s, page);
            filter_for_scout(s);
        });
        settle_title(&mut rt);
        assert_eq!(rt.state.page, page);
        assert!(crate::sidebar_missions_now(&rt.state).iter().all(|row| row.phase != "running"),
            "the sidebar really does hide the live row on {page:?}");
        pin_title_position(&rt, start);
    }
}

// App.tsx:7258,9436–9447 and shell.css:60–90: searching rows is not settling a run.
#[test]
fn routines_title_actions_stay_put_while_searching_and_move_when_work_ends() {
    let mut rt = test_window();
    let start = title_controls(&rt);
    rt.update(|s, _| {
        crate::pages::show(s, pages::Page::Routines);
        s.sidebar_query.replace_text("a search excluding every live run");
    });
    settle_title(&mut rt);
    assert!(crate::sidebar_missions_now(&rt.state).is_empty());
    pin_title_position(&rt, start);
    rt.update(|s, _| s.recent.iter_mut().filter(|row| row.state == "running").for_each(|row| row.state = "completed".into()));
    settle_title(&mut rt);
    assert!(rt.find("titlebar-running-words").is_none(), "a settled window needs no count");
    let [browser, terminal] = title_controls(&rt);
    assert!(browser[0] > start[0][0] && terminal[0] > start[1][0], "only the disappearance of the count moves the icons");
    let pad = css(".lc-titlebar", "padding");
    close(right(window_info(&rt, "titlebar").rect) - right(terminal), length(pad.split_whitespace().last().unwrap()),
        "the last icon is right-anchored without a badge");
}

#[cfg(feature = "tooling")]
#[test]
#[ignore = "Job 158 window capture: set LOCUST_JOB158_TITLE_SNAP, LOCUST_JOB158_TITLE_TREE, and LOCUST_JOB158_PAGE"]
fn capture_job158_global_title_controls() {
    let Ok(out) = std::env::var("LOCUST_JOB158_TITLE_SNAP") else { return };
    let theme = std::env::var("LOCUST_JOB158_THEME").unwrap_or_else(|_| "dark".into());
    let page = std::env::var("LOCUST_JOB158_PAGE").unwrap_or_else(|_| "routines".into());
    let filter = std::env::var_os("LOCUST_JOB158_FILTER_SIDEBAR").is_some();
    let dark = theme == "dark";
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Title controls", (1215.0, 800.0), State::default, crate::view)
    };
    let app = rune::App::new(spec)
        .init(move || {
            let mut s = State::default();
            match page.as_str() {
                "settings" => crate::settings_panel::scene(&mut s),
                "home" => crate::home_panel::home_reference_scene(&mut s),
                _ => crate::routines_panel::scene(&mut s),
            }
            s.appearance = Some(dark);
            if filter { filter_for_scout(&mut s); }
            s
        })
        .srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let mut args = vec!["--snap", &out, "--at", "0.5", "--scale", "1", "--theme", &theme];
    let tree = std::env::var("LOCUST_JOB158_TITLE_TREE").ok();
    if let Some(tree) = &tree { args.extend(["--tree", tree]); }
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.into_iter().map(str::to_owned).collect()));
}

fn job160_window(mut s: State) -> Runtime<State> {
    s.browser.initialized = true;
    let mut rt = Runtime::with_text(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0), fonts());
    rt.set_system_reduced_motion(true);
    settle_title(&mut rt);
    rt
}

// Electron 3f8b2e0b2 App.tsx:9372–9381,9573 and TitleBar.tsx:31–48: Team
// swaps the body only. shell.css:60–90,15856–15869 set the right inset, gap and icon size.
#[test]
fn team_title_actions_keep_the_same_window_anchor_as_other_pages() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = State::default();
    crate::scenes::people_scene(&mut s);
    // An idle window like the report: there is no run or attention badge taking the last slot.
    s.recent.clear();
    for teammate in &mut s.teammates { teammate.busy = false; }
    let mut rt = job160_window(s);
    let pad = css(".lc-titlebar", "padding");
    let inset = length(pad.split_whitespace().last().unwrap());
    let gap = length(&css(".lc-titlebar__right", "gap"));
    let size = length(&css(".lc-headicon", "width"));
    let height = length(&css(".lc-headicon", "height"));
    let team = title_controls(&rt);
    window_info(&rt, "titlebar");
    assert!(rt.find("team-heading").is_some(), "the Team page actually mounted");
    for page in [pages::Page::Team, pages::Page::Home, pages::Page::Routines, pages::Page::Board, pages::Page::Settings] {
        rt.update(move |s, _| pages::show(s, page));
        settle_title(&mut rt);
        assert_eq!(rt.state.page, page);
        let controls = title_controls(&rt);
        let [browser, terminal] = controls;
        assert_eq!(controls, team, "{page:?} must not move either title-bar action");
        close(right(window_info(&rt, "titlebar").rect), 1219.0, "title bar spans the window");
        close(right(window_info(&rt, "titlebar").rect) - right(terminal), inset, "Terminal's window inset");
        close(terminal[0] - right(browser), gap, "Browser and Terminal gap");
        for rect in controls {
            close(rect[2], size, "head icon width");
            close(rect[3], height, "head icon height");
        }
    }
}

fn job160_title_state() -> State {
    let mut s = State::default();
    crate::scenes::people_scene(&mut s);
    s.home.folder_path = Some("/work/window-workspace".into());
    s.home.current_version = "0.883.1".into();
    s.recent.clear();
    for teammate in &mut s.teammates { teammate.busy = false; }
    s.teammates[0].folder = Some("/other/locust".into());
    s.ledger = Some(LedgerPane {
        header: s.teammates[0].clone(),
        conversation: Conversation { conversation_id: Some("m_locust".into()), turns: vec![("You".into(), "Read the repository.".into())] },
        items: Vec::new(),
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot::default(),
        cold_tip: None,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    s
}

// Electron 3f8b2e0b2 App.tsx:3602–3603,7471–7473,9372–9381 and main/index.ts:9488:
// page navigation itself neither picks a folder nor treats a hidden run's folder as this window's workspace.
#[test]
fn team_board_and_settings_title_the_window_not_the_hidden_conversation() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = job160_title_state();
    pages::show(&mut s, pages::Page::Conversation);
    let mut rt = job160_window(s);
    assert_eq!(window_info(&rt, "titlebar-workspace-name").text.as_deref(), Some("locust"),
        "Native still names the open conversation's own run folder while that conversation is on screen");
    for page in [pages::Page::Team, pages::Page::Board, pages::Page::Settings] {
        rt.update(move |s, _| pages::show(s, page));
        settle_title(&mut rt);
        assert!(rt.state.ledger.is_some(), "this is a covered conversation, not one that was detached");
        assert_eq!(window_info(&rt, "titlebar-workspace-name").text.as_deref(), Some("window-workspace"), "{page:?} must title the global folder");
    }
    // If the workspace itself changed, all pages really should take that new name.
    rt.update(|s, _| s.home.folder_path = Some("/work/another-workspace".into()));
    settle_title(&mut rt);
    assert_eq!(window_info(&rt, "titlebar-workspace-name").text.as_deref(), Some("another-workspace"));
    rt.update(|s, _| pages::show(s, pages::Page::Conversation));
    settle_title(&mut rt);
    assert_eq!(window_info(&rt, "titlebar-workspace-name").text.as_deref(), Some("locust"));
}

// Electron 3f8b2e0b2 App.tsx:9373–9375 and main/index.ts:9488: an unchosen workspace
// is not silently filled from the held conversation, even when that conversation has a folder.
#[test]
fn ancillary_title_uses_the_build_when_the_window_has_no_folder() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = job160_title_state();
    s.home.folder_path = None;
    let rt = job160_window(s);
    assert_eq!(window_info(&rt, "titlebar-workspace-name").text.as_deref(), Some("Locust 0.883.1"));
}

#[cfg(feature = "tooling")]
#[test]
#[ignore = "Job 160 window chrome evidence; set LOCUST_JOB160_CHROME_SNAP, LOCUST_JOB160_CHROME_PAGE and LOCUST_JOB160_CHROME_THEME"]
fn capture_job160_window_chrome() {
    let Ok(out) = std::env::var("LOCUST_JOB160_CHROME_SNAP") else { return };
    let page = match std::env::var("LOCUST_JOB160_CHROME_PAGE").as_deref() {
        Ok("home") => pages::Page::Home,
        Ok("routines") => pages::Page::Routines,
        Ok("board") => pages::Page::Board,
        Ok("settings") => pages::Page::Settings,
        _ => pages::Page::Team,
    };
    let theme = std::env::var("LOCUST_JOB160_CHROME_THEME").unwrap_or_else(|_| "dark".into());
    let dark = theme == "dark";
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Window chrome", (1219.0, 800.0), State::default, crate::view)
    };
    let app = rune::App::new(spec).init(move || {
        let mut s = job160_title_state();
        s.appearance = Some(dark);
        s.browser.initialized = true;
        pages::show(&mut s, page);
        s
    }).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let tree = std::path::Path::new(&out).with_extension("json");
    let args = ["--snap", &out, "--tree", tree.to_str().unwrap(), "--scale", "1", "--at", "0.5", "--theme", &theme];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

const CHROME_161_ICONS: [&str; 2] = ["browser-toggle", "terminal-toggle"];

fn job161_run_window() -> State {
    let mut s = State::default();
    crate::scenes::approval_scene_dark(&mut s);
    crate::scenes::seed_picture_agents(&mut s);
    s.pending_approvals.clear();
    s.ledger.as_mut().unwrap().snapshot.running = false;
    s.home.folder_path = Some("/work/window-workspace".into());
    s.layout_pref = "wide".into();
    s.recent.retain(|row| row.state == "running");
    s.browser.initialized = true;
    pages::show(&mut s, pages::Page::Conversation);
    s
}

fn chrome_161_pair(rt: &Runtime<State>, slot: Option<&str>) {
    for key in CHROME_161_ICONS {
        let elements = rt.elements();
        let mounted: Vec<_> = elements.iter().filter(|e| !e.exiting && e.key.as_deref() == Some(key)).collect();
        match slot {
            Some(slot) => {
                assert_eq!(mounted.len(), 1, "{key} must mount exactly once in {slot}; got {mounted:?}");
                assert!(mounted[0].path.contains(slot), "{key} must be in {slot}, was {}", mounted[0].path);
            }
            None => assert!(mounted.is_empty(), "{key} cannot mount with a selected run on a screen covering the workroom"),
        }
    }
}

fn chrome_161_badge(rt: &Runtime<State>) -> rune::ElementInfo {
    let badge = window_info(rt, "titlebar-running");
    let words = window_info(rt, "titlebar-running-words");
    assert_eq!(words.text.as_deref(), Some("1 running"));
    let inset = css(".lc-titlebar", "padding");
    close(right(window_info(rt, "titlebar").rect) - right(badge.rect),
        length(inset.split_whitespace().last().unwrap()), "the work count stays at the window edge");
    badge
}

fn chrome_161_title_pair_and_badge(rt: &Runtime<State>) {
    chrome_161_pair(rt, Some("/titlebar/"));
    let badge = chrome_161_badge(rt);
    let [browser, terminal] = title_controls(rt);
    let gap = length(&css(".lc-titlebar__right", "gap"));
    close(terminal[0] - right(browser), gap, "Browser sits one title gap before Terminal");
    close(badge.rect[0] - right(terminal), gap, "Terminal sits one title gap before the global count");
    for rect in [browser, terminal] {
        close(rect[2], length(&css(".lc-headicon", "width")), "toggle width");
        close(rect[3], length(&css(".lc-headicon", "height")), "toggle height");
    }
}

fn chrome_161_pending(s: &mut State, conversation_id: Option<String>) {
    let teammate = s.teammates[s.selected].clone();
    s.flight = Some(crate::Flight {
        teammate_id: teammate.id.clone(),
        conversation_id,
        header: Some(teammate),
        after_tip: None,
        message: Some("A send already in progress.".into()),
    });
}

// Electron 3f8b2e0b2 App.tsx:3030,7235,9379–9380,9480–9486: Home clears the
// shown key, not the list of active runs. TitleBar.tsx:34–48 and shell.css:60–98
// keep Browser, Terminal, then the independent working badge.
#[test]
fn home_keeps_both_title_tools_when_the_window_still_owns_other_work() {
    // The title counts every card on the process's shared approval channel: another test's live card must not be one.
    let _engine = locust_core::native::hooks::no_saved_rules();
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = job161_run_window();
    // This pending follow-up still belongs to the window even when Home
    // covers it. Mounting the page must not use it as the shown key.
    let id = s.ledger.as_ref().unwrap().conversation.conversation_id.clone();
    // Home lets go of the flight, so the list's own running row is what still counts it.
    s.recent = vec![crate::ConversationRow { id: id.clone().unwrap(), teammate: "Codec".into(), title: "Still going".into(),
        started_by: "the person".into(), state: "running".into(), updated: "2026-11-10T12:00:00.000Z".into() }];
    chrome_161_pending(&mut s, id);
    let mut rt = job160_window(s);
    chrome_161_pair(&rt, Some("/thread-header-actions/"));
    chrome_161_badge(&rt);
    let (x, y) = rt.find("sidebar-home-button").expect("the real Home button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle_title(&mut rt);
    assert_eq!(rt.state.page, pages::Page::Home);
    assert!(rt.state.ledger.is_none() && rt.state.flight.is_none(), "Home lets go of the conversation, whose turn goes on");
    chrome_161_title_pair_and_badge(&rt);
}

// Electron App.tsx:3030,9379–9380,9954–9966,10161,10383,10416: another run
// never takes the toolbar; a shown pending or settled run puts both tools in
// its workroom header, without duplicating either in the title bar.
#[test]
fn title_tools_follow_the_shown_key_not_history_or_another_send() {
    // The title counts every card on the process's shared approval channel: another test's live card must not be one.
    let _engine = locust_core::native::hooks::no_saved_rules();
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = job161_run_window();
    s.ledger = None;
    s.recent.clear();
    let selected = s.teammates[s.selected].id.clone();
    s.conversations.get_mut(&selected).unwrap().conversation_id = Some("kept-thread".into());
    chrome_161_pending(&mut s, Some("other-thread".into()));
    let mut rt = job160_window(s);
    assert!(!crate::selected_conversation(&rt.state).unwrap().1.turns.is_empty(), "there is history but no held run here");
    chrome_161_title_pair_and_badge(&rt);

    rt.update(|s, _| {
        s.flight.as_mut().unwrap().conversation_id = Some("kept-thread".into());
        let selected = s.teammates[s.selected].id.clone();
        s.conversations.get_mut(&selected).unwrap().turns.clear();
    });
    settle_title(&mut rt);
    chrome_161_pair(&rt, Some("/thread-header-actions/"));
    chrome_161_badge(&rt);
}

// Electron App.tsx:3030,9379–9380 and :9499–9515: unlike Home, the ancillary
// navigation keeps shownKey. A covered (even settled) run does not put tools
// in the title bar: their workroom header is currently covered.
#[test]
fn covering_a_settled_run_hides_both_workroom_tools_without_hiding_other_work() {
    // The title counts every card on the process's shared approval channel: another test's live card must not be one.
    let _engine = locust_core::native::hooks::no_saved_rules();
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = job161_run_window();
    s.ledger.as_mut().unwrap().snapshot.running = false;
    let mut rt = job160_window(s);
    chrome_161_pair(&rt, Some("/thread-header-actions/"));
    chrome_161_badge(&rt);
    for page in [pages::Page::Team, pages::Page::Board, pages::Page::Routines, pages::Page::Settings] {
        rt.update(move |s, _| pages::show(s, page));
        settle_title(&mut rt);
        chrome_161_pair(&rt, None);
        chrome_161_badge(&rt);
    }
}

#[cfg(feature = "tooling")]
#[test]
#[ignore = "Job 161 Chrome evidence; set LOCUST_JOB161_TITLE_SNAP, LOCUST_JOB161_TITLE_THEME, LOCUST_JOB161_TITLE_SCENE"]
fn capture_job161_title_tools() {
    let Ok(out) = std::env::var("LOCUST_JOB161_TITLE_SNAP") else { return };
    let theme = std::env::var("LOCUST_JOB161_TITLE_THEME").unwrap_or_else(|_| "dark".into());
    let scene = std::env::var("LOCUST_JOB161_TITLE_SCENE").unwrap_or_else(|_| "home-running".into());
    let dark = theme == "dark";
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Title tools", (1219.0, 800.0), State::default, crate::view)
    };
    let app = rune::App::new(spec).init(move || {
        let mut s = job161_run_window();
        s.appearance = Some(dark);
        match scene.as_str() {
            "home-running" => {
                let id = s.ledger.as_ref().unwrap().conversation.conversation_id.clone();
                s.recent.clear();
                chrome_161_pending(&mut s, id);
                crate::rail::go_home(&mut s);
            }
            "other-running" => { s.ledger = None; }
            "cover" => {
                s.ledger.as_mut().unwrap().snapshot.running = false;
                pages::show(&mut s, pages::Page::Team);
            }
            _ => {
                s.recent.clear();
                s.ledger.as_mut().unwrap().snapshot.running = true;
            }
        }
        s
    }).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let tree = std::path::Path::new(&out).with_extension("json");
    let args = ["--snap", &out, "--tree", tree.to_str().unwrap(), "--scale", "1", "--at", "0.5", "--theme", &theme];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

/// Custom properties used by the title run state have their own light declarations.
fn badge_colour_for_theme(value: &str, dark: bool) -> Color {
    let name = var(value).expect("the title's ink comes from a palette token");
    let declarations = if dark {
        TOKENS_CSS
    } else {
        TOKENS_CSS.split_once(":root[data-theme='light'] {").unwrap().1.split('}').next().unwrap()
    };
    let at = declarations.find(&format!("--lc-{name}:")).expect("the theme sets the title ink");
    colour(declarations[at..].split_once(':').unwrap().1.split(';').next().unwrap().trim())
}

fn job162_badge_window(dark: bool, reduced: bool) -> Runtime<State> {
    let mut s = job161_run_window();
    s.appearance = Some(dark);
    s.recent.clear();
    crate::rail::go_home(&mut s);
    let mut rt = Runtime::with_text(s, crate::view, (1219.0, 800.0), Env::new(dark, 1.0), fonts());
    rt.set_system_reduced_motion(reduced);
    rt.frame(0.0);
    rt
}

fn job162_start_badge(rt: &mut Runtime<State>) {
    rt.update(|s, _| chrome_161_pending(s, Some("kept-thread".into())));
    rt.frame(0.0);
}

// case: apps/desktop/src/renderer/src/components/TitleBar.tsx:44
// Electron shell.css:92–99,470–479,489–492,19011–13: the dot is primary
// ink, not the muted caption's ink. With reduced motion it stays at full opacity.
#[test]
fn job162_title_running_dot_uses_live_ink_in_both_themes_with_motion_off() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let reduced = SHELL_CSS.split_once("@media (prefers-reduced-motion: reduce)").unwrap().1;
    assert!(reduced.contains(".lc-dot.is-pulsing {\n    animation: none;"));
    let dot_ink = css(".lc-tone-live.lc-tone-live", "color");
    let words_ink = css(".lc-runstate", "color");
    let width = length(&css(".lc-dot", "width"));
    let height = length(&css(".lc-dot", "height"));
    for dark in [true, false] {
        let mut rt = job162_badge_window(dark, true);
        job162_start_badge(&mut rt);
        for _ in 0..37 { rt.frame(1.0 / 60.0); }
        let mark = window_info(&rt, "titlebar-working-dot");
        let words = window_info(&rt, "titlebar-running-words");
        assert_eq!(mark.fill, badge_colour_for_theme(&dot_ink, dark));
        assert_eq!(words.text_color, Some(badge_colour_for_theme(&words_ink, dark)));
        assert_eq!((mark.rect[2], mark.rect[3]), (width, height));
        assert_eq!(mark.opacity, 1.0, "reduced motion paints the unattenuated palette colour");
    }
}

// case: apps/desktop/src/renderer/src/shell.css:479
// With no timing function in the shorthand, CSS uses ease *between* each
// pair of keyframes. The local timeline starts when TitleBar.tsx:44 inserts
// the span; shell.css:7632–35 overrides tokens.css's earlier keyframes.
#[test]
fn job162_title_running_dot_starts_opaque_and_follows_css_ease() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let animation = css(".lc-dot.is-pulsing", "animation");
    let parts: Vec<_> = animation.split_whitespace().collect();
    assert_eq!(parts, ["lcPulse", "1.6s", "infinite"]);
    let period: f64 = parts[1].strip_suffix('s').unwrap().parse().unwrap();
    let frames = &SHELL_CSS[SHELL_CSS.rfind("@keyframes lcPulse {").unwrap()..];
    let low: f32 = frames.split("50% { opacity: ").nth(1).unwrap().split(';').next().unwrap().parse().unwrap();
    let high: f32 = frames.split("0%, 100% { opacity: ").nth(1).unwrap().split(';').next().unwrap().parse().unwrap();
    // The initial CSS timing-function value is ease (0.25, 0.1, 0.25, 1).
    let ease = rune::Easing::cubic(0.25, 0.1, 0.25, 1.0);
    let mut rt = job162_badge_window(true, false);
    assert!(rt.find("titlebar-running").is_none(), "the real window does not mount a zero count");
    for _ in 0..18 { rt.frame(1.0 / 60.0); }
    job162_start_badge(&mut rt);
    let first = window_info(&rt, "titlebar-working-dot");
    assert!((first.opacity - high).abs() < 0.02, "new dot starts opaque, not at the pre-existing window clock: {}", first.opacity);
    let quarter = (period * 60.0 / 4.0).round() as usize;
    for wanted in [high + (low - high) * ease.eval(0.5), low, low + (high - low) * ease.eval(0.5), high] {
        for _ in 0..quarter { rt.frame(1.0 / 60.0); }
        let mark = window_info(&rt, "titlebar-working-dot");
        assert!((mark.opacity - wanted).abs() < 0.035, "the pulse reached {}, Electron's keyframe easing says {wanted}", mark.opacity);
        assert_eq!(mark.rect[1..], first.rect[1..], "the CSS animation is opacity only");
    }
    rt.update(|s, _| s.flight = None);
    rt.frame(0.0);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("titlebar-working-dot")
        || e.opacity < 0.01), "the conditional CSS span leaves with no exit fade");
}

#[cfg(feature = "tooling")]
#[test]
#[ignore = "Job 162 title pulse evidence; set LOCUST_JOB162_BADGE_SNAP, _THEME, _AT"]
fn capture_job162_running_title_dot() {
    let Ok(out) = std::env::var("LOCUST_JOB162_BADGE_SNAP") else { return };
    let theme = std::env::var("LOCUST_JOB162_BADGE_THEME").unwrap_or_else(|_| "dark".into());
    let at = std::env::var("LOCUST_JOB162_BADGE_AT").unwrap_or_else(|_| "0.4".into());
    let dark = theme == "dark";
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Run badge", (1219.0, 800.0), State::default, crate::view)
    };
    let app = rune::App::new(spec).init(move || {
        let mut s = job161_run_window();
        s.appearance = Some(dark);
        // Electron opens sample-2 (Argon) and then Home. Home drops the visible
        // ledger, not the global active row; keep that same recorded row here.
        s.recent.retain(|row| row.id == "sample-2");
        assert!(s.recent.iter().any(|row| row.state == "running"));
        crate::rail::go_home(&mut s);
        s
    }).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let tree = std::path::Path::new(&out).with_extension("json");
    let args = ["--snap", &out, "--tree", tree.to_str().unwrap(), "--scale", "1", "--at", &at, "--theme", &theme];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

// Native's title must never occupy the right controls' own box at 200% on a
// standard non-Mac frame: Electron gives that track its intrinsic minimum
// (TitleBar.tsx:31–49, shell.css:60–90 at 3f8b2e0b2).
#[inline(never)]
fn job259_board_title_state(zoom:f32)->State {
    let mut s=State::default();
    crate::home_panel::board_scene(&mut s);
    s.demo=true;s.browser.initialized=true;
    s.settings_panel.view_zoom.set(f64::from(zoom).ln()/1.2f64.ln());
    s
}
#[inline(never)]
fn job259_board_title_window(zoom:f32)->Box<Runtime<State>> {
    let mut rt=Box::new(Runtime::with_text(job259_board_title_state(zoom),crate::view,
        (1120.,720.),Env::new(true,1.),fonts()));
    rt.on_key=Some(crate::on_key);
    rt.set_view_zoom(zoom);
    rt.set_system_reduced_motion(true);
    for _ in 0..12{rt.frame(0.05);}
    rt
}
#[cfg(not(target_os="macos"))]
#[test]
fn job259_non_mac_zoomed_board_title_never_overlaps_the_real_controls() {
    let _engine=locust_core::native::hooks::no_saved_rules();
    let _families=rune::text::with_families("Figtree","Geist Mono");
    let mut rt=job259_board_title_window(2.);
    assert_eq!(rt.window_viewport(),(1120.,720.));
    assert_eq!(rt.view_zoom(),2.);
    let title=window_info(&rt,"titlebar-workspace-name");
    let browser=window_info(&rt,"browser-toggle");
    let terminal=window_info(&rt,"terminal-toggle");
    let needed=window_info(&rt,"titlebar-needs-you");
    let running=window_info(&rt,"titlebar-running");
    assert_eq!(title.text.as_deref(),Some("Locust"));
    assert_eq!(browser.label.as_deref(),Some("Browser"));
    assert!(title.visible[2]>0.&&browser.visible[2]>0.&&terminal.visible[2]>0.&&needed.visible[2]>0.&&running.visible[2]>0.);
    assert!(right(title.visible)<=browser.visible[0]+0.5,
        "whole drawn title {:?} overlaps Browser {:?} at real 200%",title.visible,browser.visible);
    assert!(right(browser.visible)<=terminal.visible[0]+0.5);
    assert!(right(terminal.visible)<=needed.visible[0]+0.5);
    assert!(right(needed.visible)<=running.visible[0]+0.5);
    let bar=window_info(&rt,"titlebar");
    assert!(right(running.visible)<=right(bar.rect));
    // Actual local, empty preview toggle. Never navigate to a site or launch
    // an agent. The Browser button must still be a real hit target.
    let before=crate::invariants::lock(&rt.state.browser.host).open;
    let (x,y)=rt.find("browser-toggle").expect("Browser is reachable");
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    assert_ne!(crate::invariants::lock(&rt.state.browser.host).open,before);
}
