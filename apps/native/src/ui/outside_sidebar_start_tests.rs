//! An already-mounted window, a real MCP door, and an isolated data folder.
use super::*;
use locust_core::engine_api;
use std::process::Command;
use std::time::Instant;

const ROLE: &str = "LOCUST_SIDEBAR_START_TEST_ROLE";

fn until(time: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if condition() {
            return true;
        }
        if start.elapsed() >= time {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn poll_window(rt: &mut Runtime<State>, now: f64) {
    rt.update(move |s, tx| { poll(s, now, tx); });
    rt.frame(0.016);
}

fn sidebar_row(rt: &Runtime<State>, id: &str, title: Option<&str>) -> bool {
    let key = format!("conversation-title-{id}");
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(&key) && title.is_none_or(|title| e.text.as_deref() == Some(title)))
}

fn door_call(store: &Store, name: &str, args: Value) -> Value {
    let result = locust_core::door::bridge_call(&store.root().join(locust_core::door::CONNECTION_FILE), name, &args);
    assert_ne!(result["isError"], true, "{result}");
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

fn report_row(rt: &mut Runtime<State>, label: &str, id: &str, title: Option<&str>, started: Instant) -> bool {
    let shown = until(Duration::from_secs(2), || {
        poll_window(rt, started.elapsed().as_secs_f64());
        sidebar_row(rt, id, title)
    });
    eprintln!("{label}: {} at {:.0} ms", if shown { "appeared" } else { "not shown" }, started.elapsed().as_secs_f64() * 1_000.0);
    if !shown {
        eprintln!("loaded history: {:?}", rt.state.recent.iter().map(|r| (&r.id, &r.title)).collect::<Vec<_>>());
    }
    shown
}

fn in_window(
    name: &str,
    scenario: &str,
    check: impl FnOnce(&Dirs, &Store, &mut Runtime<State>, &std::sync::atomic::AtomicU64),
) {
    let test = format!("window_drive_tests::outside_sidebar_start_tests::{name}");
    match std::env::var(ROLE).as_deref() {
        Ok("window") => {}
        _ => {
            let out = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &test, "--nocapture"])
                .env(ROLE, "window")
                .output().unwrap();
            eprint!("{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
            return;
        }
    }

    let (dirs, store, mut rt) = two_teammate_window(3);
    // The door lists the open project's conversations only (Electron main/index.ts:10387-10399).
    native::set_open_folder(&store, &dirs.0.join("work")).unwrap();
    let _fake = native::hooks::install(store.clone(), fake("m1-app-server.py", scenario));
    let door = locust_core::door::Door::for_store(store.clone(), "locust-native");
    assert!(door.set_enabled(true).settings.enabled);
    assert!(door.set_conversations(true).settings.conversations);
    rt.update(|s, _| {
        // The default 1100pt fixture chooses the compact rail, where the full list is not mounted.
        s.layout_pref = "wide".into();
        refresh_recent(s);
    });
    let startup = Instant::now();
    assert!(until(Duration::from_secs(10), || {
        poll_window(&mut rt, startup.elapsed().as_secs_f64());
        !rt.state.recents.is_pending() && rt.state.ledger_available
    }), "wait for the real initial list");
    assert!(rt.find("sidebar").is_some(), "the full conversation sidebar is mounted");
    assert!(rt.state.recent.is_empty());
    assert!(engine_api::api().running().is_empty());

    let wakes = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let count = wakes.clone();
    engine_api::on_change(Arc::new(move || { count.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }));
    check(&dirs, &store, &mut rt, &wakes);
    door.dispose();
}

// Electron: locust-mcp-tools.ts:262–269,455–476; main/index.ts:10445–10449;
// App.tsx:3450–3455,3492–3553,8335–8347,8460,9468.
#[test]
fn the_door_start_reaches_the_mounted_sidebar() {
    in_window("the_door_start_reaches_the_mounted_sidebar", "success", |dirs, store, rt, wakes| {
        // The other process writes a valid ledger, but never requests a turn through the engine.
        let staged = dirs.0.join("staged");
        std::fs::create_dir(&staged).unwrap();
        const EXTERNAL_ID: &str = "mission_external_sidebar";
        const EXTERNAL_TITLE: &str = "From a separate writer";
        write_synthetic_turn(&staged, EXTERNAL_ID, None, EXTERNAL_TITLE, "Written outside Locust", None, "2026-12-17T00:01:00Z");
        let ledger = store.ledger_dir().unwrap();
        let filename = format!("{EXTERNAL_ID}.jsonl");
        let started = Instant::now();
        assert!(Command::new("python3").args(["-c", "import os, sys; os.makedirs(os.path.dirname(sys.argv[2]), exist_ok=True); os.replace(sys.argv[1], sys.argv[2])"])
            .arg(staged.join(&filename)).arg(ledger.join(&filename)).status().unwrap().success());
        let external = report_row(rt, "external store writer", EXTERNAL_ID, Some(EXTERNAL_TITLE), started);
        assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 0);
        assert!(!external, "raw store writes are not an engine-start announcement (Electron does not watch this folder)");

        const TITLE: &str = "Synthetic prompt";
        let started = Instant::now();
        let call = door_call(&store, "start_conversation", json!({"teammate": "Codec", "message": TITLE}));
        let id = call["conversation_id"].as_str().expect("the door acknowledged a real start");
        assert!(!sidebar_row(rt, id, Some(TITLE)), "the starting row was not mounted in advance");
        // The window was already open, but it may not draw between engine start and settlement.
        assert!(until(Duration::from_secs(10), || {
            kinds(&store, id).iter().any(|k| k == "run.completed")
                && !engine_api::api().owns(id)
        }), "the fake runtime completed without needing the window");
        let listed = door_call(&store, "list_conversations", json!({}));
        assert!(listed.to_string().contains(id), "the same door already lists {id}");
        let shown = report_row(rt, "MCP door start", id, Some(TITLE), started);
        assert!(shown, "the mounted sidebar lost an acknowledged and listed door start: {id}");
        assert!(wakes.load(std::sync::atomic::Ordering::Relaxed) > 0, "the door start wakes the window");
    });
}

// Electron: relay.test.ts:348–349; main/relay.ts:1011–1028 hands the
// recipient's start to the same renderer subscription as an app's start.
#[test]
fn a_teammates_handover_reaches_the_mounted_sidebar() {
    in_window("a_teammates_handover_reaches_the_mounted_sidebar", "relay-prose-return", |_, store, rt, wakes| {
        let started = Instant::now();
        let root = engine_api::api().send(native::Send {
            teammate: rt.state.teammates.iter().find(|t| t.id == "tm_codec").unwrap().clone(),
            conversation: None,
            prompt: "Ask Pip where to put the docs".into(),
            model: None, effort: None,
        }, native::Origin::default()).unwrap();
        let mut pip = None;
        assert!(until(Duration::from_secs(10), || {
            pip = locust_core::people::hub_of(store, "tm_pip");
            // A hub may win the file gate before either deferred owner write.
            // Wait for these two actual receipts of this exact mission together.
            pip.as_deref().is_some_and(|id| locust_core::people::owner_of(store, id).as_deref() == Some("tm_pip"))
        }), "the real relay started and recorded work for Pip: {}", root.conversation_id);
        let pip = pip.unwrap();
        let handover = Instant::now();
        assert_eq!(locust_core::people::owner_of(store, &pip).as_deref(), Some("tm_pip"));
        assert!(until(Duration::from_secs(10), || {
            kinds(store, &pip).iter().any(|k| k == "run.completed")
                && native::real_tip(&root.conversation_id).is_ok_and(|tip| {
                    tip != root.conversation_id
                        && kinds(store, &tip).iter().any(|k| k == "run.completed")
                        && !engine_api::api().owns(&tip)
                })
                && engine_api::api().running().is_empty()
        }), "the named recipient's run finished, without a window poll in between");
        let shown = report_row(rt, "teammate hand-over (since recipient hub was recorded)", &pip, None, handover);
        eprintln!("origin send to observation: {:.0} ms", started.elapsed().as_secs_f64() * 1_000.0);
        assert!(shown, "the mounted sidebar lost the relay recipient's new row: {pip}");
        assert!(wakes.load(std::sync::atomic::Ordering::Relaxed) > 0, "the hand-over wakes the window");
    });
}

// Electron main/index.ts:10445–10449 sends the notice when the start answers, not when the run ends.
#[test]
fn an_accepted_door_start_wakes_the_sidebar_before_the_run_ends() {
    in_window("an_accepted_door_start_wakes_the_sidebar_before_the_run_ends", "interrupt", |_, store, rt, wakes| {
        use std::sync::atomic::Ordering;

        let connection = store.root().join(locust_core::door::CONNECTION_FILE);
        let refused = locust_core::door::bridge_call(&connection, "start_conversation",
            &json!({"teammate": "No such teammate", "message": "Synthetic prompt"}));
        assert_eq!(refused["isError"], true, "{refused}");
        assert_eq!(wakes.load(Ordering::Relaxed), 0, "a refused start does not wake the sidebar");

        let started = Instant::now();
        let call = door_call(store, "start_conversation", json!({"teammate": "Codec", "message": "Synthetic prompt"}));
        let id = call["conversation_id"].as_str().unwrap();
        assert!(until(Duration::from_secs(2), || wakes.load(Ordering::Relaxed) > 0), "an admitted start requests a window wake");
        assert!(report_row(rt, "live MCP start", id, Some("Synthetic prompt"), started), "the starting conversation is drawn without waiting for the runtime");
        assert!(engine_api::api().owns(id), "the fake runtime cannot settle without Stop");
        engine_api::api().stop(id).unwrap();
    });
}
