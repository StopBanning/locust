//! Electron's `a-turn-that-goes-quiet-says-so.test.tsx`, on the live line: five quiet minutes say so after the clock,
//! with Stop beside them, counted from when the runtime was LAST heard (missionView.ts `lastHeardAt`), never from the
//! turn's start. Colin, 29 Nov: "Thinking… 1h 11m" over "no word for 71 min · Stop" while the turn was writing.
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn rule(selector: &str) -> &'static str {
    let at = SHELL_CSS.rfind(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("shell.css has no {selector}"));
    let rest = &SHELL_CSS[at..];
    &rest[..rest.find('}').expect("a closed rule")]
}

/// A `--lc-*` token's px value from tokens.css (the first, the dark one).
fn token_px(name: &str) -> f32 {
    let at = TOKENS_CSS.find(&format!("--lc-{name}:")).unwrap_or_else(|| panic!("tokens.css has no {name}"));
    let rest = &TOKENS_CSS[at + name.len() + 6..];
    rest[..rest.find("px").expect("px")].trim().parse().expect("a number")
}

fn ago(minutes: f64) -> String {
    (chrono::Utc::now() - chrono::Duration::milliseconds((minutes * 60_000.0) as i64)).to_rfc3339()
}

/// A running turn that began `began` minutes ago, whose events are `events` and whose newest event was `heard` minutes
/// ago, drawn in the window (dark, 1215 wide).
fn turn(began: f64, heard: f64, events: &[serde_json::Value]) -> Vec<rune::ElementInfo> {
    turn_runtime(began, heard, events).elements().into_iter().filter(|e| !e.exiting).collect()
}

fn turn_runtime(began: f64, heard: f64, events: &[serde_json::Value]) -> Runtime<State> {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, true, false);
    let now = chrono::Utc::now();
    let before = |minutes: f64| (now - chrono::Duration::milliseconds((minutes * 60_000.0) as i64)).to_rfc3339();
    let started = before(began);
    s.scene_live_now_ms = Some(now.timestamp_millis());
    let pane = s.ledger.as_mut().expect("a conversation");
    pane.snapshot.live = locust_core::thread_view::live_line(events, true, &started, false);
    pane.snapshot.timings = vec![locust_core::time_marker::TurnTiming { before_item: 0, first_at: Some(started.clone()), last_at: Some(before(heard)) }];
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt
}

fn said(els: &[rune::ElementInfo]) -> String {
    els.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n")
}

fn keyed<'a>(els: &'a [rune::ElementInfo], key: &str) -> Option<&'a rune::ElementInfo> {
    els.iter().find(|e| e.key.as_deref() == Some(key))
}

fn message(text: &str, final_: bool) -> serde_json::Value {
    serde_json::json!({"type": "message.delta", "payload": {"itemId": "m1", "text": text, "final": final_}})
}

fn started() -> serde_json::Value {
    serde_json::json!({"type": "run.started", "payload": {}})
}

#[test]
fn says_so_after_five_minutes_without_a_word_with_stop_beside_it() {
    // case: says so after five minutes without a word, with Stop beside it
    let els = turn(10.0, 7.0, &[started(), message("ONE", true)]);
    let quiet = keyed(&els, "live-step-quiet").unwrap_or_else(|| panic!("no quiet note: {}", said(&els)));
    assert_eq!(keyed(&els, "live-step-quiet-note").and_then(|e| e.text.as_deref()), Some("no word for 7 min"));
    assert_eq!(keyed(&els, "live-step-quiet-dot").map(|e| (e.role, e.text.as_deref())), Some(("presentation", None)));
    let stop = keyed(&els, "live-step-quiet-stop").expect("Stop beside it");
    assert_eq!(stop.text.as_deref(), Some("Stop"));
    // After the clock, on the live line (ThreadItems.tsx: the clock, then the note).
    let clock = keyed(&els, "live-step-time").expect("the clock");
    assert!(clock.rect[0] < quiet.rect[0] && (clock.rect[1] + clock.rect[3] / 2.0 - (quiet.rect[1] + quiet.rect[3] / 2.0)).abs() < 2.0, "the note follows the clock on its line");
    // In amber (`.lc-livestep__quiet { color: var(--lc-amber-text) }`).
    assert!(rule(".lc-livestep__quiet").contains("color: var(--lc-amber-text);"));
    assert_eq!(stop.text_color, Some(crate::look::tokens(true).color("amber-text")));
}

#[test]
fn says_nothing_while_the_turn_is_heard_from_or_while_a_command_it_named_runs() {
    // case: says nothing while the turn is heard from, or while a command it named runs
    let heard = turn(10.0, 1.0, &[started(), message("Working on it", true)]);
    assert!(!said(&heard).contains("no word for"), "{}", said(&heard));
    // A command running for seven minutes: its line names what runs, and a test suite may take ten.
    let tool = serde_json::json!({"type": "tool.started", "payload": {"itemId": "c1", "toolKind": "tool_use", "name": "Bash", "phase": "started"}});
    let running = turn(10.0, 7.0, &[started(), tool]);
    assert!(!said(&running).contains("no word for"), "{}", said(&running));
}

#[test]
fn a_turn_still_writing_after_71_minutes_is_not_quiet() {
    // Colin, 29 Nov: the turn began 71 minutes ago and its text is still arriving (the newest event a minute old). The
    // window counted from the turn's start and said "no word for 71 min"; Electron counts from the newest event.
    let els = turn(71.0, 1.0, &[started(), message("Still writing the", false)]);
    assert!(!said(&els).contains("no word for"), "{}", said(&els));
    // And one that has said nothing at all yet is Starting, not quiet (missionView.ts: `spoken && lastHeardAt`).
    let unspoken = turn(10.0, 10.0, &[started()]);
    assert!(!said(&unspoken).contains("no word for"), "{}", said(&unspoken));
}

#[test]
fn the_clock_and_the_note_are_mono_captions_8_apart_on_the_live_line() {
    // .lc-livestep { gap: var(--lc-space-4) }; .lc-rail__meta { font-family: mono; font-size: --lc-text-mono-caption }
    assert!(rule(".lc-livestep").contains("gap: var(--lc-space-4);"));
    let meta = rule(".lc-rail__meta");
    assert!(meta.contains("font-family: var(--lc-font-mono);") && meta.contains("font-size: var(--lc-text-mono-caption);"), "{meta}");
    assert!(rule(".lc-livestep__clock::before").contains("content: '· ';"));
    let els = turn(10.0, 7.0, &[started(), message("ONE", true)]);
    let clock = keyed(&els, "live-step-time").expect("the clock");
    assert!(clock.text.as_deref().is_some_and(|t| t.ends_with('s') && !t.starts_with("· ")), "{:?}", clock.text);
    let clock_box = keyed(&els, "live-step-clock").expect("the clock and its CSS separator");
    assert_eq!(keyed(&els, "live-step-time-dot").map(|e| (e.role, e.text.as_deref())), Some(("presentation", None)));
    assert_eq!(RAIL_META.size, token_px("text-mono-caption"));
    let label = keyed(&els, "live-step-label").expect("the live word");
    let quiet = keyed(&els, "live-step-quiet").expect("the quiet note");
    let gap = token_px("space-4");
    assert!((clock_box.rect[0] - (label.rect[0] + label.rect[2]) - gap).abs() < 0.6, "the clock {gap} after the word");
    assert!((quiet.rect[0] - (clock.rect[0] + clock.rect[2]) - gap).abs() < 0.6, "the note {gap} after the clock");
    assert_eq!(LIVE_GAP, gap);
    assert_eq!(STOP_GAP, token_px("space-2"));
}

#[test]
fn no_working_row_sits_over_the_message_box_while_a_turn_runs() {
    // Electron draws nothing between the thread and the box while a turn runs; its live line says Working. The window's
    // own "Working…" status and pulsing dot sat at the box's left ("random working in the corner", Colin, 29 Nov).
    let els = turn(1.0, 0.0, &[started(), message("ONE", true)]);
    assert!(keyed(&els, "composer-status").is_none() && keyed(&els, "activity-dot").is_none(), "{}", said(&els));
    assert!(keyed(&els, "live-step-label").is_some(), "the live line says it instead");
}

#[test]
fn the_live_clock_counts_whole_minutes_and_unpadded_seconds_never_hours() {
    // ThreadItems.tsx `elapsedLabel`: `${seconds}s` under a minute, else `${minutes}m ${seconds % 60}s`. Colin's
    // 29 Nov screenshot read "1h 11m" where Electron reads "71m …".
    assert_eq!(live_clock(42_400), "42s");
    assert_eq!(live_clock(603_000), "10m 3s");
    assert_eq!(live_clock(4_263_000), "71m 3s");
    assert_eq!(live_clock(59_600), "1m 0s");
}

/// The quiet note's Stop is the turn's real Stop (`.lc-livestep__stop`, ThreadItems.tsx): pressing it asks the run to
/// stop, as the send seat's Stop does.
#[test]
fn the_quiet_notes_stop_stops_the_turn() {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, true, false);
    let began = ago(10.0);
    let pane = s.ledger.as_mut().expect("a conversation");
    pane.snapshot.live = locust_core::thread_view::live_line(&[started(), message("ONE", true)], true, &began, false);
    pane.snapshot.timings = vec![locust_core::time_marker::TurnTiming { before_item: 0, first_at: Some(began.clone()), last_at: Some(ago(7.0)) }];
    // A turn this window sent and whose run has no name yet: Stop is answered by remembering it (stop_press_ui), which
    // needs no engine, so the press is seen without stopping anything real.
    let (teammate, conversation) = (pane.header.id.clone(), pane.conversation.conversation_id.clone());
    s.demo = false; // a scene is a demo, which offers no Stop at all (main.rs can_stop)
    s.flight = Some(Flight { teammate_id: teammate, conversation_id: conversation, header: None, after_tip: None, message: Some("Go".into()) });
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    assert!(rt.state.stop_when_named.is_none());
    let (x, y) = rt.find("live-step-quiet-stop").expect("Stop on the quiet line");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    assert!(rt.state.stop_when_named.is_some(), "the press reached Stop: {:?}", rt.state.status);
}

#[test]
fn the_mounted_timer_keeps_its_css_pseudo_content_out_of_the_duration() {
    // ThreadItems.tsx:1233 and shell.css:10157–10164: the label contains
    // just elapsed.label; the generated dot and following space take their
    // inline advance before the duration, not another flex gap.
    assert!(rule(".lc-livestep__clock").contains("white-space: nowrap;"));
    assert!(rule(".lc-livestep__clock::before").contains("content: '· ';"));
    let els = turn(0.05, 0.0, &[started(), message("ONE", true)]);
    let elapsed = keyed(&els, "live-step-time").expect("the duration");
    assert_eq!(elapsed.text.as_deref(), Some("3s"));
    assert_eq!(elapsed.text_color, Some(crate::look::tokens(true).color("text-muted")));
    let dot = keyed(&els, "live-step-time-dot").expect("the generated separator");
    assert_eq!((dot.role, dot.text.as_deref()), ("presentation", None));
    assert_eq!(dot.text_color, elapsed.text_color);
    let label = keyed(&els, "live-step-label").expect("the live word");
    let advance = rune::text::advance("· ·", RAIL_META) - rune::text::advance("·", RAIL_META);
    assert!((elapsed.rect[0] - dot.rect[0] - advance).abs() < 0.05, "one dot and its space");
    assert!((dot.rect[0] - label.rect[0] - label.rect[2] - token_px("space-4")).abs() < 0.05,
        "only the clock group gets the live row's outer gap");
    assert_eq!(dot.rect[1], elapsed.rect[1]);
}

#[test]
fn the_mounted_quiet_stop_follows_the_unrounded_mono_note_at_the_css_margin() {
    // ThreadItems.tsx:1239–1247, shell.css:4029–4037,10167–10179:
    // generated dot, then the inline note, then a font-inheriting Stop button.
    assert!(rule(".lc-livestep__quiet::before").contains("content: '· ';"));
    assert!(rule(".lc-livestep__stop").contains("margin-left: var(--lc-space-2);"));
    assert!(rule(".lc-linkbutton").contains("font: inherit;"));
    let els = turn(10.0, 7.0, &[started(), message("ONE", true)]);
    let quiet = keyed(&els, "live-step-quiet").expect("the quiet note group");
    let note = keyed(&els, "live-step-quiet-note").expect("the visible note, without generated content");
    let stop = keyed(&els, "live-step-quiet-stop").expect("the Stop button");
    let dot = keyed(&els, "live-step-quiet-dot").expect("the generated separator");
    assert_eq!(note.text.as_deref(), Some("no word for 7 min"));
    assert_eq!((dot.role, dot.text.as_deref()), ("presentation", None));
    let amber = Some(crate::look::tokens(true).color("amber-text"));
    assert_eq!([dot.text_color, note.text_color, stop.text_color], [amber; 3]);
    let advance = rune::text::advance("· no word for 7 min", RAIL_META);
    assert!((stop.rect[0] - quiet.rect[0] - advance - token_px("space-2")).abs() < 0.05,
        "the inline quiet words use their own fractional advance, then the link's CSS margin");
    assert_eq!([note.rect[1], note.rect[3]], [stop.rect[1], stop.rect[3]],
        "Stop and the note use the same inherited font and line box");
}


// ThreadItems.tsx:1233,1239–1247 and shell.css:10162–10175: the plain
// source words and both painted pseudo glyphs are separately observable.
#[test]
fn the_clock_and_quiet_separators_paint_without_exporting_words() {
    let rt = turn_runtime(10.0, 7.0, &[started(), message("ONE", true)]);
    let els = rt.elements();
    let a11y = rune::a11y::dump::json(&rt.accessibility_tree(), false).to_string();
    for key in ["live-step-time-dot", "live-step-quiet-dot"] {
        let dot = keyed(&els, key).unwrap_or_else(|| panic!("the generated box for {key}"));
        assert_eq!((dot.role, dot.text.as_deref()), ("presentation", None));
        assert!(!a11y.contains(key), "the pseudo glyph is not a spoken label");
        let [x, y, w, h] = dot.rect;
        let ink = dot.text_color.expect("generated glyph ink").premul(1.0);
        assert!(rt.instances.iter().any(|g| {
            let [gx, gy, gw, gh] = g.rect;
            let (cx, cy) = (gx + gw / 2.0, gy + gh / 2.0);
            g.params[1] == rune::render::KIND_GLYPH && g.fill == ink
                && (x..x + w).contains(&cx) && (y..y + h).contains(&cy)
        }), "{key}: its ink still paints a glyph inside the authored inline box");
    }
}
