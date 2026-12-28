use super::*;
use connector_reader::{Read, Reader, Status};
use rune::{Cx, ElementInfo, Env, Runtime};
use std::sync::{Arc, atomic::{AtomicI64, AtomicUsize, Ordering}, mpsc};
use std::time::Duration;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
// a-connector-says-what-to-do.test.ts:8–15, 3 October 2026, 12:00 UTC.
const NOW: i64 = 1_791_028_800_000;

fn examples() -> Vec<Connector> {
    let new = |name: &str, location: &str, status, said: Option<&str>, elapsed, connected_ago: Option<i64>| Connector {
        name: name.into(), location: location.into(), status, said: said.map(str::to_owned),
        checked_in_ms: elapsed, last_connected_ms: connected_ago.map(|ms| NOW - ms),
    };
    vec![
        new("alpha", "https://alpha.example/mcp/v1?token=SECRET", Status::Connected, None, Some(2340), Some(5 * 60_000)),
        new("beta", "https://beta.example/mcp", Status::NeedsAuth, None, Some(2340), None),
        new("gamma", r"node C:\\srv\\gamma.js --api-key SECRET2 API_TOKEN=SECRET3", Status::Failed, None, Some(2340), None),
        new("delta", "https://delta.example/mcp", Status::TimedOut, None, None, Some(3 * 60 * 60_000)),
        new("epsilon", "https://epsilon.example/mcp", Status::Unreadable, Some("⏳ Pending approval"), None, None),
    ]
}

fn render(s: &State, _: &mut Cx<State>) -> El {
    col().w_full().child(section(s, &Palette::new(true)))
}

fn draw(all: Option<Vec<Connector>>) -> Runtime<State> {
    let mut s = State::default();
    s.connectors.connectors = all;
    s.connectors.clock_ms = Some(NOW);
    let mut rt = Runtime::new(s, render, (560.0, 620.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn words(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect(key);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

// case: says each state in words, with what to do
#[test]
fn says_each_state_in_words_with_what_to_do() {
    let rt = draw(Some(examples()));
    let shown = rt.elements();
    for expected in ["Connected", "Needs sign-in", "Not working", "Did not answer", "Unknown"] {
        assert!(shown.iter().any(|element| element.label.as_deref() == Some(expected)), "{shown:?}");
    }
    for (id, expected) in [
        ("beta", "Run /mcp in Claude Code and sign in to beta. Not seen connected since Locust started."),
        ("gamma", "Claude Code could not start or reach it. Not seen connected since Locust started."),
        ("delta", "It did not answer in 20 seconds. Check again in a moment. Last connected 3 h ago."),
        ("epsilon", "Claude Code said: “⏳ Pending approval” Not seen connected since Locust started."),
    ] {
        assert_eq!(element(&rt, &format!("connector-{id}-detail")).text.as_deref(), Some(expected));
    }
}

// case: says when it last worked
#[test]
fn says_when_it_last_worked() {
    let rt = draw(Some(examples()));
    assert_eq!(element(&rt, "connector-alpha-detail").text.as_deref(), Some("Last connected 5 min ago."));
    assert!(element(&rt, "connector-delta-detail").text.unwrap().ends_with("Last connected 3 h ago."));
    assert!(element(&rt, "connector-beta-detail").text.unwrap().ends_with("Not seen connected since Locust started."));
}

// case: says where a connector lives only as a host, or as a program on this computer
#[test]
fn shows_only_the_host_or_that_it_is_a_local_program() {
    let rt = draw(Some(examples()));
    assert_eq!(element(&rt, "connector-alpha-where").text.as_deref(), Some("alpha.example"));
    assert_eq!(element(&rt, "connector-gamma-where").text.as_deref(), Some("a program on this computer"));
}

// case: the report has names, states, timings and hosts, and nothing else
#[test]
fn copy_report_gives_no_path_arguments_or_environment() {
    let mut rt = draw(Some(examples()));
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    press(&mut rt, "connectors-copy-report");
    rt.frame(0.0);
    rt.frame(0.0);
    let report = board.text().expect("the press queued an actual clipboard write");
    let report = report.as_str();
    for expected in [
        "Locust connector report, 2026-10-03T12:00:00.000Z", "Last check took 2.3 s.",
        "- alpha (alpha.example): Connected. Last connected 5 min ago.",
        "- beta (beta.example): Needs sign-in.", "- gamma (a program on this computer): Not working.",
        "- delta (delta.example): Did not answer.", "- epsilon (epsilon.example): Unknown.",
    ] {
        assert!(report.contains(expected), "missing {expected}: {report}");
    }
    for private in ["SECRET", "token=", "/mcp/v1", "node ", "gamma.js", "--api-key", "API_TOKEN", r"C:\\srv"] {
        assert!(!report.contains(private), "copied {private}: {report}");
    }
    assert_eq!(element(&rt, "connector-notice").text.as_deref(), Some("Report copied: names, states, timings and hosts only."));
}

#[test]
fn a_report_that_becomes_unavailable_after_the_press_begins_is_not_copied() {
    let mut rt = draw(Some(examples()));
    let board = rune::clipboard::memory();
    board.set_text("keep this");
    rt.use_clipboard(&board);
    let (x, y) = rt.find("connectors-copy-report").unwrap();
    rt.pointer_down(x, y);
    rt.state.connectors.connectors = None;
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.frame(0.0);
    assert_eq!(board.text().map(|text| text.to_string()).as_deref(), Some("keep this"));
    assert!(rt.state.connectors.notice.is_none());
}

#[test]
fn a_check_that_becomes_pending_after_the_press_begins_does_not_ask_twice() {
    let mut rt = draw(Some(examples()));
    let (release, wait) = mpsc::channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    rt.state.connectors.reader = Some(Arc::new(Reader::new(
        Box::new(move |_| { let _ = wait.lock().unwrap().recv(); None }),
        Box::new(|| NOW),
    )));
    let (x, y) = rt.find("connectors-check-again").unwrap();
    rt.pointer_down(x, y);
    // The real in-flight flag changes while Rune still has the old active press handler.
    rt.state.connectors.reading = true;
    rt.pointer_up(x, y);
    rt.frame(0.0); // Rune dispatches the queued press before it draws the replacement control.
    assert!(!rt.state.connectors_job.is_pending(), "the stale Check again started another request");
    drop(release);
}

fn attach_reader(rt: &mut Runtime<State>, reader: Arc<Reader>) -> mpsc::Receiver<()> {
    let (woke, wake) = mpsc::channel();
    rt.state.connectors.reader = Some(reader);
    rt.state.connectors_job.set_waker(Arc::new(move || { let _ = woke.send(()); }));
    wake
}

fn complete(rt: &mut Runtime<State>, wake: &mpsc::Receiver<()>) {
    wake.recv_timeout(Duration::from_secs(2)).expect("the test's reader was not asked");
    rt.update(|s, _| { assert!(poll(s), "the answer was not adopted"); });
    rt.frame(0.0);
}

#[test]
fn automatic_health_reads_keep_the_recent_reading_and_ask_again_when_it_is_old() {
    let mut rt = draw(None);
    let count = Arc::new(AtomicUsize::new(0));
    let clock = Arc::new(AtomicI64::new(NOW));
    let reader = Arc::new(Reader::new(
        Box::new({
            let count = count.clone();
            move |_| {
                let name = if count.fetch_add(1, Ordering::SeqCst) == 0 { "before" } else { "after" };
                Some(Read::Text(format!("{name}: https://example.test/mcp - ✔ Connected")))
            }
        }),
        Box::new({ let clock = clock.clone(); move || clock.load(Ordering::SeqCst) }),
    ));
    let wake = attach_reader(&mut rt, reader);
    rt.update(|s, _| request_health(s, false));
    rt.frame(0.0);
    assert_eq!(element(&rt, "connector-reading-note").text.as_deref(), Some("Reading your connectors…"));
    assert!(words(&rt).contains(&"Checking…".into()));
    complete(&mut rt, &wake);
    assert!(rt.find("connector-before").is_some());
    rt.update(|s, _| request_health(s, false));
    rt.frame(0.0);
    complete(&mut rt, &wake);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert!(rt.find("connector-before").is_some());
    clock.store(NOW + 5 * 60_000, Ordering::SeqCst);
    rt.update(|s, _| request_health(s, false));
    rt.frame(0.0);
    complete(&mut rt, &wake);
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert!(rt.find("connector-after").is_some());
    assert!(rt.find("connector-before").is_none());
}

#[test]
fn job257_f4223_check_again_reads_the_connector_even_while_the_list_is_fresh() {
    let mut rt = draw(None);
    let reads = Arc::new(AtomicUsize::new(0));
    let reader = Arc::new(Reader::new(
        Box::new({
            let reads = reads.clone();
            move |_| {
                let name = if reads.fetch_add(1, Ordering::SeqCst) == 0 { "before" } else { "after" };
                Some(Read::Text(format!("{name}: https://example.test/mcp - ✔ Connected")))
            }
        }),
        Box::new(|| NOW), // no time at all elapses on the reader's clock
    ));
    let wake = attach_reader(&mut rt, reader);
    rt.update(|s, _| request_health(s, false));
    rt.frame(0.0);
    complete(&mut rt, &wake);
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    assert!(rt.find("connector-before").is_some());
    press(&mut rt, "connectors-check-again");
    complete(&mut rt, &wake);
    assert_eq!(reads.load(Ordering::SeqCst), 2, "explicit Check again reads past a still-fresh cache");
    assert!(rt.find("connector-after").is_some());
    assert!(rt.find("connector-before").is_none());
}

#[test]
fn an_add_or_remove_can_refresh_a_ready_reading_before_it_is_drawn() {
    let mut rt = draw(None);
    let reads = Arc::new(AtomicUsize::new(0));
    let reader = Arc::new(Reader::new(
        Box::new({
            let reads = reads.clone();
            move |_| {
                let name = if reads.fetch_add(1, Ordering::SeqCst) == 0 { "before" } else { "after" };
                Some(Read::Text(format!("{name}: https://example.test/mcp - ✔ Connected")))
            }
        }),
        Box::new(|| NOW),
    ));
    let wake = attach_reader(&mut rt, reader);
    rt.update(|s, _| request_health(s, false));
    wake.recv_timeout(Duration::from_secs(2)).expect("first reading did not land");
    assert!(rt.state.connectors.reading && !rt.state.connectors_job.is_pending());
    // Add and Undo send this invalidation before the settings poll has taken the previous answer.
    rt.update(|s, _| request_health(s, true));
    complete(&mut rt, &wake);
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    assert!(rt.find("connector-before").is_none());
    assert!(rt.find("connector-after").is_some());
}

fn css_rule(selector: &str) -> &'static str {
    SHELL.split_once(&format!("\n{selector} {{")).expect("Electron's selector").1.split_once('}').unwrap().0
}

fn css_px(rule: &str, declaration: &str) -> f32 {
    rule.lines().find_map(|line| {
        let (key, value) = line.trim().trim_end_matches(';').split_once(':')?;
        (key == declaration).then(|| value.trim().strip_suffix("px")?.parse().ok()).flatten()
    }).expect("Electron's px declaration")
}

#[test]
fn connector_rows_and_buttons_measure_against_electrons_settings_css() {
    let rt = draw(Some(examples()));
    let list = element(&rt, "connector-health-list");
    let first = element(&rt, "connector-alpha");
    let second = element(&rt, "connector-beta");
    let status = element(&rt, "connector-alpha-state");
    let name = element(&rt, "connector-alpha-name");
    let host = element(&rt, "connector-alpha-where");
    let detail = element(&rt, "connector-alpha-detail");
    let dot = element(&rt, "connector-alpha-dot");
    let row_rule = css_rule(".lc-connectorhealth__row");
    let pane = css_rule(".lc-settings__pane .lc-connectorhealth__row");
    assert!(row_rule.contains("grid-template-columns: 112px minmax(0, 1fr) auto;"));
    assert!(pane.contains("padding: 10px 0;") && pane.contains("background: transparent;"));
    let t = crate::look::tokens(true);
    assert_eq!(status.rect[2], 112.0);
    assert_eq!(name.rect[0], first.rect[0] + status.rect[2] + t.px("space-4"));
    assert_eq!(detail.rect[0], name.rect[0]);
    assert_eq!(host.rect[0] + host.rect[2], first.rect[0] + first.rect[2]);
    assert_eq!(first.rect[1], list.rect[1] + 1.0);
    assert_eq!(second.rect[1], first.rect[1] + first.rect[3]);
    assert_eq!(first.fill, Color::TRANSPARENT);
    assert_eq!(first.border_width, 0.0);
    assert!(SHELL.contains("currentColor 0 3px, transparent 3.5px"));
    assert_eq!(&dot.rect[2..], &[6.0, 6.0]);
    assert_eq!(dot.fill, t.color("green-text"));
    let check = element(&rt, "connectors-check-again");
    let copy = element(&rt, "connectors-copy-report");
    assert_eq!(check.rect[3], css_px(css_rule(".lc-button"), "height"));
    assert_eq!(check.radius, t.px("radius-control"));
    assert_eq!(check.border_width, 1.0);
    assert_eq!(check.border, t.color("border-control"));
    assert_eq!(check.fill, t.color("bg-control"));
    assert_eq!(copy.rect[0] - (check.rect[0] + check.rect[2]), t.px("space-3"));
}

#[test]
fn an_empty_list_is_not_a_failure_and_an_unread_list_cannot_be_copied() {
    let mut rt = draw(None);
    let copy = element(&rt, "connectors-copy-report");
    assert_eq!(copy.opacity, 0.5); // shell.css:710–713, .lc-button:disabled
    assert!(!copy.focusable);
    assert!(element(&rt, "connector-reading-note").text.unwrap().contains("could not be read just now"));
    rt.update(|s, _| { s.connectors.connectors = Some(vec![]); });
    rt.frame(0.0);
    assert_eq!(element(&rt, "connector-empty-note").text.as_deref(), Some("Your Claude Code has no connectors."));
    assert!(element(&rt, "connectors-copy-report").focusable);
}

// ConnectorHealth.tsx:56–60 and shell.css:13254–59: Chromium puts all three first lines on
// the 25px baseline in this fixture, although their line boxes are 18.59, 20.92 and 20.14 px.
#[test]
fn the_status_name_and_location_line_up_by_their_text_baseline() {
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut s = State::default();
            s.connectors.connectors = Some(examples());
            s.connectors.clock_ms = Some(NOW);
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            fonts.set_font_smoothing(smoothing);
            let mut rt = Runtime::with_text(s, |s, cx| col().child(section(s, &Palette::new(cx.system_dark()))),
                (544.0, 640.0), Env::new(dark, 1.0), fonts);
            rt.frame(0.0);
            let row = element(&rt, "connector-alpha");
            let word = element(&rt, "connector-alpha-state-word");
            let name = element(&rt, "connector-alpha-name");
            let place = element(&rt, "connector-alpha-where");
            assert!(word.rect[1] > place.rect[1] && place.rect[1] > name.rect[1]);
            let l = Look::new(dark);
            let body = l.t.px("text-body");
            let baseline = |e: &ElementInfo, face| {
                rt_baseline(e, &row, face)
            };
            let state_line = baseline(&word, rune::TextStyle { weight: 500.0, ..type_::LABEL });
            let name_line = baseline(&name, rune::TextStyle { size: body, ..type_::BODY }.lh(body * type_::LEADING));
            let place_line = baseline(&place, type_::BODY.mono());
            assert!((state_line - name_line).abs() < 0.02 && (place_line - name_line).abs() < 0.02,
                "{state_line}/{name_line}/{place_line}, {dark:?}/{smoothing:?}");
            assert!((name_line - 25.0).abs() < 0.6, "{name_line}, Electron reports 25.0");
            let dot = element(&rt, "connector-alpha-dot");
            assert!((dot.rect[1] + 3.0 - (word.rect[1] + word.rect[3] * 0.55)).abs() < 0.02);
            assert_eq!(word.rect[0] - row.rect[0], 0.0);
            assert_eq!(word.text.as_deref(), Some("Connected"));
            assert_eq!(element(&rt, "connector-beta-state-word").text.as_deref(), Some("Needs sign-in"));
        }
    }
}

fn rt_baseline(e: &ElementInfo, row: &ElementInfo, face: rune::TextStyle) -> f32 {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let layout = fonts.layout_rich(e.text.as_deref().unwrap(), &[], face, 1.0, None);
    e.rect[1] - row.rect[1] + layout.get(0).unwrap().metrics().baseline
}

#[test]
#[ignore = "optional Job 74 visual proof; run alone with LOCUST_CONNECTOR_BASELINE_SNAP"]
fn draw_the_real_connector_baselines_for_the_side_by_side() {
    let Ok(path) = std::env::var("LOCUST_CONNECTOR_BASELINE_SNAP") else { return };
    let theme = std::env::var("LOCUST_CONNECTOR_BASELINE_THEME").unwrap_or_else(|_| "dark".into());
    let mut s = State::default();
    s.connectors.connectors = Some(examples().into_iter().take(3).collect());
    s.connectors.clock_ms = Some(NOW);
    let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Connector baselines", (780.0, 440.0), State::default, |s, cx| {
            let p = Palette::new(cx.system_dark());
            col().w_full().h_full().padding(20.0).fill(p.bg)
                .child(col().w(544.0).child(section(s, &p)))
        })
    };
    let tree = std::path::Path::new(&path).with_extension("json");
    let args = ["--snap", &path, "--tree", tree.to_str().unwrap(), "--scale", "1", "--theme", &theme];
    let app = rune::App::new(spec).init(move || s).srgb_blend(true)
        .font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

// case: Screens.tsx:2686–2689 and ConnectorHealth.tsx:46–74, the report and its actions follow the policy switch.
#[test]
fn settings_connectors_places_health_and_its_actions_after_the_ask_row() {
    let mut s = State::default();
    s.connectors.connectors = Some(examples());
    s.connectors.clock_ms = Some(NOW);
    let mut rt = Runtime::new(s, |s, _| settings_section(s, &Palette::new(true)), (720.0, 960.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let ask = element(&rt, "settings-ask-connectors-row");
    let health = element(&rt, "connectors-health");
    let list = element(&rt, "connector-health-list");
    let check = element(&rt, "connectors-check-again");
    let copy = element(&rt, "connectors-copy-report");
    assert!(health.rect[1] >= ask.rect[1] + ask.rect[3]);
    assert!(check.rect[1] > list.rect[1] + list.rect[3]);
    assert_eq!(copy.rect[1], check.rect[1]);
}

// case: ConnectorHealth.tsx:48,50,74 and shell.css:25730–25736, the notes all use the small secondary Settings style.
#[test]
fn connector_health_displays_empty_reading_and_notice_as_secondary_notes() {
    let mut rt = draw(Some(Vec::new()));
    rt.update(|s, _| s.connectors.notice = Some("Report copied: names, states, timings and hosts only.".into()));
    rt.frame(0.0);
    let rule = SHELL.rsplit_once(".lc-settings__pane .lc-settings__note {").unwrap().1.split_once('}').unwrap().0;
    let size = css_px(rule, "font-size");
    for key in ["connector-empty-note", "connector-notice"] {
        let info = element(&rt, key);
        assert_eq!(info.text_color, Some(Look::new(true).c("text-secondary")));
        // Paragraph margins do not belong to the glyph line's box.
        assert!((info.rect[3] - size * 1.42).abs() <= 1.0, "{info:?}");
    }
    rt.update(|s, _| {
        s.connectors.connectors = None;
        s.connectors.reading = true;
    });
    rt.frame(0.0);
    let note = element(&rt, "connector-reading-note");
    assert_eq!(note.text.as_deref(), Some("Reading your connectors…"));
    assert_eq!(note.text_color, Some(Look::new(true).c("text-secondary")));
    assert!((note.rect[3] - size * 1.42).abs() <= 1.0, "{note:?}");
}

// case: ConnectorHealth.tsx state tone and shell.css:26142–26175 — each state's word and dot share its tone: green for
// connected, red for not working, amber for sign-in, no answer and unknown.
#[test]
fn each_connector_state_word_and_dot_take_its_tone() {
    let rt = draw(Some(examples()));
    let l = Look::new(true);
    for (name, ink) in [("alpha", "green-text"), ("beta", "amber-text"), ("gamma", "red-text"), ("delta", "amber-text"), ("epsilon", "amber-text")] {
        let word = element(&rt, &format!("connector-{name}-state-word"));
        let dot = element(&rt, &format!("connector-{name}-dot"));
        assert_eq!(word.text_color, Some(l.c(ink)), "{name}'s state word");
        assert_eq!(dot.fill, l.c(ink), "{name}'s dot");
    }
}

#[test]
fn job256_s2_first_unconfirmed_connector_read_is_not_a_known_empty_list() {
    let mut rt = Box::new(draw(None));
    let calls = Arc::new(AtomicUsize::new(0));
    let reader = Arc::new(Reader::new(
        Box::new({ let calls = calls.clone(); move |_| {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 { None }
            else { Some(Read::Text("No MCP servers configured.".into())) }
        }}), Box::new(|| NOW),
    ));
    let wake = attach_reader(&mut rt, reader);
    press(&mut rt, "connectors-check-again");
    complete(&mut rt, &wake);
    assert!(element(&rt, "connector-reading-note").text.unwrap().contains("could not be read just now"));
    assert!(rt.find("connector-empty-note").is_none());
    assert!(!element(&rt, "connectors-copy-report").focusable);
    press(&mut rt, "connectors-check-again");
    complete(&mut rt, &wake);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(element(&rt, "connector-empty-note").text.as_deref(), Some("Your Claude Code has no connectors."));
    assert!(element(&rt, "connectors-copy-report").focusable);
}
