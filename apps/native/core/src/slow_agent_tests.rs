//! Slow-agent deadline parity tests (Electron `main/a-slow-agent-holds-nothing-up.test.ts`).

use crate::agents::{
    Auth, FIRST_SCREEN_DEADLINE, Found, Integration, OutstandingChecks, Probe, SweepCheck,
    discover_for_start_over, keep_what_was_answered, pending_found, row_status, settle_within, sweep_has_pending_agent,
};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

fn record(id: &str, status: Probe) -> Found {
    Found {
        id: id.into(),
        display_name: id.into(),
        installed: true,
        version: None,
        auth: match status {
            Probe::Ready => Auth::Authenticated,
            Probe::AuthRequired => Auth::Unauthenticated,
            _ => Auth::Unknown,
        },
        ready: status == Probe::Ready,
        status,
        unsupported_note: None,
        through_cli: false,
        checking: false,
    }
}

fn instant(id: &str, status: Probe) -> SweepCheck {
    let val = record(id, status);
    let name = id.to_owned();
    let id_owned = id.to_owned();
    SweepCheck {
        id: id.into(),
        run: Box::new(move |located| {
            located();
            Some(val)
        }),
        pending: Box::new(move || pending_found(&id_owned, &name)),
    }
}

struct Gate {
    pair: Arc<(Mutex<Option<Option<Found>>>, Condvar)>,
}

impl Gate {
    fn new() -> Self {
        Self {
            pair: Arc::new((Mutex::new(None), Condvar::new())),
        }
    }

    fn release(&self, value: Option<Found>) {
        let (lock, cv) = &*self.pair;
        let mut g = lock.lock().unwrap();
        *g = Some(value);
        cv.notify_all();
    }

    fn check(&self, id: &str) -> SweepCheck {
        let pair = Arc::clone(&self.pair);
        let id_owned = id.to_owned();
        let name = id.to_owned();
        SweepCheck {
            id: id.into(),
            run: Box::new(move |located| {
                located();
                let (lock, cv) = &*pair;
                let mut g = lock.lock().unwrap();
                while g.is_none() {
                    g = cv.wait(g).unwrap();
                }
                g.as_ref().cloned().flatten()
            }),
            pending: Box::new(move || pending_found(&id_owned, &name)),
        }
    }
}

#[test]
fn first_screen_deadline_is_the_fast_agents_time() {
    assert!(FIRST_SCREEN_DEADLINE >= Duration::from_millis(1_500));
    assert!(FIRST_SCREEN_DEADLINE <= Duration::from_millis(4_000));
}

#[test]
fn released_the_moment_every_agent_has_answered_not_at_deadline() {
    let started = Instant::now();
    let settled = settle_within(
        vec![instant("claude", Probe::Ready), instant("codex", Probe::Ready)],
        Duration::from_secs(5),
        |_, _| {},
    );
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(settled.answers.len(), 2);
    assert_eq!(settled.answers[0].id, "claude");
    assert_eq!(settled.answers[1].id, "codex");
    assert!(settled.left.is_empty());
}

// case: goes on without a slow agent at the deadline: the others are exactly what they were, and the slow one is shown as being checked
// Electron: apps/desktop/src/main/a-slow-agent-holds-nothing-up.test.ts:60–75.
#[test]
fn goes_on_without_a_slow_agent_at_the_deadline_and_shows_checking() {
    let opencode = Gate::new();
    let started = Instant::now();
    let settled = settle_within(
        vec![
            instant("claude", Probe::Ready),
            opencode.check("opencode"),
            instant("codex", Probe::AuthRequired),
        ],
        Duration::from_millis(40),
        |_, _| {},
    );
    let waited = started.elapsed();
    assert!(waited >= Duration::from_millis(30));
    assert!(waited < Duration::from_secs(1));
    assert_eq!(settled.answers[0], record("claude", Probe::Ready));
    assert_eq!(settled.answers[1], pending_found("opencode", "opencode"));
    assert_eq!(settled.answers[2], record("codex", Probe::AuthRequired));
    assert_eq!(settled.left.keys().map(String::as_str).collect::<Vec<_>>(), vec!["opencode"]);
    opencode.release(Some(record("opencode", Probe::Ready)));
}

#[test]
fn does_not_let_one_slow_agent_delay_another() {
    let cursor = Gate::new();
    let opencode = Gate::new();
    let settled = settle_within(
        vec![cursor.check("cursor"), instant("claude", Probe::Ready), opencode.check("opencode")],
        Duration::from_millis(30),
        |_, _| {},
    );
    let ids: Vec<&str> = settled.answers.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, vec!["cursor", "claude", "opencode"]);
    assert_eq!(settled.answers[1], record("claude", Probe::Ready));
    assert!(settled.left.contains_key("cursor"));
    assert!(settled.left.contains_key("opencode"));
    cursor.release(None);
    opencode.release(None);
}

#[test]
fn hands_over_a_late_answer_once_when_it_lands() {
    let heard: Arc<Mutex<Vec<(String, Option<Found>)>>> = Arc::new(Mutex::new(Vec::new()));
    let heard_cb = Arc::clone(&heard);
    let opencode = Gate::new();
    let settled = settle_within(
        vec![instant("claude", Probe::Ready), opencode.check("opencode")],
        Duration::from_millis(20),
        move |id, answer| {
            heard_cb.lock().unwrap().push((id.to_owned(), answer.cloned()));
        },
    );
    assert!(heard.lock().unwrap().is_empty());
    let real = record("opencode", Probe::Ready);
    opencode.release(Some(real.clone()));
    assert_eq!(settled.left.get("opencode").unwrap().wait(), Some(real.clone()));
    // Waited for, not slept on: the hand-over runs on its own thread, and 20 ms lost the race under a full gate (20 Nov).
    crate::load_waits::wait_for("the late answer to be handed over", || !heard.lock().unwrap().is_empty());
    std::thread::sleep(Duration::from_millis(20));
    let logged = heard.lock().unwrap();
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0], ("opencode".into(), Some(real)));
}

#[test]
fn tells_nobody_later_about_an_agent_that_answered_in_time() {
    let heard: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let heard_cb = Arc::clone(&heard);
    let claude = Gate::new();
    claude.release(Some(record("claude", Probe::Ready)));
    let _settled = settle_within(vec![claude.check("claude")], Duration::from_millis(500), move |id, _| {
        heard_cb.lock().unwrap().push(id.to_owned());
    });
    std::thread::sleep(Duration::from_millis(20));
    assert!(heard.lock().unwrap().is_empty());
}

// case: reads a hung agent as not answered -- not signed out, not missing -- and a failed one is reported without losing the rest
// Electron: apps/desktop/src/main/a-slow-agent-holds-nothing-up.test.ts:111–123.
#[test]
fn reads_a_hung_agent_as_checking_and_a_failed_one_reports_none() {
    let muse = Gate::new();
    let cursor = Gate::new();
    let heard: Arc<Mutex<Vec<(String, Option<Found>)>>> = Arc::new(Mutex::new(Vec::new()));
    let heard_cb = Arc::clone(&heard);
    let settled = settle_within(
        vec![instant("codex", Probe::Ready), muse.check("muse"), cursor.check("cursor")],
        Duration::from_millis(20),
        move |id, ans| heard_cb.lock().unwrap().push((id.to_owned(), ans.cloned())),
    );
    let shown = &settled.answers[1];
    assert!(shown.installed && shown.checking && !shown.ready);
    assert_eq!(shown.id, "muse");
    assert_eq!((&shown.status, &shown.auth), (&Probe::ProbeFailed, &Auth::Unknown));
    assert_eq!(row_status(shown, Integration::Live, false, None).tag, "CHECKING");
    assert_eq!(settled.answers[2], pending_found("cursor", "cursor"));
    cursor.release(None);
    assert_eq!(settled.left["cursor"].wait(), None);
    let until = Instant::now() + Duration::from_secs(2);
    while heard.lock().unwrap().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(1));
    }
    let logged = heard.lock().unwrap().clone();
    assert_eq!(logged, vec![("cursor".into(), None)]);
    assert!(!logged.iter().any(|(id, _)| id == "muse"));
    muse.release(None);
}

#[test]
fn leaves_an_agent_with_no_answer_out_of_the_sweep() {
    let none = SweepCheck {
        id: "antigravity".into(),
        run: Box::new(|located| {
            located();
            None
        }),
        pending: Box::new(|| pending_found("antigravity", "Antigravity")),
    };
    let settled = settle_within(vec![none, instant("claude", Probe::Ready)], Duration::from_millis(50), |_, _| {});
    assert_eq!(settled.answers, vec![record("claude", Probe::Ready)]);
}

// case: learns whether a slow agent is installed before showing it, and only waits for that lookup
// Electron: apps/desktop/src/main/a-slow-agent-holds-nothing-up.test.ts:134–147.
#[test]
fn waits_for_located_past_the_deadline_before_calling_pending() {
    let (looking, started) = std::sync::mpsc::channel();
    let (release_answer, keep_checking) = std::sync::mpsc::channel();
    let (show, shown) = std::sync::mpsc::channel();
    let loc_pair = Arc::new((Mutex::new(false), Condvar::new()));
    let loc_pair_run = Arc::clone(&loc_pair);
    let shown_at = Arc::new(Mutex::new(false));
    let shown_cb = Arc::clone(&shown_at);
    let check = SweepCheck {
        id: "opencode".into(),
        run: Box::new(move |located| {
            let (lock, cv) = &*loc_pair_run;
            let mut g = lock.lock().unwrap();
            looking.send(()).unwrap();
            while !*g {
                g = cv.wait(g).unwrap();
            }
            located();
            let _ = keep_checking.recv_timeout(Duration::from_secs(3));
            Some(record("opencode", Probe::Ready))
        }),
        pending: Box::new(move || {
            *shown_cb.lock().unwrap() = true;
            pending_found("opencode", "opencode")
        }),
    };
    let handle = std::thread::spawn(move || {
        show.send(settle_within(vec![check], Duration::from_millis(10), |_, _| {})).unwrap();
    });
    started.recv_timeout(Duration::from_secs(2)).expect("the PATH lookup started");
    let early = shown.recv_timeout(Duration::from_millis(40));
    let displayed_early = *shown_at.lock().unwrap();
    {
        let (lock, cv) = &*loc_pair;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    assert!(!displayed_early, "no pending row appears before the PATH lookup");
    assert!(matches!(early, Err(std::sync::mpsc::RecvTimeoutError::Timeout)), "no pending row appears before the PATH lookup");
    let settled = shown.recv_timeout(Duration::from_secs(2)).expect("waits only for the PATH lookup, not the result");
    release_answer.send(()).unwrap();
    handle.join().unwrap();
    assert!(*shown_at.lock().unwrap());
    assert_eq!(settled.answers, vec![pending_found("opencode", "opencode")]);
}

#[test]
fn pending_agent_marks_sweep_incomplete_for_model_cache() {
    assert!(sweep_has_pending_agent(&[pending_found("opencode", "OpenCode")]));
    assert!(!sweep_has_pending_agent(&[record("copilot", Probe::Ready)]));
    let mut not_installed = pending_found("opencode", "OpenCode");
    not_installed.installed = false;
    assert!(!sweep_has_pending_agent(&[not_installed]));
}

#[test]
fn start_waits_for_that_agents_own_check_and_no_other() {
    let opencode = Gate::new();
    let settled = settle_within(
        vec![instant("claude", Probe::Ready), opencode.check("opencode")],
        Duration::from_millis(20),
        |_, _| {},
    );
    let mut held = OutstandingChecks::default();
    held.set(settled.left.get("opencode").unwrap().clone());

    let started = Instant::now();
    assert_eq!(held.for_start(Some("claude"), &settled.answers), settled.answers);
    assert_eq!(held.for_start(None, &settled.answers), settled.answers);
    assert!(started.elapsed() < Duration::from_millis(500));

    let real = record("opencode", Probe::Ready);
    opencode.release(Some(real.clone()));
    let updated = held.for_start(Some("opencode"), &settled.answers);
    assert_eq!(updated, vec![record("claude", Probe::Ready), real]);
}

#[test]
fn keeps_last_definite_answer_when_later_sweep_goes_on_without_it() {
    let cursor = Gate::new();
    let settled = settle_within(
        vec![instant("claude", Probe::Ready), cursor.check("cursor")],
        Duration::from_millis(20),
        |_, _| {},
    );
    let answered_ready = record("cursor", Probe::Ready);
    let shown = keep_what_was_answered(&settled, &[answered_ready.clone(), record("claude", Probe::Ready)]);
    assert_eq!(shown[0], settled.answers[0]);
    assert_eq!(shown[1], answered_ready);

    // Keeps signed-out too, but never an indefinite/offline answer.
    let signed_out = record("cursor", Probe::AuthRequired);
    let offline = record("gemini", Probe::Offline);
    let settled2 = settle_within(
        vec![Gate::new().check("cursor"), Gate::new().check("opencode"), Gate::new().check("gemini")],
        Duration::from_millis(15),
        |_, _| {},
    );
    let shown2 = keep_what_was_answered(&settled2, &[signed_out.clone(), pending_found("opencode", "opencode"), offline]);
    assert_eq!(shown2[0], signed_out);
    assert_eq!(shown2[1], pending_found("opencode", "opencode"));
    assert_eq!(shown2[2], pending_found("gemini", "gemini"));

    // A start does not wait for an agent shown from its last definite answer.
    let mut held = OutstandingChecks::default();
    held.set(settled.left.get("cursor").unwrap().clone());
    let started = Instant::now();
    assert_eq!(held.for_start(Some("cursor"), &[answered_ready.clone()]), vec![answered_ready]);
    assert!(started.elapsed() < Duration::from_millis(500));
    cursor.release(None);
}

// case: is not kept as the model list: asked again once the agent has answered, because the list was built without it
// Electron: apps/desktop/src/main/a-slow-agent-holds-nothing-up.test.ts:152–157, model-catalog.ts:573–585,748.
#[test]
fn the_picker_rebuilds_a_catalog_built_during_a_pending_discovery() {
    use crate::models::{Listed, kept_catalog, read_after_discovery};

    let cache = Mutex::new(None);
    let held = Mutex::new(vec![pending_found("opencode", "OpenCode")]);
    let first = kept_catalog(&cache, || {
        read_after_discovery(|| Some(held.lock().unwrap().clone()), || {
            // The discovery answer lands while an independent model list is still working.
            *held.lock().unwrap() = vec![record("opencode", Probe::Ready)];
            (Listed { copilot: true, ..Listed::default() }, false)
        })
    });
    assert!(!first.is_empty(), "the picker can show what it has");
    assert!(cache.lock().unwrap().is_none(), "models assembled during a pending check are not cached");
    for found in [record("copilot", Probe::Ready), record("opencode", Probe::AuthRequired),
        Found { installed: false, ..pending_found("opencode", "OpenCode") }]
    {
        let rebuilt = kept_catalog(&cache, || {
            read_after_discovery(|| Some(vec![found.clone()]), || {
                (Listed { muse: true, ..Listed::default() }, false)
            })
        });
        assert_ne!(first, rebuilt, "the picker asks again instead of serving the old list");
        assert!(cache.lock().unwrap().take().is_some(), "a definite discovery answer does not suppress the cache");
    }
}

fn bounded_pending(gate: &Gate, id: &str) -> crate::agents::Settled {
    settle_within(vec![instant("claude", Probe::Ready), gate.check(id)], Duration::from_millis(25), |_, _| {})
}

// case: on that agent waits for that agent own check, and uses its answer
// Electron: apps/desktop/src/main/a-slow-agent-holds-nothing-up.test.ts:164–175, outstanding-checks.ts:38–46.
#[test]
fn a_real_start_waits_for_its_selected_agents_already_running_check() {
    use std::sync::mpsc::channel;

    let selected = Gate::new();
    let settled = bounded_pending(&selected, "opencode");
    let (reached, checking) = channel();
    let (tx, rx) = channel();
    let start = std::thread::spawn(move || {
        let result = discover_for_start_over(
            Some("opencode"),
            Some(settled.answers),
            |id| { assert_eq!(id, "opencode"); reached.send(()).unwrap(); settled.left.get(id).cloned() },
            |_| panic!("the send must not launch a second sweep for the existing check"),
            |_| panic!("the send must not launch a duplicate single-runtime check"),
        );
        tx.send(result).unwrap();
    });
    checking.recv_timeout(Duration::from_secs(2)).expect("the start read the selected check");
    let premature = rx.recv_timeout(Duration::from_millis(40));
    let answer = record("opencode", Probe::Ready);
    selected.release(Some(answer.clone()));
    assert!(matches!(premature, Err(std::sync::mpsc::RecvTimeoutError::Timeout)), "the selected agent's own pending check holds only this start");
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), [record("claude", Probe::Ready), answer],
        "the selected agent's own pending check holds only this start");
    start.join().unwrap();
}

// case: on any other agent, or on none, never waits for it
// Electron: apps/desktop/src/main/a-slow-agent-holds-nothing-up.test.ts:178–184.
#[test]
fn a_real_start_on_another_agent_or_none_does_not_wait_for_the_slow_one() {
    let selected = Gate::new();
    let settled = bounded_pending(&selected, "opencode");
    for runtime in [Some("claude"), None] {
        let result = discover_for_start_over(
            runtime,
            Some(settled.answers.clone()),
            |id| { assert_eq!(id, "claude", "only the selected agent can be awaited"); settled.left.get(id).cloned() },
            |refreshed| { assert_eq!(refreshed, Some("claude")); settled.answers.clone() },
            |_| panic!("other agents are not checked on this start"),
        );
        assert_eq!(result, settled.answers);
    }
    selected.release(None);
}

// case: keeps what it had when that agent check ends without an answer
// Electron: apps/desktop/src/main/a-slow-agent-holds-nothing-up.test.ts:187–193.
#[test]
fn a_real_start_keeps_what_it_had_when_the_selected_probe_returns_nothing() {
    let selected = Gate::new();
    let settled = bounded_pending(&selected, "opencode");
    selected.release(None);
    assert_eq!(
        discover_for_start_over(
            Some("opencode"), Some(settled.answers.clone()), |id| settled.left.get(id).cloned(),
            |_| panic!("the existing check is the only answer"), |_| panic!("absence is not an invitation to start it again"),
        ),
        settled.answers,
    );
}

// case: keeps the last definite answer of that agent, so the picker does not lose its models while the new check runs
// Electron: apps/desktop/src/main/a-slow-agent-holds-nothing-up.test.ts:242–247.
#[test]
fn a_refresh_preserves_the_last_definite_agent_and_keeps_the_new_fast_answer() {
    let cursor = Gate::new();
    let mut settled = bounded_pending(&cursor, "cursor");
    settled.answers[0].version = Some("new".into());
    let before = [Found { version: Some("old".into()), ..record("claude", Probe::Ready) },
        Found { version: Some("known Cursor".into()), ..record("cursor", Probe::Ready) }];
    assert_eq!(keep_what_was_answered(&settled, &before), [settled.answers[0].clone(), before[1].clone()]);
    cursor.release(None);
}

// case: keeps a signed-out answer too -- but never a guess: no definite answer before, or only a placeholder, is shown as being checked
// Electron: apps/desktop/src/main/a-slow-agent-holds-nothing-up.test.ts:250–256.
#[test]
fn a_refresh_keeps_signed_out_but_not_a_placeholder_or_guess() {
    let (cursor, opencode, copilot) = (Gate::new(), Gate::new(), Gate::new());
    let settled = settle_within(
        vec![cursor.check("cursor"), opencode.check("opencode"), copilot.check("copilot")],
        Duration::from_millis(25),
        |_, _| {},
    );
    let signed_out = record("cursor", Probe::AuthRequired);
    let shown = keep_what_was_answered(
        &settled, &[signed_out.clone(), pending_found("opencode", "OpenCode"), record("copilot", Probe::Offline)],
    );
    cursor.release(None);
    opencode.release(None);
    copilot.release(None);
    assert_eq!(shown[0], signed_out, "signed out is a definite answer");
    assert_eq!(shown[1..], [pending_found("opencode", "opencode"), pending_found("copilot", "copilot")]);
}

// case: does not make a start wait for an agent that is shown from its last answer
// Electron: apps/desktop/src/main/a-slow-agent-holds-nothing-up.test.ts:259–265.
#[test]
fn a_real_start_does_not_wait_for_the_selected_agents_last_definite_answer() {
    let cursor = Gate::new();
    let settled = bounded_pending(&cursor, "cursor");
    let before = [record("cursor", Probe::Ready)];
    let held = keep_what_was_answered(&settled, &before);
    let (tx, rx) = std::sync::mpsc::channel();
    let expected = held.clone();
    let start = std::thread::spawn(move || {
        tx.send(discover_for_start_over(
            Some("cursor"), Some(held), |id| settled.left.get(id).cloned(),
            |_| panic!("already answered"), |_| panic!("already answered"),
        )).unwrap();
    });
    let result = rx.recv_timeout(Duration::from_secs(2));
    cursor.release(None);
    assert_eq!(result.expect("the saved definite answer is not held"), expected);
    start.join().unwrap();
}

// case: a sweep that starts while the model lists are read leaves that catalog unkept too
// Electron: model-catalog.ts:573–585 reads the pending state at both ends of the read (models.rs read_after_discovery).
#[test]
fn a_catalog_read_while_a_new_sweep_begins_is_not_kept() {
    use crate::models::{Listed, read_after_discovery};

    let held = Mutex::new(vec![record("opencode", Probe::Ready)]);
    let (_, incomplete) = read_after_discovery(|| Some(held.lock().unwrap().clone()), || {
        // A fresh sweep starts during the read: OpenCode is being asked again.
        *held.lock().unwrap() = vec![pending_found("opencode", "OpenCode")];
        (Listed { copilot: true, ..Listed::default() }, false)
    });
    assert!(incomplete, "the answer that began pending during the read is not the last word");
    let (_, settled) = read_after_discovery(|| Some(vec![record("opencode", Probe::Ready)]), || (Listed::default(), false));
    assert!(!settled);
}
