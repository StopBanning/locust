//! The actual Send and Stop controls, with the host replies deliberately held between frames.
use super::*;
use std::sync::mpsc;

const WORDS: &str = "Check the build output";
const REFUSAL: &str = "The host refused to start this turn.";

fn window(s: State) -> Box<rune::Runtime<State>> {
    let dark = s.appearance.unwrap_or(true);
    let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1215.0, 800.0), rune::Env::new(dark, 1.0)));
    let (sans, mono) = crate::look::FAMILIES;
    rt.set_font_families(sans, mono);
    rt.frame(0.0);
    for _ in 0..4 { rt.frame(0.08); }
    rt
}

fn click(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn has(rt: &rune::Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn shown(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no drawn {key}"))
}

fn send_state(follow_up: bool, dark: bool) -> State {
    let mut s = State::default();
    if follow_up {
        ledger_transcript_scene(&mut s);
    } else {
        crate::scenes::empty_scene(&mut s);
    }
    seed_picture_agents(&mut s);
    s.demo = false;
    s.appearance = Some(dark);
    s.selected_ready = true;
    s.route_can_run = true;
    s.browser.initialized = true;
    pages::show(&mut s, pages::Page::Conversation);
    sync_draft_key(&mut s);
    s.draft.replace_text(WORDS);
    s
}

fn send_while_host_is_paused(follow_up: bool) -> (Box<rune::Runtime<State>>, mpsc::Sender<()>, mpsc::Receiver<()>) {
    let mut s = send_state(follow_up, true);
    let (request, seen) = mpsc::channel();
    let (finish, hold) = mpsc::channel();
    let hold = std::sync::Mutex::new(hold);
    s.test_send = Some(Arc::new(move |_, prompt| {
        request.send(prompt).unwrap();
        let _ = hold.lock().unwrap().recv_timeout(Duration::from_secs(8));
        Err(REFUSAL.to_owned())
    }));
    let (waker, wake) = mpsc::channel();
    s.sending.set_waker(Arc::new(move || { let _ = waker.send(()); }));
    let mut rt = window(s);
    click(&mut rt, "send");
    assert_eq!(seen.recv_timeout(Duration::from_secs(3)).unwrap(), WORDS);
    assert!(rt.state.sending.is_pending());
    assert_eq!(rt.state.draft.text, "", "the composer clears before the host answers");
    (rt, finish, wake)
}

fn assert_starting_in_thread(rt: &rune::Runtime<State>) {
    let words = shown(rt, "live-step-label");
    assert_eq!(words.text.as_deref().or(words.label.as_deref()), Some("Starting…"));
    let clock = shown(rt, "live-step-time");
    assert_eq!(clock.text.as_deref(), Some("0s"));
    assert_eq!((shown(rt, "live-step-time-dot").role, shown(rt, "live-step-time-dot").text.as_deref()), ("presentation", None));
    assert!(clock.rect[0] >= words.rect[0] + words.rect[2], "clock follows the starting word");
    assert!(words.path.contains("/messages/") && !words.path.contains("/composer-box/"),
        "Starting belongs in the thread, not the composer: {}", words.path);
}

// Electron 3f8b2e0b2 App.tsx:5827–5843; Thread.tsx:527–545; missionView.ts:4393;
// Composer.tsx:1301–1315,1821–1828: the first render is a starting thread, not a second notice over the box.
#[test]
fn the_first_send_speaks_once_in_the_thread_while_its_host_has_not_answered() {
    let (rt, _hold, _wake) = send_while_host_is_paused(false);
    assert_starting_in_thread(&rt);
    assert!(rt.elements().iter().any(|e| !e.exiting && e.path.contains("-person-bubble")
        && e.text.as_deref() == Some(WORDS)), "the prompt is in its bubble on the first send frame");
    assert!(!has(&rt, "composer-status"), "Sending… is not a second status line");
}

#[test]
fn a_follow_up_starts_in_the_thread_before_its_new_ledger_arrives() {
    let (rt, _hold, _wake) = send_while_host_is_paused(true);
    assert_eq!(rt.state.ledger.as_ref().unwrap().snapshot.tip, "synthetic-ledger",
        "the transcript still shows the previous saved turn");
    assert_starting_in_thread(&rt);
    assert!(!has(&rt, "composer-status"), "the previous ledger must not move the start status to the box");
}

#[test]
fn a_host_refusal_can_still_speak_at_the_composer_and_return_the_draft() {
    let (mut rt, finish, wake) = send_while_host_is_paused(false);
    finish.send(()).unwrap();
    wake.recv_timeout(Duration::from_secs(3)).unwrap();
    rt.update(|s, tx| { poll(s, 1.0, tx); });
    rt.frame(0.016);
    assert!(!has(&rt, "live-step-label"), "the refused turn is no longer starting");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(REFUSAL))),
        "an actual refusal is still visible");
    assert_eq!(rt.state.draft.text, WORDS);
}

// Electron 3f8b2e0b2 App.tsx:6329–6344; Composer.tsx:2315–2333.
#[test]
fn stopping_a_starting_turn_disables_its_only_button_without_a_box_notice() {
    let (mut rt, _hold, _wake) = send_while_host_is_paused(false);
    // Composer.tsx:108,685–691 refuses the immediate second click of a double-click.
    // Let the first action settle before making a separate Stop press.
    for _ in 0..8 { rt.frame(0.09); }
    let live = shown(&rt, "send");
    assert_eq!(live.label.as_deref(), Some("Stop the running reply"));
    assert!(has(&rt, "stop-beam-canvas"), "before Stop the live beam is moving");
    click(&mut rt, "send");
    assert!(rt.state.stop_when_named.is_some(), "the real Stop control remembers the press");
    let stopped = shown(&rt, "send");
    assert_eq!(stopped.label.as_deref(), live.label.as_deref());
    assert!(!stopped.focusable, "the current Stop control is disabled while cancelling");
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let opacity: f32 = css.split_once(".lc-send:disabled {").unwrap().1.split_once('}').unwrap().0
        .split_once("opacity:").unwrap().1.split_once(';').unwrap().0.trim().parse().unwrap();
    assert!((stopped.opacity - opacity).abs() < 0.002, "disabled Stop uses Electron's subdued opacity");
    assert!(!has(&rt, "stop-beam-canvas"), "the disabled Stop does not keep a moving beam");
    assert!(!has(&rt, "composer-status"), "there is no second status over the box");
}

#[test]
fn an_actual_error_keeps_its_own_status_even_if_it_uses_the_same_word() {
    let mut s = send_state(false, true);
    s.status = "Codec: Sending…".into();
    s.status_tone = StatusTone::Red;
    let rt = window(s);
    assert!(has(&rt, "composer-status"), "the filter only removes the window's muted progress message");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Codec: Sending…")));
}

#[test]
#[ignore = "Job 161 comparison frames; set JOB161_COMPOSER_SNAP, JOB161_COMPOSER_THEME and JOB161_COMPOSER_PHASE"]
fn capture_job161_composer_transition() {
    let Ok(out) = std::env::var("JOB161_COMPOSER_SNAP") else { return };
    let theme = std::env::var("JOB161_COMPOSER_THEME").unwrap_or_else(|_| "dark".into());
    let phase = std::env::var("JOB161_COMPOSER_PHASE").unwrap_or_else(|_| "send".into());
    let at = match phase.as_str() {
        "send" => "0.94", // The engine is still held; let unrelated window motion settle.
        "settled" => "0.64",
        _ => "0.55",
    };
    let tree = std::path::Path::new(&out).with_extension("json");
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        poll: Some(|s: &mut State, t, tx| {
            if t < 0.50 { return false }
            if s.test_send.is_some() {
                if s.flight.is_some() { return false }
                submit_composer(s, tx, false);
                return true;
            }
            // Deterministic host frames for this capture only. The tests above and in stop_press_ui_tests
            // press through the real controls and poll the transport's reply.
            if s.status != "Stop requested" && s.flight.is_some() {
                s.stopping.request("m_1".to_owned(), |id| {
                    std::thread::sleep(Duration::from_secs(8));
                    (id, Ok("Stop requested".to_owned()))
                });
                s.status = "Stop requested".into();
                s.status_tone = StatusTone::Muted;
                return true;
            }
            if t >= 0.62 && s.flight.take().is_some() {
                s.stopping.cancel();
                s.own_turn = None;
                let pane = s.ledger.as_mut().unwrap();
                pane.snapshot.running = false;
                pane.snapshot.live = None;
                return true;
            }
            false
        }),
        ..rune::tooling::AppSpec::new("Composer transition", (1215.0, 800.0), State::default, crate::view)
    };
    let dark = theme == "dark";
    let app = rune::App::new(spec).init(move || {
        if phase == "send" {
            let mut s = send_state(false, dark);
            s.test_send = Some(Arc::new(|_, _| {
                std::thread::sleep(Duration::from_secs(8));
                Err(REFUSAL.to_owned())
            }));
            return s;
        }
        let mut s = crate::messages::tests_live_state();
        pages::show(&mut s, pages::Page::Conversation);
        s.appearance = Some(dark);
        // Reuse the window's owned-run view fixture without starting a real engine.
        // The fake Native engine and its real acknowledgement are tested separately.
        s.own_turn = Some(OwnTurn { conversation: "m_1".into(), tip: Some("m_1".into()), before: None });
        s.status = "Ready".into();
        s.status_tone = StatusTone::Muted;
        s.home.splash_open = false;
        s.browser.initialized = true;
        s.flight = Some(Flight {
            teammate_id: "tm_codec".into(), conversation_id: Some("m_1".into()),
            header: None, after_tip: None, message: None,
        });
        let pane = s.ledger.as_mut().unwrap();
        pane.snapshot.tip = "m_1".into();
        pane.due = f64::INFINITY;
        pane.items = vec![ledger::Item::User(WORDS.into())];
        s.teammates = vec![pane.header.clone()];
        let events = [crate::scenes::live_event("tool.started", serde_json::json!({
            "itemId":"tool", "name":"shell", "toolKind":"command_execution", "command":"sleep 20 && echo done"
        }))];
        crate::scenes::live_from(&mut s, &events, 0);
        s
    }).srgb_blend(true).font_smoothing(type_::SMOOTHING);
    let args = ["--snap", &out, "--tree", tree.to_str().unwrap(), "--scale", "1", "--at", at, "--theme", &theme];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}
