//! stop-press.test.ts (0.806) through the window: Stop pressed on a conversation whose run has not started yet (the
//! send is out, no run name has come back) stops the turn once it starts, instead of the press being dropped and the
//! turn running on. The runtime is the fake app-server held mid-turn until it is interrupted.
use super::*;
use rune::{Env, Key, Runtime};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Dirs(PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..6 {
        rt.frame(0.016);
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label.or(e.text)).unwrap_or_default()
}

/// Every terminal record any turn in the store wrote.
fn terminals(store: &locust_core::store::Store) -> Vec<String> {
    let dir = store.ledger_dir().unwrap();
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        for line in std::fs::read_to_string(entry.path()).unwrap_or_default().lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
            let kind = v.pointer("/event/type").and_then(|t| t.as_str()).unwrap_or_default();
            if matches!(kind, "run.completed" | "run.failed" | "run.cancelled") {
                out.push(kind.to_owned());
            }
        }
    }
    out
}

fn stop_window() -> (Dirs, locust_core::store::Store, native::hooks::Guard, Runtime<State>) {
    let root = std::env::temp_dir().join(format!("locust-stop-starting-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    let dirs = Dirs(root.clone());
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    std::fs::create_dir_all(root.join("work")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    store
        .save_json("teammates.json", &serde_json::json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec"}], "missionOwners": {}, "settings": {}}))
        .unwrap();
    let script = format!("{}/scripts/fixtures/m1-app-server.py", env!("CARGO_MANIFEST_DIR"));
    let hook = native::hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![script, "interrupt".into()])));
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.data = Some(store.clone());
    apply_team(&mut s, vec![Teammate {
        id: "tm_codec".into(),
        name: "Codec".into(),
        role: "Code & Migrations".into(),
        runtime: Some("codex".into()),
        model: Some("synthetic-model".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: Some(root.join("work").to_string_lossy().into()),
    }]);
    let mut rt = Runtime::new(s, crate::view, (1400.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    (dirs, store, hook, rt)
}

fn send_from_composer(rt: &mut Runtime<State>) {
    click(rt, "composer");
    rt.paste("Synthetic prompt");
    rt.frame(0.016);
    rt.key(Key::Enter.into());
    settle(rt);

}

// case: remembers the press when the run is still starting, instead of dropping it
#[test]
fn stop_pressed_before_the_run_is_named_stops_it_once_it_starts() {
    let (dirs, store, _hook, mut rt) = stop_window();
    send_from_composer(&mut rt);

    // Sent, and nothing has named the run: the composer already offers Stop, and pressing it is remembered.
    assert!(rt.state.flight.is_some(), "the send is out: {:?}", rt.state.status);
    assert_eq!(label(&rt, "send"), "Stop the running reply", "Stop is offered while the run is starting");
    click(&mut rt, "send");
    assert!(rt.state.stop_when_named.is_some(), "the press is remembered, not dropped");
    assert_eq!(rt.state.status, "Stopping…");

    // The start lands with the run's name; the remembered press stops it, and the turn ends cancelled rather than
    // running on (the fake server holds the turn until it is interrupted).
    let until = Instant::now() + Duration::from_secs(30);
    let mut now = 0.0;
    while !terminals(&store).iter().any(|t| t == "run.cancelled") {
        assert!(Instant::now() < until, "the turn was never stopped: status {:?}, terminals {:?}", rt.state.status, terminals(&store));
        rt.update(move |s, tx| {
            poll(s, now, tx);
        });
        rt.frame(0.1);
        now += 0.1;
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(rt.state.stop_when_named.is_none(), "the press was answered once");
    assert_eq!(terminals(&store), vec!["run.cancelled".to_owned()]);
    on_quit(&mut rt.state, &mut Tx::default());
    drop(dirs);
}


// Runs in the isolated application test process. This exercises the actual Stop UI
// while the engine's existing boundary supplies a named, owned run without a child process.
struct NamedRun {
    calls: std::sync::Mutex<Vec<String>>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl locust_core::engine_api::EngineApi for NamedRun {
    fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
        Some(locust_core::engine_api::PresentationReads::from_local(self))
    }
    fn send(&self, _: native::Send, _: native::Origin) -> Result<engine::Started, String> { unreachable!() }
    fn stop(&self, id: &str) -> Result<String, String> {
        self.calls.lock().unwrap().push(id.to_owned());
        self.release.lock().unwrap().recv_timeout(Duration::from_secs(5))
            .map_err(|_| "fixture did not finish the Stop".to_owned())?;
        Ok("Stopped".into())
    }
    fn owns(&self, id: &str) -> bool { id == "m_1" }
    fn running(&self) -> Vec<String> { vec!["m_1".into()] }
    fn waiting(&self) -> Vec<locust_core::approval::Request> { Vec::new() }
    fn decide(&self, _: &str, _: locust_core::approval::Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
    fn save_rule_and_decide(&self, _: &locust_core::approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { unreachable!() }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { Vec::new() }
}

// Electron also clears a transient error on this action. Native's Stop handler lives
// outside this lane; this test isolates the real cancelling phase of an already named run.
#[test]
fn messages_stop_on_a_named_live_turn_switches_the_live_line_immediately() {
    // `engine_api::install` chooses the engine for the whole process, and this fake says a run is going forever and
    // refuses every send: in `cargo test`'s one shared process every window test after it waited on that run while
    // holding the engine's lock, and the window suite never finished (28 Nov). So the test runs in a process of its own.
    const CHILD: &str = "LOCUST_STOP_NAMED_RUN_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::messages_stop_on_a_named_live_turn_switches_the_live_line_immediately");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    assert!(std::env::var_os(CHILD).is_some(), "the fake engine is installed only in this test's own process");
    let (release, wait) = std::sync::mpsc::channel();
    let fake = std::sync::Arc::new(NamedRun {
        calls: std::sync::Mutex::new(Vec::new()),
        release: std::sync::Mutex::new(wait),
    });
    locust_core::engine_api::install(fake.clone()).unwrap();
    let mut s = crate::messages::tests_live_state();
    s.engine = Some(Kind::Native);
    s.flight = Some(Flight {
        teammate_id: "tm_codec".into(), conversation_id: Some("m_1".into()),
        header: None, after_tip: None, message: None,
    });
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.tip = "m_1".into();
    pane.items = vec![ledger::Item::User("Synthetic prompt".into())];
    s.teammates = vec![pane.header.clone()];
    crate::read_engine_presentation(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1400.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    assert_eq!(native_stop_key(&rt.state).as_deref(), Some("m_1"));
    assert_eq!(label(&rt, "send"), "Stop the running reply");
    click(&mut rt, "send");
    assert!(rt.state.stopping.is_pending(), "the actual Stop press must enter cancelling");
    assert!(rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref() == Some("Stopping…")));
    let until = Instant::now() + Duration::from_secs(5);
    while fake.calls.lock().unwrap().is_empty() {
        assert!(Instant::now() < until, "the window did not stop the named run");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(*fake.calls.lock().unwrap(), ["m_1"]);
    release.send(()).unwrap();
}

// Electron 3f8b2e0b2 App.tsx:757–759,6343–6352,10898–10900; Composer.tsx:2315–2333,2375–2391.
// The transport's acknowledgement is not the terminal event. The disabled Stop stays alone until the record settles,
// then the single Send replaces it at once, including on an animated commit.
#[test]
fn an_acknowledged_stop_stays_disabled_then_send_replaces_it_without_a_crossfade() {
    const CHILD: &str = "LOCUST_JOB161_STOP_RECEIPT_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::an_acknowledged_stop_stays_disabled_then_send_replaces_it_without_a_crossfade");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture"])
            .env(CHILD, "1").output().unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    }
    let (release, wait) = std::sync::mpsc::channel();
    let fake = std::sync::Arc::new(NamedRun {
        calls: std::sync::Mutex::new(Vec::new()),
        release: std::sync::Mutex::new(wait),
    });
    locust_core::engine_api::install(fake.clone()).unwrap();
    let mut s = crate::messages::tests_live_state();
    pages::show(&mut s, pages::Page::Conversation);
    s.engine = Some(Kind::Native);
    s.browser.initialized = true;
    s.flight = Some(Flight {
        teammate_id: "tm_codec".into(), conversation_id: Some("m_1".into()),
        header: None, after_tip: None, message: None,
    });
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.tip = "m_1".into();
    pane.due = f64::INFINITY; // Keep the held reply on screen until this fixture delivers its terminal event.
    pane.items = vec![ledger::Item::User("Check the build output".into())];
    s.teammates = vec![pane.header.clone()];
    crate::read_engine_presentation(&mut s);
    let (waker, wake) = std::sync::mpsc::channel();
    s.stopping.set_waker(std::sync::Arc::new(move || { let _ = waker.send(()); }));
    let mut rt = Box::new(Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0)));
    let (sans, mono) = crate::look::FAMILIES;
    rt.set_font_families(sans, mono);
    settle(&mut rt);
    let stop = |rt: &Runtime<State>| {
        let all = rt.elements();
        let action: Vec<_> = all.iter().filter(|e| e.key.as_deref() == Some("send")).collect();
        assert_eq!(action.len(), 1, "only one action while Stop is held: {:?}",
            action.iter().map(|e| (&e.path, e.exiting, &e.label)).collect::<Vec<_>>());
        assert_eq!(action[0].label.as_deref(), Some("Stop the running reply"));
        assert!(!action[0].focusable, "the acknowledged Stop remains disabled until the run ends");
        assert!(!all.iter().any(|e| !e.exiting && e.key.as_deref() == Some("composer-status")),
            "the transport's acknowledgement does not become a notice");
        assert!(!all.iter().any(|e| !e.exiting && e.key.as_deref() == Some("stop-beam-canvas")),
            "cancelling has no moving beam");
        action[0].rect
    };
    assert_eq!(label(&rt, "send"), "Stop the running reply");
    click(&mut rt, "send");
    assert!(rt.state.stopping.is_pending());
    release.send(()).unwrap();
    wake.recv_timeout(Duration::from_secs(3)).unwrap();
    rt.update(|s, tx| { poll(s, 0.5, tx); });
    rt.frame(0.016);
    assert_eq!(*fake.calls.lock().unwrap(), ["m_1"]);
    assert!(!rt.state.stopping.is_pending(), "the real window poll took the successful reply");
    let before = stop(&rt);
    rt.update(|s, tx| {
        tx.animated(); // A data receipt can animate the rest of the conversation.
        s.flight = None;
        let pane = s.ledger.as_mut().unwrap();
        pane.snapshot.running = false;
        pane.snapshot.live = None;
    });
    for dt in [0.016, 0.016, 0.10, 0.25, 0.60] {
        rt.frame(dt);
        let all = rt.elements();
        assert_eq!(all.iter().filter(|e| e.key.as_deref() == Some("send")).count(), 1,
            "there is never both an exiting Stop and an entering Send");
        assert!(!all.iter().any(|e| e.key.as_deref() == Some("stop-square")
            || e.key.as_deref() == Some("stop-beam-canvas")), "no Stop layers linger");
        let send = all.iter().find(|e| e.key.as_deref() == Some("send")).unwrap();
        assert_eq!(send.label.as_deref(), Some("Send"));
        for (one, other) in send.rect.into_iter().zip(before) {
            assert!((one - other).abs() < 0.6, "both states use the same control seat: {:?} vs {before:?}", send.rect);
        }
        assert!(!all.iter().any(|e| !e.exiting && e.key.as_deref() == Some("composer-status")));
    }
}

// Electron App.tsx:6329–6352,11494–11501 and main/codex-mission.ts:3543–3565 (3f8b2e0b2):
// a successful cancel keeps the same run cancelling until it settles. Electron's
// palette can call cancel again, but the same AbortController will not abort twice.
// Native refuses that second request at the window boundary, even from a stale action.
#[test]
fn the_palette_cannot_stop_the_same_run_after_the_host_acknowledges() {
    const CHILD: &str = "LOCUST_JOB163B_PALETTE_STOP_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::the_palette_cannot_stop_the_same_run_after_the_host_acknowledges");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    let (release, wait) = std::sync::mpsc::channel();
    let fake = std::sync::Arc::new(NamedRun {
        calls: std::sync::Mutex::new(Vec::new()),
        release: std::sync::Mutex::new(wait),
    });
    locust_core::engine_api::install(fake.clone()).unwrap();
    let mut s = crate::messages::tests_live_state();
    pages::show(&mut s, pages::Page::Conversation);
    s.engine = Some(Kind::Native);
    s.browser.initialized = true;
    s.flight = Some(Flight {
        teammate_id: "tm_codec".into(), conversation_id: Some("m_1".into()),
        header: None, after_tip: None, message: None,
    });
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.tip = "m_1".into();
    pane.due = f64::INFINITY;
    pane.items = vec![ledger::Item::User("Check the build output".into())];
    s.teammates = vec![pane.header.clone()];
    crate::read_engine_presentation(&mut s);
    let (waker, wake) = std::sync::mpsc::channel();
    s.stopping.set_waker(std::sync::Arc::new(move || { let _ = waker.send(()); }));
    let size = (1215.0, 800.0);
    let spec = rune::AppSpec {
        on_key: Some(crate::on_key),
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..rune::AppSpec::new("Stop from the command palette", size, State::default, crate::view)
    };
    let mut rt = Box::new(rune::App::new(spec).init(move || s).headless_runtime(size, Env::new(true, 1.0)));
    settle(&mut rt);
    let menu = rune::KeyEvent { key: Key::Command('k'), mods: rune::Mods {
        cmd: cfg!(target_os = "macos"), ctrl: !cfg!(target_os = "macos"), ..Default::default()
    }};
    rt.key(menu.clone());
    settle(&mut rt);
    assert!(rt.state.palette_open, "the actual command chord opens the palette");
    rt.paste("Stop the running reply");
    settle(&mut rt);
    click(&mut rt, "palette-stop");
    assert!(rt.state.stopping.is_pending(), "the palette, not the composer button, starts Stop");
    release.send(()).unwrap();
    wake.recv_timeout(Duration::from_secs(3)).unwrap();
    rt.update(|s, tx| { poll(s, 0.5, tx); });
    settle(&mut rt);
    assert_eq!(*fake.calls.lock().unwrap(), ["m_1"]);
    assert_eq!(rt.state.stop_acknowledged.as_deref(), Some("m_1"));
    assert!(rt.state.flight.is_some() && rt.state.ledger.as_ref().unwrap().snapshot.running,
        "the host acknowledged Stop, but the named run has not recorded its terminal event");
    assert!(!rt.state.stopping.is_pending(), "the Stop worker already returned, so its busy lock is not the guard");

    // A command already selected while it was offered must be safe if invoked
    // after the acknowledgement, too. This is the command menu's real handler.
    rt.update(|s, tx| run_palette_action(s, "stop", tx));
    assert!(!rt.state.stopping.is_pending(), "the command menu must not issue a second Stop after acknowledgement");
    assert_eq!(*fake.calls.lock().unwrap(), ["m_1"]);
    rt.key(menu);
    settle(&mut rt);
    assert!(rt.state.palette_open);
    assert!(!rt.state.palette_actions.iter().any(|action| action.id == "stop"),
        "reopening the palette does not offer a second Stop");
}
