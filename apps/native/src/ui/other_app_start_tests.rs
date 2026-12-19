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

/// True in the child process the window runs in. In the test's own process it runs the test again as that child and
/// checks it passed, so every window here has a process to itself.
fn in_the_window(name: &str) -> bool {
    let test = format!("window_drive_tests::other_app_start_tests::{name}");
    if std::env::var(ROLE).as_deref() == Ok("window") {
        return true;
    }
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &test, "--nocapture"])
        .env(ROLE, "window")
        .output()
        .unwrap();
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    false
}

/// The window, already showing Electron's older conversation, with its wake given; then `write` runs in another
/// process and the window is polled, never restarted or told to read its list again.
fn while_the_window_runs(name: &str, write: &str) {
    if !in_the_window(name) {
        return;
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

// ---- A conversation already in the sidebar that Electron goes on writing (ask 78, second half) ----------------------
//
// Electron keeps one file per turn (mission-store index.ts:2035-2060 at 3f8b2e0b2: `createMission` opens it with 'wx' and
// writes its first record) and appends every later record of the turn to that same file. A turn added to an older
// conversation is a new file continuing it (codex-mission.ts:2996-3030, `continuesFrom` with reason 'follow-up'); its
// progress and its end are appends, which leave the folder's own time where it was. Electron lists conversations by
// their last record, newest first (mission-history.ts:801, `lastUpdatedAt` descending).

const NEWER_ID: &str = "mission_electron_newer";
const NEWER_TITLE: &str = "Check the build on Linux";
const FOLLOW_UP_ID: &str = "mission_electron_follow_up";

/// Electron's turn as its file ends up, cut where Electron's own writes are: `createMission`'s first record and the
/// runner's `run.started` (the turn running), then the rest of the turn.
fn turn_in_two(dir: &Path, id: &str, continues: Option<&str>, prompt: &str, at: &str) -> (Vec<u8>, Vec<u8>) {
    write_synthetic_turn(dir, id, continues, prompt, "Done.", None, at);
    let body = std::fs::read(dir.join(format!("{id}.jsonl"))).unwrap();
    std::fs::remove_file(dir.join(format!("{id}.jsonl"))).unwrap();
    let mut lines = body.split_inclusive(|b| *b == b'\n');
    let started: Vec<u8> = lines.by_ref().take(2).flatten().copied().collect();
    (started, lines.flatten().copied().collect())
}

/// One more record of a turn that is running, as the runner appends it: its reply so far, at `at`.
fn reply_record(id: &str, ledger_sequence: u64, sequence: u64, at: &str) -> Vec<u8> {
    let line = json!({
        "schemaVersion": 27,
        "recordType": "mission.event",
        "ledgerSequence": ledger_sequence,
        "occurredAt": at,
        "event": {
            "id": format!("run_{id}:{sequence}"),
            "runId": format!("run_{id}"),
            "missionId": id,
            "sequence": sequence,
            "occurredAt": at,
            "sourceAdapter": "codex",
            "type": "message.delta",
            "payload": {"itemId": "msg_1", "operation": "append", "text": "Still on it.", "final": false},
        }
    });
    format!("{}\n", serde_json::to_string(&line).unwrap()).into_bytes()
}

/// Another process writes `data` to `file`: a new file (`new`, opened with O_EXCL as 'wx' opens it) or an append to
/// the one there. The window is polled all the while.
fn electron_writes(rt: &mut Runtime<State>, opened: Instant, scratch: &Path, file: &Path, data: &[u8], new: bool) {
    let staged = scratch.join(format!("staged-{}", TEMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::write(&staged, data).unwrap();
    let flags = if new { "os.O_WRONLY | os.O_CREAT | os.O_EXCL" } else { "os.O_WRONLY | os.O_APPEND" };
    let script = format!("import os, sys; data = open(sys.argv[1], 'rb').read(); fd = os.open(sys.argv[2], {flags}, 0o600); os.write(fd, data); os.fsync(fd); os.close(fd)");
    let mut writer = Command::new("python3").args(["-c", &script]).arg(&staged).arg(file).spawn().unwrap();
    let written = loop {
        if let Some(status) = writer.try_wait().unwrap() {
            break status;
        }
        poll_window(rt, opened.elapsed().as_secs_f64());
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(written.success());
}

fn working(rt: &Runtime<State>, id: &str) -> bool {
    let key = format!("conversation-working-{id}");
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
}

/// Polls the window until `condition` holds, for as long as Electron gives itself; says how long it took.
fn shown_within(rt: &mut Runtime<State>, opened: Instant, what: &str, mut condition: impl FnMut(&Runtime<State>) -> bool) -> bool {
    let started = Instant::now();
    let shown = until(ELECTRONS_INTERVAL, || {
        poll_window(rt, opened.elapsed().as_secs_f64());
        condition(rt)
    });
    eprintln!("{what}: {} at {:.0} ms", if shown { "shown" } else { "not shown" }, started.elapsed().as_secs_f64() * 1_000.0);
    shown
}

fn listed_in_order(rt: &Runtime<State>, rows: &[(&str, &str)]) -> bool {
    let tops: Option<Vec<f32>> = rows.iter().map(|(id, title)| row_top(rt, id, title)).collect();
    tops.is_some_and(|tops| tops.windows(2).all(|w| w[0] < w[1]))
}

/// The window, its list read with `seed` already in Electron's folder and its wake given, then `drive` with the
/// window, Electron's folder and when the window opened. The window is never restarted or told to read its list.
fn with_the_window(name: &str, seed: impl FnOnce(&Path), first: &[(&str, &str)], drive: impl FnOnce(&mut Runtime<State>, &Path, &Path, Instant)) {
    if !in_the_window(name) {
        return;
    }
    let (dirs, store, mut rt) = two_teammate_window(3);
    let _fake = native::hooks::install(store.clone(), fake("m1-app-server.py", "success"));
    let electron = dirs.0.join("electron/mission-ledger");
    seed(&electron);
    rt.update(|s, _| {
        // The default 1100pt fixture chooses the compact rail, where the full list is not mounted.
        s.layout_pref = "wide".into();
        refresh_recent(s);
    });
    let opened = Instant::now();
    assert!(until(Duration::from_secs(10), || {
        poll_window(&mut rt, opened.elapsed().as_secs_f64());
        !rt.state.recents.is_pending() && listed_in_order(&rt, first)
    }), "the window lists Electron's conversations newest first: {:?}", rt.state.recent.iter().map(|r| (&r.id, &r.title, &r.state)).collect::<Vec<_>>());
    engine_api::on_change(Arc::new(|| {}));
    let scratch = dirs.0.join("scratch");
    std::fs::create_dir(&scratch).unwrap();
    drive(&mut rt, &electron, &scratch, opened);
}

fn rows(rt: &Runtime<State>) -> Vec<(String, String, String, String)> {
    rt.state.recent.iter().map(|r| (r.id.clone(), r.title.clone(), r.state.clone(), r.updated.clone())).collect()
}

#[test]
fn a_turn_electron_adds_to_an_older_conversation_moves_it_up_and_shows_running_until_it_ends() {
    let name = "a_turn_electron_adds_to_an_older_conversation_moves_it_up_and_shows_running_until_it_ends";
    let seed = |electron: &Path| {
        write_synthetic_turn(electron, OLDER_ID, None, OLDER_TITLE, "Done.", None, "2026-12-17T09:00:00Z");
        write_synthetic_turn(electron, NEWER_ID, None, NEWER_TITLE, "Done.", None, "2026-12-17T10:00:00Z");
    };
    with_the_window(name, seed, &[(NEWER_ID, NEWER_TITLE), (OLDER_ID, OLDER_TITLE)], |rt, electron, scratch, opened| {
        // Electron continues the older conversation: the new turn's file and its `run.started`, then the rest of it.
        let (started, rest) = turn_in_two(scratch, FOLLOW_UP_ID, Some(OLDER_ID), "Now the parser", "2026-12-17T11:00:00Z");
        let file = electron.join(format!("{FOLLOW_UP_ID}.jsonl"));
        electron_writes(rt, opened, scratch, &file, &started, true);
        // The conversation keeps its first turn's title, and its row is now its newest turn's (sidebar.rs groups a
        // chain under its root and shows its leaf).
        assert!(shown_within(rt, opened, "moved up", |rt| listed_in_order(rt, &[(FOLLOW_UP_ID, OLDER_TITLE), (NEWER_ID, NEWER_TITLE)])),
            "the older conversation moves above the newer one: {:?}", rows(rt));
        assert!(working(rt, FOLLOW_UP_ID), "and shows running while its turn runs: {:?}", rows(rt));
        let folder_time = std::fs::metadata(electron).unwrap().modified().unwrap();
        electron_writes(rt, opened, scratch, &file, &rest, false);
        assert_eq!(std::fs::metadata(electron).unwrap().modified().unwrap(), folder_time, "the turn's end left the folder's time where it was");
        assert!(shown_within(rt, opened, "ended", |rt| !working(rt, FOLLOW_UP_ID) && row_top(rt, FOLLOW_UP_ID, OLDER_TITLE).is_some()),
            "once the turn ends its conversation stops showing running, with no restart: {:?}", rows(rt));
        // Its last record is still the newest, so it stays above.
        assert!(listed_in_order(rt, &[(FOLLOW_UP_ID, OLDER_TITLE), (NEWER_ID, NEWER_TITLE)]), "{:?}", rows(rt));
    });
}

// Electron's list puts live conversations first, then the newest (conversationList.ts:50-70 at 3f8b2e0b2), so a record a
// running turn writes moves it among the live ones.
#[test]
fn a_running_turn_that_writes_again_moves_its_conversation_above_a_newer_one() {
    let name = "a_running_turn_that_writes_again_moves_its_conversation_above_a_newer_one";
    let seed = |electron: &Path| {
        // A long turn that started at 09:00 and another that started at 10:00, both still running.
        for (id, title, at) in [(OLDER_ID, OLDER_TITLE, "2026-12-17T09:00:00Z"), (NEWER_ID, NEWER_TITLE, "2026-12-17T10:00:00Z")] {
            let (started, _) = turn_in_two(electron, id, None, title, at);
            std::fs::write(electron.join(format!("{id}.jsonl")), started).unwrap();
        }
    };
    with_the_window(name, seed, &[(NEWER_ID, NEWER_TITLE), (OLDER_ID, OLDER_TITLE)], |rt, electron, scratch, opened| {
        assert!(working(rt, OLDER_ID) && working(rt, NEWER_ID), "both turns show running: {:?}", rows(rt));
        let file = electron.join(format!("{OLDER_ID}.jsonl"));
        // At 11:00 the older turn writes its next record: its last record is now the newest of all.
        electron_writes(rt, opened, scratch, &file, &reply_record(OLDER_ID, 3, 2, "2026-12-17T11:00:00Z"), false);
        assert!(shown_within(rt, opened, "moved up", |rt| listed_in_order(rt, &[(OLDER_ID, OLDER_TITLE), (NEWER_ID, NEWER_TITLE)])),
            "the conversation whose turn just wrote moves above the other, with no restart: {:?}", rows(rt));
        assert!(working(rt, OLDER_ID), "and still shows running: {:?}", rows(rt));
    });
}
