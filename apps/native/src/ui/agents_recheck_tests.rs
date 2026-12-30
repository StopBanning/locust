//! The window asks again after a sweep that left an agent unanswered, every RECHECK, and gives up after
//! SWEEPS_BEFORE_GIVING_UP (App.tsx's give-up budget); only then does the chat box count the agents not answering.
//! Fixed 20 Nov: Rust swept once, so an agent past the first-screen deadline said "checking" until Settings opened.
use super::*;
use locust_core::agents::{Auth, Probe};

fn codex(status: Probe, checking: bool) -> Found {
    Found {
        id: "codex".into(),
        display_name: "Codex CLI".into(),
        installed: true,
        version: (status == Probe::Ready).then(|| "1.0.0".into()),
        auth: Auth::Unknown,
        ready: status == Probe::Ready,
        status,
        unsupported_note: None,
        through_cli: false,
        checking,
    }
}

fn window() -> rune::Runtime<State> {
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    s.demo = false;
    let mut rt = rune::Runtime::new(s, |s, _| section(s, &Palette::new(true)), (1100.0, 1400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn lands(rt: &mut rune::Runtime<State>, answer: Vec<Found>) {
    rt.update(move |s, _| s.settings_panel.agents_job.request((), move |()| Ok(answer)));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut landed = false;
    while !landed && std::time::Instant::now() < until {
        rt.update(|s, _| landed = poll(s));
        if !landed {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    assert!(landed, "the answer never landed");
    rt.frame(0.05);
}

#[test]
fn an_agent_that_does_not_answer_is_asked_again_and_the_box_waits() {
    let mut rt = window();
    let (armed, was_armed) = std::sync::mpsc::channel();
    RECHECK_CLOCK.with(|slot| *slot.borrow_mut() = Some(Box::new(move |due| {
        let _ = armed.send(due);
    })));
    lands(&mut rt, vec![codex(Probe::ProbeFailed, false)]);
    assert!(RECHECK_CLOCK.with(|slot| slot.borrow_mut().take().is_none()), "an unanswered agent must schedule a recheck");
    assert_eq!(was_armed.recv_timeout(std::time::Duration::from_secs(5)), Ok(std::time::Duration::from_secs(15)));
    assert_eq!(rt.state.settings_panel.agent_sweeps, 1);
    assert!(!rt.state.settings_panel.agents_gave_up, "one sweep is not giving up");
    assert_eq!(crate::composer_wiring::composer_placeholder(&rt.state), "Checking the AI agents on this machine…");
    assert_eq!(RECHECK, std::time::Duration::from_secs(15));
}

#[test]
fn after_four_sweeps_the_window_gives_up_and_the_box_counts() {
    let mut rt = window();
    for _ in 0..SWEEPS_BEFORE_GIVING_UP - 1 {
        lands(&mut rt, vec![codex(Probe::ProbeFailed, false)]);
        assert!(!rt.state.settings_panel.agents_gave_up);
    }
    lands(&mut rt, vec![codex(Probe::ProbeFailed, false)]);
    assert!(rt.state.settings_panel.agents_gave_up);
    let said = crate::composer_wiring::composer_placeholder(&rt.state);
    assert!(said.contains("An AI agent is installed but not answering"), "{said}");
}

/// A check still running is not a CLI that will not answer (App.tsx, 0.639; flipped 22 Nov from "counts as
/// unanswered", which was the bug Electron fixed): its own finish brings the answer, read back from the held one.
#[test]
fn an_agent_still_being_asked_does_not_spend_the_budget() {
    let mut rt = window();
    for _ in 0..SWEEPS_BEFORE_GIVING_UP {
        lands(&mut rt, vec![codex(Probe::Unknown, true)]);
    }
    assert!(!rt.state.settings_panel.agents_gave_up);
}

#[test]
fn an_answer_stops_the_asking() {
    let mut rt = window();
    lands(&mut rt, vec![codex(Probe::ProbeFailed, false)]);
    RECHECK_CLOCK.with(|slot| *slot.borrow_mut() = Some(Box::new(|_| {})));
    for _ in 0..SWEEPS_BEFORE_GIVING_UP {
        lands(&mut rt, vec![codex(Probe::Ready, false)]);
    }
    assert!(RECHECK_CLOCK.with(|slot| slot.borrow_mut().take().is_some()), "a ready answer must not schedule another recheck");
    assert!(!rt.state.settings_panel.agents_gave_up, "nothing is left to give up on");
    assert_eq!(crate::composer_wiring::composer_placeholder(&rt.state), "Message Codec…");
}

#[test]
fn check_again_gives_the_budget_back() {
    let mut rt = window();
    for _ in 0..SWEEPS_BEFORE_GIVING_UP {
        lands(&mut rt, vec![codex(Probe::ProbeFailed, false)]);
    }
    assert!(rt.state.settings_panel.agents_gave_up);
    let (x, y) = rt.find("agents-check-again").expect("Check again is drawn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert!(!rt.state.settings_panel.agents_gave_up);
    assert_eq!(rt.state.settings_panel.agent_sweeps, 0);
}

#[test]
fn a_refused_look_retries_at_fifteen_seconds_without_window_input() {
    use locust_core::discovery_service::{DiscoveryService, Seams};
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}, mpsc};
    use std::time::Duration;
    let mut rt = window();
    rt.state.settings_panel.agents = Some(vec![codex(Probe::Ready, false)]);
    let calls = Arc::new(AtomicUsize::new(0));
    let worker_calls = calls.clone();
    let mut answer = codex(Probe::Ready, false);
    answer.version = Some("2.0.0".into());
    use_discovery(DiscoveryService::new(Seams {
        probe: Box::new(move || {
            if worker_calls.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("stand-in refusal");
            }
            vec![answer.clone()]
        }),
        now: Box::new(|| 0),
        ttl_ms: 0,
        held: Box::new(|| None),
    }));

    let (clock, ticks) = mpsc::channel();
    let (observed, advanced) = mpsc::channel();
    RECHECK_CLOCK.with(|slot| *slot.borrow_mut() = Some(Box::new(move |due| {
        assert_eq!(due, Duration::from_secs(15));
        for elapsed in ticks {
            if elapsed >= due { return; }
            observed.send(()).unwrap();
        }
    })));
    let (wake, woke) = mpsc::channel();
    let answer_wake = wake.clone();
    rt.state.settings_panel.agents_job.set_waker(Arc::new(move || { let _ = answer_wake.send(()); }));
    rt.state.settings_panel.agents_recheck.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    let timeout = Duration::from_secs(5);
    rt.update(|s, _| request(s));
    woke.recv_timeout(timeout).unwrap();
    rt.update(|s, _| { assert!(poll(s)); });
    assert_eq!(rt.state.settings_panel.agent_sweeps, 0);
    assert_eq!(rt.state.settings_panel.agents.as_ref().unwrap()[0].version.as_deref(), Some("1.0.0"));

    clock.send(Duration::from_millis(14_999)).unwrap();
    advanced.recv_timeout(timeout).unwrap();
    assert!(woke.try_recv().is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    clock.send(Duration::from_secs(15)).unwrap();
    woke.recv_timeout(timeout).unwrap();
    // This look asks again, and a quick answer can already land in it; otherwise it lands in the next one.
    let mut landed = false;
    rt.update(|s, _| landed = poll(s));
    woke.recv_timeout(timeout).unwrap();
    rt.update(|s, _| landed |= poll(s));
    assert!(landed);
    rt.frame(0.0);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(rt.state.settings_panel.agent_sweeps, 1);
    assert_eq!(rt.state.settings_panel.agents.as_ref().unwrap()[0].version.as_deref(), Some("2.0.0"));
}

#[test]
fn settings_shows_three_notes_from_the_newest_run_that_said_anything() {
    use serde_json::json;
    use std::time::Duration;
    let dir = std::env::temp_dir().join(format!("agent-setup-notes-{}", locust_core::invariants::unique_nanos()));
    let store = locust_core::store::Store::new(dir.join("native"), dir.join("electron")).unwrap();
    let ledger = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger).unwrap();
    for (id, runtime, day, notes) in [
        ("old-notes", "codex", "01", vec!["Codex is ignoring 1 unrecognized configuration setting old"]),
        ("latest-notes", "codex", "02", vec![
            "Codex is ignoring 1 unrecognized configuration setting one",
            "Codex is ignoring 1 unrecognized configuration setting two",
            "Codex is ignoring 1 unrecognized configuration setting three",
            "Codex is ignoring 1 unrecognized configuration setting four",
        ]),
        ("no-notes", "codex", "03", vec!["An ordinary diagnostic"]),
        ("other-agent", "claude", "04", vec!["An ordinary diagnostic"]),
    ] {
        let mut file = json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
            "missionId":id,"prompt":"hello","runtime":runtime,"model":"sample","createdAt":format!("2026-01-{day}T00:00:00Z")
        }}).to_string();
        for (sequence, message) in notes.into_iter().enumerate() {
            file.push('\n');
            file.push_str(&json!({"schemaVersion":27,"recordType":"mission.event","event":{
                "sequence":sequence + 1,"type":"adapter.diagnostic","payload":{"message":message}
            }}).to_string());
        }
        std::fs::write(ledger.join(format!("{id}.jsonl")), format!("{file}\n")).unwrap();
    }
    let mut rt = window();
    let mut claude = codex(Probe::Ready, false);
    claude.id = "claude".into();
    claude.display_name = "Claude Code".into();
    rt.state.settings_panel.agents = Some(vec![codex(Probe::Ready, false), claude]);
    rt.state.ledger_summaries = locust_core::ledger::list_recent(&ledger, 20).into_iter()
        .map(|run| (run.mission_id.clone(), run)).collect::<std::collections::HashMap<_, _>>().into();
    rt.state.data = Some(store);
    crate::pages::show(&mut rt.state, crate::pages::Page::Settings);
    rt.state.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    let (wake, woke) = std::sync::mpsc::channel();
    rt.state.agent_setup_notes.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    // Through the section's own poll, the one the window runs.
    rt.update(|s, _| { poll(s); });
    woke.recv_timeout(Duration::from_secs(5)).unwrap();
    rt.update(|s, _| { assert!(poll(s)); });
    rt.settle_all();
    rt.frame(0.0);
    let drawn: Vec<_> = rt.elements().into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.starts_with("agents-setup-note-")))
        .filter_map(|e| e.text).collect();
    assert_eq!(drawn, [
        "Codex CLI says: Codex is ignoring 1 unrecognized configuration setting one",
        "Codex CLI says: Codex is ignoring 1 unrecognized configuration setting two",
        "Codex CLI says: Codex is ignoring 1 unrecognized configuration setting three",
    ]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Nothing more is asked of an agent that answered and is too old, so "Checking" stood in the box for good.
#[test]
fn an_agent_too_old_for_locust_is_named_in_the_box() {
    let mut rt = window();
    lands(&mut rt, vec![codex(Probe::Unsupported, false)]);
    assert_eq!(crate::composer_wiring::composer_placeholder(&rt.state), "Update Codex CLI to start\u{2026}");
    // One beside it that is still being asked may yet be ready.
    let other = Found { id: "claude".into(), display_name: "Claude Code".into(), ..codex(Probe::ProbeFailed, false) };
    lands(&mut rt, vec![codex(Probe::Unsupported, false), other]);
    assert_eq!(crate::composer_wiring::composer_placeholder(&rt.state), "Checking the AI agents on this machine\u{2026}");
}
