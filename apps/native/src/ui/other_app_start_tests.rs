//! A conversation another app writes to the store while this window runs (Colin's ask 78, 17 Dec 2026: a Gemini
//! hand-over Electron started was in the MCP list but not in the sidebar until a restart).
//!
//! Electron's window hears of a conversation it did not start from its own host, which announces each start it makes
//! (`mission-started`, App.tsx:3444-3455 at 3f8b2e0b2). Electron's process writes its ledger, which this app only reads
//! (native.rs `electron_ledger_dir`), so nobody announces those starts here: the window has to notice them.
use super::*;
use locust_core::engine_api;
use std::process::Command;
use std::time::Instant;

const ROLE: &str = "LOCUST_OTHER_APP_START_TEST_ROLE";

/// The longest Electron waits to notice a file another program wrote: routine-file-watch.ts:30-34 (`POLL_MS = 10_000`,
/// "Polled, not fs.watch"), its only poll of such a file.
const ELECTRONS_INTERVAL: Duration = Duration::from_secs(10);

const OLDER_ID: &str = "mission_electron_older";
const OLDER_TITLE: &str = "Tidy the release notes";
const NEW_ID: &str = "mission_electron_handover";
const NEW_TITLE: &str = "Carry on the parser fix";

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

fn row_top(rt: &Runtime<State>, id: &str, title: &str) -> Option<f32> {
    let key = format!("conversation-title-{id}");
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()) && e.text.as_deref() == Some(title))
        .map(|e| e.rect[1])
}

/// The window, already showing Electron's older conversation, with its wake given; then `write` runs in another
/// process and the window is polled, never restarted or told to read its list again.
fn while_the_window_runs(name: &str, write: &str) {
    let test = format!("window_drive_tests::other_app_start_tests::{name}");
    match std::env::var(ROLE).as_deref() {
        Ok("window") => {}
        _ => {
            let out = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &test, "--nocapture"])
                .env(ROLE, "window")
                .output()
                .unwrap();
            eprint!("{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
            return;
        }
    }

    let (dirs, store, mut rt) = two_teammate_window(3);
    let _fake = native::hooks::install(store.clone(), fake("m1-app-server.py", "success"));
    let electron = dirs.0.join("electron/mission-ledger");
    write_synthetic_turn(&electron, OLDER_ID, None, OLDER_TITLE, "Done.", None, "2026-12-17T09:00:00Z");
    rt.update(|s, _| {
        // The default 1100pt fixture chooses the compact rail, where the full list is not mounted.
        s.layout_pref = "wide".into();
        refresh_recent(s);
    });
    let opened = Instant::now();
    assert!(until(Duration::from_secs(10), || {
        poll_window(&mut rt, opened.elapsed().as_secs_f64());
        !rt.state.recents.is_pending() && row_top(&rt, OLDER_ID, OLDER_TITLE).is_some()
    }), "the window lists Electron's older conversation first");
    let wakes = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let count = wakes.clone();
    engine_api::on_change(Arc::new(move || { count.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }));

    // Electron's new conversation, made as its store makes one (mission-store index.ts:2048-2051 at 3f8b2e0b2: the file
    // opened with 'wx', then its first record written), by a process that is not this one.
    let staged = dirs.0.join("staged");
    std::fs::create_dir(&staged).unwrap();
    write_synthetic_turn(&staged, NEW_ID, None, NEW_TITLE, "Picked it up.", None, "2026-12-17T10:00:00Z");
    let file = format!("{NEW_ID}.jsonl");
    let started = Instant::now();
    let mut writer = Command::new("python3").args(["-c", write]).arg(staged.join(&file)).arg(electron.join(&file)).spawn().unwrap();
    // The window keeps running while the other app writes, so it reads whatever the file holds at the moment it is told.
    let written = loop {
        if let Some(status) = writer.try_wait().unwrap() {
            break status;
        }
        poll_window(&mut rt, opened.elapsed().as_secs_f64());
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(written.success());
    let shown = until(ELECTRONS_INTERVAL, || {
        poll_window(&mut rt, opened.elapsed().as_secs_f64());
        row_top(&rt, NEW_ID, NEW_TITLE).is_some()
    });
    eprintln!("{name}: {} at {:.0} ms", if shown { "shown" } else { "not shown" }, started.elapsed().as_secs_f64() * 1_000.0);
    assert!(shown, "Electron's new conversation joins the open sidebar under its own title, with no restart: {:?}",
        rt.state.recent.iter().map(|r| (&r.id, &r.title)).collect::<Vec<_>>());
    assert!(wakes.load(std::sync::atomic::Ordering::Relaxed) > 0, "a resting window is woken to show it");
    // Electron's order: newest first (mission-history.ts:801, `lastUpdatedAt` descending).
    let (new, older) = (row_top(&rt, NEW_ID, NEW_TITLE).unwrap(), row_top(&rt, OLDER_ID, OLDER_TITLE).unwrap());
    assert!(new < older, "the newer conversation is above the older one: {new} vs {older}");
}

#[test]
fn a_conversation_electron_starts_while_the_window_runs_joins_its_sidebar() {
    while_the_window_runs(
        "a_conversation_electron_starts_while_the_window_runs_joins_its_sidebar",
        "import os, sys; data = open(sys.argv[1], 'rb').read(); fd = os.open(sys.argv[2], os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600); os.write(fd, data); os.fsync(fd); os.close(fd)",
    );
}

#[test]
fn a_conversation_whose_file_is_still_empty_when_the_window_looks_joins_once_written() {
    // The file stands empty past the window's look before its first record lands; nothing else in the folder changes.
    while_the_window_runs(
        "a_conversation_whose_file_is_still_empty_when_the_window_looks_joins_once_written",
        "import os, sys, time; data = open(sys.argv[1], 'rb').read(); fd = os.open(sys.argv[2], os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600); time.sleep(1.5); os.write(fd, data); os.fsync(fd); os.close(fd)",
    );
}
