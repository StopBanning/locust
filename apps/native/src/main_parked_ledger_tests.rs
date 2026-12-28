//! Switching back to a conversation draws it at once (Colin, 6 Dec 2026: "with switching conversations, there's like a
//! hitching or loading conversation with the Rust version"). Every switch used to start a new reader with no items,
//! so the thread said "Loading conversation…" while the whole record was read again: about 90 ms for a 165 KB record and
//! 180 ms for a 4.7 MB one on the headless bench (head 31eabd4be).
//!
//! Electron reads a conversation once: `openMission` (App.tsx:7546) shows a run it has already drawn straight from
//! `runs`, and only a conversation it has not read goes through `readTurnsOf`. Here the conversation being left is
//! parked with its items and its reader (`park_ledger`), and opening it again takes it back out (`unpark_ledger`).
use super::*;
use std::path::PathBuf;

struct Dirs(PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn window() -> (Dirs, native::hooks::Guard, State) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("locust-parked-{}-{}", std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let hook = native::hooks::install(store.clone(), None);
    let mut s = State::default();
    s.data = Some(store);
    (Dirs(root), hook, s)
}

fn mate(folder: Option<&str>) -> Teammate {
    Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Code & Migrations".into(), runtime: Some("claude".into()), model: None,
        account: None, busy: false, runs_in: "ask".into(), folder: folder.map(str::to_owned) }
}

fn open(s: &mut State, id: &str, folder: Option<&str>) {
    begin_ledger(s, id.into(), format!("{id}'s question"), mate(folder), None, &mut Tx::default());
}

/// As the reader's first answer leaves the pane: the thread read, nothing loading.
fn read(s: &mut State, words: &str) {
    let pane = s.ledger.as_mut().expect("an open conversation");
    pane.items = vec![ledger::Item::User(words.into())];
    pane.loading = false;
}

fn shown(s: &State) -> (Option<&str>, bool, Vec<ledger::Item>) {
    let pane = s.ledger.as_ref().expect("an open conversation");
    (pane.conversation.conversation_id.as_deref(), pane.loading, pane.items.clone())
}

#[test]
fn a_conversation_switched_away_from_and_back_to_is_drawn_at_once_not_loaded_again() {
    let (_dirs, _hook, mut s) = window();
    open(&mut s, "m_a", None);
    assert!(shown(&s).1, "a conversation never read is loading");
    read(&mut s, "Fix the cart");
    open(&mut s, "m_b", None);
    assert_eq!(s.status, "Loading conversation\u{2026}", "the other one was never read");
    open(&mut s, "m_a", None);
    let (id, loading, items) = shown(&s);
    assert_eq!(id, Some("m_a"));
    assert!(!loading, "opened again, it is not loading");
    assert_eq!(items, vec![ledger::Item::User("Fix the cart".into())], "its thread is on screen at once");
    assert_eq!(s.status, "Ready", "a finished conversation says Ready, not Working…");
    assert!(s.parked_ledgers.is_empty(), "the one shown is taken out; the unread one is not kept: {}", s.parked_ledgers.len());
}

#[test]
fn leaving_for_home_keeps_the_conversation_and_its_reader_for_the_way_back() {
    let (dirs, _hook, mut s) = window();
    open(&mut s, "m_a", None);
    read(&mut s, "Fix the cart");
    s.ledger.as_mut().unwrap().worker = Some(ledger::Session::new(dirs.0.join("electron/mission-ledger"), "m_a".into()));
    leave_ledger(&mut s);
    assert!(s.ledger.is_none());
    assert_eq!(s.parked_ledgers.len(), 1);
    assert!(s.parked_ledgers[0].worker.is_some(), "its reader is kept, so the way back reads only what is new");
    open(&mut s, "m_a", None);
    assert_eq!(shown(&s).2, vec![ledger::Item::User("Fix the cart".into())]);
    assert!(s.ledger.as_ref().unwrap().worker.is_some());
}

#[test]
fn at_most_twenty_conversations_are_kept_and_the_oldest_goes_first() {
    let (_dirs, _hook, mut s) = window();
    for n in 0..22 {
        open(&mut s, &format!("m_{n}"), None);
        read(&mut s, &format!("question {n}"));
    }
    open(&mut s, "m_last", None);
    let kept: Vec<_> = s.parked_ledgers.iter().filter_map(|p| p.conversation.conversation_id.clone()).collect();
    assert_eq!(kept, (2..22).map(|n| format!("m_{n}")).collect::<Vec<_>>());
    open(&mut s, "m_0", None);
    assert!(shown(&s).1, "a conversation no longer kept is read again");
}

#[test]
fn a_conversation_kept_for_another_folder_is_read_again() {
    let (_dirs, _hook, mut s) = window();
    open(&mut s, "m_a", Some("/projects/shop"));
    read(&mut s, "Fix the cart");
    open(&mut s, "m_b", None);
    open(&mut s, "m_a", Some("/projects/blog"));
    let (_, loading, items) = shown(&s);
    assert!(loading && items.is_empty(), "its reader was set up for the other folder");
}

#[test]
fn a_deleted_conversation_is_not_kept() {
    let (_dirs, _hook, mut s) = window();
    let store = s.data.clone().unwrap();
    let dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("m_a.jsonl"), "{}\n").unwrap();
    open(&mut s, "m_a", None);
    read(&mut s, "Fix the cart");
    open(&mut s, "m_b", None);
    assert_eq!(s.parked_ledgers.len(), 1);
    sidebar::delete_conversation(&mut s, &store, &["m_a".into()]).expect("moved to the Trash");
    assert!(s.parked_ledgers.is_empty(), "a deleted conversation never comes back from memory");
}

fn listed(s: &mut State, id: &str) -> ConversationRow {
    let at = "2026-12-06T12:00:00Z";
    s.ledger_summaries.insert(id.into(), ledger::Summary {
        mission_id: id.into(), title: format!("Conversation {id}"), runtime: "codex".into(), created_at: at.into(),
        updated: at.into(), started_by_kind: Some("native".into()), ..Default::default()
    });
    ConversationRow { id: id.into(), title: format!("Conversation {id}"), teammate: "Codex".into(),
        started_by: "native".into(), state: "completed".into(), updated: at.into() }
}

#[test]
fn a_sidebar_click_back_to_a_conversation_draws_it_at_once_with_its_reader() {
    // The sidebar's own path (`open_recent`), as Colin switches: A, then B, then A again.
    let (dirs, _hook, mut s) = window();
    let (a, b) = (listed(&mut s, "m_a"), listed(&mut s, "m_b"));
    open_recent(&mut s, a.clone(), &mut Tx::default());
    read(&mut s, "Fix the cart");
    s.ledger.as_mut().unwrap().worker = Some(ledger::Session::new(dirs.0.join("electron/mission-ledger"), "m_a".into()));
    open_recent(&mut s, b, &mut Tx::default());
    assert!(shown(&s).1, "B was never read");
    open_recent(&mut s, a, &mut Tx::default());
    let (id, loading, items) = shown(&s);
    assert_eq!((id, loading), (Some("m_a"), false));
    assert_eq!(items, vec![ledger::Item::User("Fix the cart".into())]);
    assert!(s.ledger.as_ref().unwrap().worker.is_some(), "the reader it had is the one it reads with now");
}

// App.tsx:7580–7616: a conversation kept in memory draws its last known run immediately. Its background read
// checks for a finished turn, a follow-up, or a rewrite. The press never waits for disk stamps; the saved thread
// stays drawn, and the real polling path brings new content when there is any:
// window_drive_tests::the_decision_card_keeps_the_finished_turns_patch_evidence reopens one whose record was written
// again and must show the card the new record asks for.

/// One event line of a record, as the ledger writes it.
fn event(id: &str, seq: u64, kind: &str, payload: serde_json::Value) -> String {
    serde_json::json!({
        "schemaVersion": 27, "recordType": "mission.event", "ledgerSequence": seq + 1, "occurredAt": "2026-12-06T12:00:00.000Z",
        "event": { "id": format!("run_{id}:{seq}"), "runId": format!("run_{id}"), "missionId": id, "sequence": seq,
            "occurredAt": "2026-12-06T12:00:00.000Z", "sourceAdapter": "codex", "type": kind, "payload": payload },
    })
    .to_string()
}

/// A conversation's record as the ledger writes it: its turn started and, when `finished`, ended; `from` makes it a
/// follow-up of that one. The file and its folder were last written long before any reader looks at them.
fn record(dir: &std::path::Path, id: &str, from: Option<&str>, finished: bool) {
    let at = "2026-12-06T12:00:00.000Z";
    let mut meta = serde_json::json!({
        "missionId": id, "runId": format!("run_{id}"), "prompt": format!("{id}'s question"), "runtime": "codex",
        "model": "gpt-test", "requestedRouteId": "codex", "resolvedRouteId": "codex:default", "cliVersion": "0.160.0",
        "workspaceId": "ws_test", "sandbox": "workspace-write", "mode": "approve-each", "executionPolicyVersion": 1,
        "createdAt": at,
    });
    if let Some(from) = from {
        meta["continuesFrom"] = serde_json::json!({ "missionId": from, "reason": "follow-up" });
    }
    let mut lines = vec![
        serde_json::json!({ "schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": at, "metadata": meta })
            .to_string(),
        event(id, 1, "run.started", serde_json::json!({ "runtimeThreadId": "thread_1" })),
    ];
    if finished {
        lines.push(event(id, 2, "run.completed", serde_json::json!({ "runtimeThreadId": "thread_1" })));
    }
    let path = dir.join(format!("{id}.jsonl"));
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    backdate(&path, 0);
    backdate(dir, 0);
}

/// Sets when a file or folder was last changed to a fixed time long ago, `later` seconds on.
fn backdate(path: &std::path::Path, later: u64) {
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000 + later);
    std::fs::File::open(path).unwrap().set_times(std::fs::FileTimes::new().set_modified(at)).unwrap();
}

fn ledger_folder(dirs: &Dirs) -> PathBuf {
    dirs.0.join("electron/mission-ledger")
}

/// The reader's own poll, as the window's ledger job runs it, and its answer put on screen.
fn poll(s: &mut State) {
    let pane = s.ledger.as_mut().expect("an open conversation");
    let snapshot = pane.worker.as_mut().expect("its reader").poll().expect("the record reads");
    pane.items = snapshot.items.clone();
    pane.snapshot = snapshot;
    pane.loading = false;
}

/// Opens `m_a` from its record (its turn `finished` or not), reads it, and leaves it for `m_b`; gives the thread it showed.
fn read_and_leave(s: &mut State, dirs: &Dirs, finished: bool) -> Vec<ledger::Item> {
    record(&ledger_folder(dirs), "m_a", None, finished);
    open(s, "m_a", None);
    poll(s);
    let thread = shown(s).2;
    assert!(!thread.is_empty(), "the record has a thread");
    open(s, "m_b", None);
    thread
}

#[test]
fn a_kept_conversation_whose_record_is_as_its_reader_left_it_is_drawn_at_once() {
    let (dirs, _hook, mut s) = window();
    let thread = read_and_leave(&mut s, &dirs, true);
    open(&mut s, "m_a", None);
    let (_, loading, items) = shown(&s);
    assert!(!loading, "nothing changed on disk, so nothing is read again");
    assert_eq!(items, thread);
    assert_eq!(s.status, "Ready");
    ledger_tick(&mut s, 0.0, &mut Tx::default());
    wait_disk_check(&s);
    ledger_tick(&mut s, 0.0, &mut Tx::default());
    assert!(!s.ledger_job.is_pending() && s.ledger_job.take().is_none(),
        "the unchanged stamp-only answer does not reread the history");
}

#[test]
fn a_kept_conversation_whose_record_grew_while_it_was_away_is_read_again_with_its_thread_on_screen() {
    let (dirs, _hook, mut s) = window();
    // Left while its turn went on; the turn answered and ended while it was away.
    let thread = read_and_leave(&mut s, &dirs, false);
    let done = [
        event("m_a", 2, "message.delta", serde_json::json!({ "itemId": "msg_1", "operation": "append", "text": "Done while you were away.", "final": true })),
        event("m_a", 3, "run.completed", serde_json::json!({ "runtimeThreadId": "thread_1" })),
    ];
    let mut file = std::fs::OpenOptions::new().append(true).open(ledger_folder(&dirs).join("m_a.jsonl")).unwrap();
    std::io::Write::write_all(&mut file, (done.join("\n") + "\n").as_bytes()).unwrap();
    drop(file);
    open(&mut s, "m_a", None);
    let (_, loading, items) = shown(&s);
    // App.tsx:7580–7616 keeps the already shown run in view; deciding how
    // the history changed is the worker's responsibility, not the press's.
    assert!(!loading, "a known running conversation is drawn immediately while the worker checks it");
    assert_eq!(items, thread, "the thread it had stays on screen meanwhile");
    await_reopen(&mut s, |pane| pane.items.iter().any(|i| matches!(i,
        ledger::Item::Assistant { text, .. } if text.contains("Done while you were away."))));
    let read = shown(&s).2;
    assert!(read.len() > thread.len(), "the poll brings the answer written while it was away: {read:?}");
}

#[test]
fn a_follow_up_made_while_the_conversation_was_away_is_read_on_the_way_back() {
    let (dirs, _hook, mut s) = window();
    let thread = read_and_leave(&mut s, &dirs, true);
    // A follow-up is a new file: the folder it is made in changes (to a time after the reader's scan saw it).
    let folder = ledger_folder(&dirs);
    record(&folder, "m_a2", Some("m_a"), true);
    backdate(&folder, 100);
    open(&mut s, "m_a", None);
    let (_, loading, items) = shown(&s);
    assert!(!loading, "App.tsx:7580–7616 shows the existing run before the async follow-up read");
    assert_eq!(items, thread);
    await_reopen(&mut s, |pane| pane.snapshot.tip == "m_a2");
    assert!(s.ledger.as_ref().unwrap().items.iter().any(|item| matches!(item,
        ledger::Item::User(text) if text.contains("m_a2's question"))),
        "the real background probe discovered and read the new follow-up");
}

// No new timer or input. The pending stamp answer and then the ordinary
// history answer come through the same window poll that already owns them.
fn await_reopen(s: &mut State, done: impl Fn(&LedgerPane) -> bool) {
    let until = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        ledger_tick(s, 0.0, &mut Tx::default());
        if s.ledger.as_ref().is_some_and(&done) { return; }
        assert!(std::time::Instant::now() < until, "the reopened reader never answered");
        std::thread::yield_now();
    }
}

#[test]
fn a_kept_conversation_whose_reader_was_lost_is_read_again() {
    let (dirs, _hook, mut s) = window();
    record(&ledger_folder(&dirs), "m_a", None, true);
    open(&mut s, "m_a", None);
    poll(&mut s);
    let thread = shown(&s).2;
    // A poll in flight when the conversation is left takes its reader with it (`leave_ledger` cancels the job).
    s.ledger.as_mut().unwrap().worker = None;
    open(&mut s, "m_b", None);
    open(&mut s, "m_a", None);
    let (_, loading, items) = shown(&s);
    assert!(loading, "a new reader has read nothing yet");
    assert_eq!(items, thread);
    assert!(s.ledger.as_ref().unwrap().worker.is_some());
}

/// The window's own poll, run twice: the first notices what changed, the second starts the read it asked for.
fn wait_disk_check(s: &State) {
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while s.ledger_disk_job.is_pending() {
        assert!(std::time::Instant::now() < until, "the stamp check did not finish");
        std::thread::yield_now();
    }
}

fn window_polls(s: &mut State, now: f64) {
    super::poll(s, now, &mut Tx::default());
    wait_disk_check(s);
    super::poll(s, now + 0.3, &mut Tx::default());
}

// The request can already have answered in the look that started it.
// Requiring its transient pending bit races the worker. Require the actual
// added words, without advancing to another metadata-check deadline.
fn wait_for_relay_note(s: &mut State, now: f64, because: &str) {
    let until = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        super::poll(s, now, &mut Tx::default());
        if s.ledger.as_ref().unwrap().items.iter().any(|item| matches!(item,
            ledger::Item::Note { text, .. } if text == "Stopped after 2 automatic replies."
        )) {
            break;
        }
        assert!(std::time::Instant::now() < until, "{because}");
        std::thread::yield_now();
    }
}

// case: Electron's ledger reader re-reads a record it watches when the file changes. A finished conversation left open
// is read again when its record is written after its last read: a relay's "Stopped after 2 automatic replies." lands
// after the last run let go (CI 6 Dec 2026, relay_stops_at_hop_cap_and_exchange_strip_stop_ends_live_run timed out
// with the pane still showing only the first share).
#[test]
fn a_finished_open_conversation_is_read_again_when_its_record_is_written_after_its_last_read() {
    let (dirs, _hook, mut s) = window();
    record(&ledger_folder(&dirs), "m_a", None, true);
    open(&mut s, "m_a", None);
    poll(&mut s);
    s.ledger.as_mut().unwrap().due = f64::INFINITY;
    window_polls(&mut s, 10.0);
    assert!(!s.ledger_job.is_pending(), "a finished conversation whose record is as it was read is not read again");

    let path = ledger_folder(&dirs).join("m_a.jsonl");
    locust_core::ledger_write::append_note_with_level(&path, "info", "host.relay_ended", "Stopped after 2 automatic replies.")
        .unwrap();
    window_polls(&mut s, 20.0);
    wait_for_relay_note(&mut s, 20.3, "the record changed on disk after its last read, so the open thread reads it again");
}

// case: the idle check costs a stat of the record's files at most once a second (locust-cpu-budget: a window at rest
// does next to nothing): a change made just after a check is read at the next check, not on every poll before it.
#[test]
fn an_idle_open_conversation_checks_its_record_at_most_once_a_second() {
    let (dirs, _hook, mut s) = window();
    record(&ledger_folder(&dirs), "m_a", None, true);
    open(&mut s, "m_a", None);
    poll(&mut s);
    s.ledger.as_mut().unwrap().due = f64::INFINITY;
    super::poll(&mut s, 10.0, &mut Tx::default());
    // A change made strictly after the first check, not merely after it
    // was queued, is seen at the next existing cadence.
    wait_disk_check(&s);
    let path = ledger_folder(&dirs).join("m_a.jsonl");
    locust_core::ledger_write::append_note_with_level(&path, "info", "host.relay_ended", "Stopped after 2 automatic replies.")
        .unwrap();
    for now in [10.3, 10.6, 10.9] {
        super::poll(&mut s, now, &mut Tx::default());
        assert!(!s.ledger_job.is_pending(), "checked again {:.1} s after the last check", now - 10.0);
    }
    window_polls(&mut s, 11.0);
    wait_for_relay_note(&mut s, 11.3, "the next check, a second on, sees the change and reads it");
}

// These witnesses own an isolated native store. Never install its hook
// into a process running another window test at the same time.
fn in_disk_probe_child(name: &str) -> bool {
    const CHILD: &str = "LOCUST_P017_WINDOW_CHILD";
    if std::env::var_os(CHILD).is_some() { return true; }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("main_parked_ledger_tests::{name}"), "--nocapture"])
        .env(CHILD, "1").output().expect("open isolated disk probe fixture");
    let words = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && words.contains("1 passed"), "{words}\n{}", String::from_utf8_lossy(&output.stderr));
    false
}

fn probe_window() -> (Dirs, native::hooks::Guard, Box<rune::Runtime<State>>, std::sync::mpsc::Receiver<()>) {
    let (dirs, hook, mut s) = window();
    record(&ledger_folder(&dirs), "m_a", None, true);
    // The fixture's ledger store is already installed by its child. No
    // settings, runtime discovery or independent view-reader needs a store.
    s.data = None;
    open(&mut s, "m_a", None);
    poll(&mut s);
    s.ledger.as_mut().unwrap().due = f64::INFINITY;
    s.status = "Ready".into();
    s.ledger_disk_check_at = 0.0;
    s.browser.initialized = true;
    s.settings_panel.agents = Some(vec![]);
    s.models.insert("tm_wren".into(), vec![]);
    s.reduced_motion.set(true);
    crate::pages::show_without_draft(&mut s, crate::pages::Page::Conversation);
    let (wake, woke) = std::sync::mpsc::channel();
    s.demo = true;
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
    // Static avatar/image decoding in this fixture must not masquerade
    // as the stamp or ordinary ledger reader's data wake.
    s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    s.demo = false;
    let mut rt = Box::new(rune::Runtime::new(s, |s,_| crate::thread_view::thread_view(s, &Palette::new(true)),
        (1000.0, 900.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    assert!(thread_says(&rt, "m_a's question"));
    while woke.try_recv().is_ok() {}
    (dirs, hook, rt, woke)
}

fn thread_says(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

fn append_late_words(dirs: &Dirs) {
    let mut file = std::fs::OpenOptions::new().append(true).open(ledger_folder(dirs).join("m_a.jsonl")).unwrap();
    let late = event("m_a", 3, "message.delta", serde_json::json!({"itemId": "late", "operation":"append", "text":"The late answer.", "final":true}));
    std::io::Write::write_all(&mut file, (late + "\n").as_bytes()).unwrap();
}

// Electron App.tsx:3177 and main/mission-history.ts:897–916 await the
// history read, rather than waiting for its filesystem checks in paint.
// The real Session stays with the mounted thread throughout a held probe.
#[test]
fn job216_a_held_idle_ledger_probe_keeps_the_old_thread_typable_and_lands_late_words() {
    if !in_disk_probe_child("job216_a_held_idle_ledger_probe_keeps_the_old_thread_typable_and_lands_late_words") { return; }
    use std::sync::mpsc;
    let (dirs, _hook, mut rt, woke) = probe_window();
    let (started, entered) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let window_thread = std::thread::current().id();
    rt.update(move |s,_| s.ledger_disk_test = Some(Box::new(move |probe| {
        let worker = std::thread::current().id();
        started.send(worker).unwrap();
        if worker == window_thread { return false; }
        held.recv_timeout(Duration::from_secs(30)).expect("release the held ledger metadata check");
        probe.changed_on_disk()
    })));
    rt.update_if(|s,tx| crate::poll_data(s, 1.0, tx));
    assert!(rt.state.ledger_disk_test.is_none(), "the real data poll asked its disk probe");
    assert_ne!(entered.recv_timeout(Duration::from_secs(30)).expect("the probe started"), window_thread);
    rt.frame(0.0);
    assert!(thread_says(&rt, "m_a's question"));
    assert!(rt.state.ledger.as_ref().unwrap().worker.is_some(), "the only Session remains available for Inspector and draw");
    let (x,y) = rt.find("composer").expect("the real composer");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.016);
    rt.key(rune::Key::Text("I can still type".into()).into());
    rt.frame(0.016);
    assert_eq!(rt.state.draft.text, "I can still type");
    rt.update(|s,_| s.ledger_disk_test = Some(Box::new(|_| panic!("a held probe was restarted"))));
    rt.update_if(|s,tx| crate::poll_data(s, 2.25, tx));
    assert!(rt.state.ledger_disk_test.is_some(), "one reader only while the metadata request is held");
    rt.update(|s,_| s.ledger_disk_test = None);
    append_late_words(&dirs);
    while woke.try_recv().is_ok() {}
    release.send(()).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(30);
    // The worker was held beyond the asking look; it must wake that
    // window without another key or clock input.
    woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the changed probe wakes the window");
    loop {
        // The receipt can land just before a look or between looks. Check
        // the actual thread before waiting for its next wake.
        rt.update_if(|s,tx| crate::poll_data(s, 2.25, tx));
        rt.frame(0.016);
        if thread_says(&rt, "The late answer.") { break; }
        woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("a changed disk receipt and the ordinary reader wake the window");
    }
    assert!(thread_says(&rt, "m_a's question"));
    assert_eq!(rt.state.draft.text, "I can still type");
}

#[test]
fn job216_an_unchanged_idle_ledger_probe_neither_wakes_nor_reads_the_history() {
    if !in_disk_probe_child("job216_an_unchanged_idle_ledger_probe_neither_wakes_nor_reads_the_history") { return; }
    use std::sync::mpsc;
    let (_dirs, _hook, mut rt, woke) = probe_window();
    // An unchanged worker answer has no wake. The same slot's sentinel
    // confirms the prior job's completion/wake before we inspect the channel.
    rt.update_if(|s,tx| ledger_tick(s, 1.0, tx));
    wait_disk_check(&rt.state);
    let (sent, done) = mpsc::channel();
    rt.state.ledger_disk_job.request_opt((), move |()| { sent.send(()).unwrap(); None });
    done.recv_timeout(Duration::from_secs(30)).expect("the unchanged probe settled");
    wait_disk_check(&rt.state);
    assert!(woke.try_recv().is_err(), "unchanged metadata needs no root redraw");
    rt.update(|s,_| s.ledger_disk_test = Some(Box::new(|_| panic!("an early probe ran"))));
    rt.update_if(|s,tx| ledger_tick(s, 1.25, tx));
    assert!(rt.state.ledger_disk_test.is_some(), "the same second is not checked again");
    assert!(!rt.state.ledger_job.is_pending(), "the real Session is not read for an unchanged probe");
    rt.frame(0.016);
    assert!(thread_says(&rt, "m_a's question"));
}

// One positive answer from the wrong Session should not start a fresh
// history read for the Session currently shown.
#[test]
fn job216_a_disk_probe_for_another_sessions_stamps_never_orders_the_shown_read() {
    if !in_disk_probe_child("job216_a_disk_probe_for_another_sessions_stamps_never_orders_the_shown_read") { return; }
    let (dirs, _hook, mut rt, _woke) = probe_window();
    record(&ledger_folder(&dirs), "m_b", None, true);
    let mut other = ledger::Session::new(ledger_folder(&dirs), "m_b".into());
    other.poll().unwrap();
    let proof = other.disk_probe();
    rt.update(move |s,_| {
        s.ledger_disk_check_at = 2.0;
        // A stand-in receipt from the other worker, already judged changed.
        s.ledger_disk_job.request(proof, |proof| proof);
    });
    wait_disk_check(&rt.state);
    rt.update_if(|s,tx| ledger_tick(s, 1.0, tx));
    assert!(!rt.state.ledger_job.is_pending());
    assert!(rt.state.ledger.as_ref().unwrap().worker.is_some());
    rt.frame(0.016);
    assert!(thread_says(&rt, "m_a's question"));
    assert!(!thread_says(&rt, "m_b's question"));
}

fn hold_probe(s: &mut State) -> (std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>) {
    use std::sync::mpsc;
    let (started, entered) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let (finished, done) = mpsc::channel();
    s.ledger_disk_test = Some(Box::new(move |_| {
        started.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
        let _ = finished.send(());
        true
    }));
    ledger_tick(s, 1.0, &mut Tx::default());
    entered.recv_timeout(Duration::from_secs(30)).expect("the old check is held");
    (release, done)
}

#[test]
fn job216_opening_even_the_same_anchor_discards_its_old_held_probe() {
    if !in_disk_probe_child("job216_opening_even_the_same_anchor_discards_its_old_held_probe") { return; }
    let (_dirs, _hook, mut rt, _) = probe_window();
    let (release, done) = hold_probe(&mut rt.state);
    rt.update(|s,tx| begin_ledger(s,"m_a".into(),"m_a's question".into(),mate(None),None,tx));
    assert!(!rt.state.ledger_disk_job.is_pending(), "opening a pane retires its previous generation");
    release.send(()).unwrap();
    done.recv_timeout(Duration::from_secs(30)).unwrap();
    wait_disk_check(&rt.state);
    assert!(rt.state.ledger_disk_job.take().is_none(), "even a same-anchor receipt from the old view cannot land");
    rt.frame(0.016);
    assert!(thread_says(&rt, "m_a's question"));
}

#[test]
fn job216_leaving_the_thread_discards_a_held_idle_probe() {
    if !in_disk_probe_child("job216_leaving_the_thread_discards_a_held_idle_probe") { return; }
    let (_dirs, _hook, mut rt, _) = probe_window();
    let (release, done) = hold_probe(&mut rt.state);
    rt.update(|s,_| leave_ledger(s));
    assert!(!rt.state.ledger_disk_job.is_pending(), "detaching retires the view's stamp check");
    release.send(()).unwrap();
    done.recv_timeout(Duration::from_secs(30)).unwrap();
    wait_disk_check(&rt.state);
    assert!(rt.state.ledger_disk_job.take().is_none());
    assert!(rt.state.ledger.is_none());
    assert_eq!(rt.state.parked_ledgers.len(), 1, "leaving retains the last known thread");
}

#[test]
fn job216_the_ordinary_reread_retires_the_previous_stamp_check() {
    if !in_disk_probe_child("job216_the_ordinary_reread_retires_the_previous_stamp_check") { return; }
    let (_dirs, _hook, mut rt, _) = probe_window();
    let (release, done) = hold_probe(&mut rt.state);
    rt.update_if(|s,tx| { wake_ledger_pane(s, 1.5, tx); ledger_tick(s, 1.5, tx) });
    assert!(!rt.state.ledger_disk_job.is_pending(), "a reader started again, so its old metadata receipt is retired");
    release.send(()).unwrap();
    done.recv_timeout(Duration::from_secs(30)).unwrap();
    wait_disk_check(&rt.state);
    assert!(rt.state.ledger_disk_job.take().is_none());
    rt.frame(0.016);
    assert!(thread_says(&rt, "m_a's question"));
}

// A local read which cannot return a new snapshot is not an empty thread.
// The metadata check asks the existing reader and keeps the old words.
#[test]
fn job216_a_missing_ledger_probe_never_replaces_the_last_drawn_thread_with_nothing() {
    if !in_disk_probe_child("job216_a_missing_ledger_probe_never_replaces_the_last_drawn_thread_with_nothing") { return; }
    let (dirs, _hook, mut rt, woke) = probe_window();
    // The header can still draw the opening question when the entire
    // ledger is empty. First mount an actual answer that has no fallback.
    append_late_words(&dirs);
    rt.update_if(|s,tx| ledger_tick(s, 0.0, tx));
    let until = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        rt.update_if(|s,tx| ledger_tick(s, 0.25, tx));
        rt.frame(0.016);
        if thread_says(&rt, "The late answer.") { break; }
        woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the answer is drawn");
    }
    let original = rt.state.ledger.as_ref().unwrap().items.clone();
    assert!(!original.is_empty());
    std::fs::remove_file(ledger_folder(&dirs).join("m_a.jsonl")).unwrap();
    // The file is missing but the directory stamp is unchanged. A
    // separate folder change must not hide a broken missing-file clause.
    backdate(&ledger_folder(&dirs), 0);
    rt.update_if(|s,tx| ledger_tick(s, 2.0, tx));
    let until = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        rt.update_if(|s,tx| ledger_tick(s, 2.25, tx));
        rt.frame(0.016);
        assert!(thread_says(&rt, "m_a's question"), "a failed reread is not a withdrawn conversation");
        assert!(thread_says(&rt, "The late answer."), "the actual recorded reply stays drawn on a failed read");
        if rt.state.status == "Local conversation could not be read." { break; }
        woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the read refusal wakes");
    }
    assert_eq!(rt.state.ledger.as_ref().unwrap().items, original, "unknown keeps every recorded item");
    assert!(rt.state.ledger.as_ref().unwrap().worker.is_some(), "the real reader is retained for a later recovery");
}

// A follow-up can be made while no run is live and without editing the
// previous turn. The immutable probe includes the Session's folder stamps.
#[test]
fn job216_a_new_follow_up_file_wakes_the_idle_finished_conversation() {
    if !in_disk_probe_child("job216_a_new_follow_up_file_wakes_the_idle_finished_conversation") { return; }
    let (dirs, _hook, mut rt, woke) = probe_window();
    record(&ledger_folder(&dirs), "m_b", Some("m_a"), true);
    backdate(&ledger_folder(&dirs), 100);
    rt.update_if(|s,tx| ledger_tick(s, 1.0, tx));
    let until = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        rt.update_if(|s,tx| ledger_tick(s, 1.25, tx));
        rt.frame(0.016);
        if thread_says(&rt, "m_b's question") { break; }
        woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("a changed folder wakes the existing reader");
    }
    assert!(thread_says(&rt, "m_a's question"));
    assert_eq!(rt.state.ledger.as_ref().unwrap().snapshot.tip, "m_b");
}


// App.tsx:7580–7616 — opening a previously drawn finished run must not
// touch its record on the press. Its same Session's one held probe is
// dispatched by the real poll, and the new words wake the window.
#[test]
fn job217_reopening_a_parked_conversation_keeps_typing_while_its_stamp_check_waits() {
    if !in_disk_probe_child("job217_reopening_a_parked_conversation_keeps_typing_while_its_stamp_check_waits") { return; }
    use std::sync::mpsc;
    let (dirs, _hook, mut s) = window();
    let a = listed(&mut s, "m_a");
    let b = listed(&mut s, "m_b");
    record(&ledger_folder(&dirs), "m_a", None, true);
    append_late_words(&dirs);
    record(&ledger_folder(&dirs), "m_b", None, true);
    s.data = None;
    open(&mut s, "m_a", None);
    poll(&mut s);
    open(&mut s, "m_b", None);
    poll(&mut s);
    s.teammates.push(mate(None));
    s.recent = vec![a,b];
    s.ledger_available = true;
    s.browser.initialized = true;
    s.settings_panel.agents = Some(vec![]);
    s.models.insert("tm_wren".into(), vec![]);
    s.reduced_motion.set(true);
    crate::pages::show_without_draft(&mut s, crate::pages::Page::Conversation);
    let (wake, woke) = mpsc::channel();
    s.demo = true;
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
    s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    let (started, entered) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let main = std::thread::current().id();
    s.ledger_disk_test = Some(Box::new(move |probe| {
        let worker = std::thread::current().id();
        started.send(worker).unwrap();
        if worker != main {
            held.recv_timeout(Duration::from_secs(30)).expect("release the reopened stamp check");
        }
        probe.changed_on_disk()
    }));
    // The parked record changed before the real pointer press. A sync
    // changed_on_disk would have set Loading instead of showing the known run.
    record(&ledger_folder(&dirs), "m_a2", Some("m_a"), true);
    backdate(&ledger_folder(&dirs), 100);
    // The conversation being left was checked a moment ago. The one reopened is checked at once, not when that one's
    // second is up.
    s.ledger_disk_check_at = 2.0;
    let mut rt = Box::new(rune::Runtime::with_text(s, crate::view,
        (1219.0, 800.0), rune::Env::new(true,1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES)));
    for _ in 0..12 { rt.frame(0.016); }
    let (x,y) = rt.find("recent-m_a").expect("the real parked conversation's sidebar row");
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.016);
    assert!(thread_says(&rt, "The late answer."), "its previously read reply is on the very first frame");
    assert!(!rt.state.ledger.as_ref().unwrap().loading, "the press did not synchronously decide whether disk changed");
    assert!(!thread_says(&rt, "Loading conversation…"));
    rt.update_if(|s,tx| ledger_tick(s, 1.0, tx));
    assert_ne!(entered.recv_timeout(Duration::from_secs(30)).expect("the reopened stamp check started"), main);
    assert!(rt.state.ledger.as_ref().unwrap().worker.is_some(), "the original Session remains with the pane");
    assert!(!rt.state.ledger_job.is_pending(), "only the stamp check is in flight");
    let (x,y) = rt.find("composer").expect("the real message box");
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.016);
    rt.key(rune::Key::Text("typing while the disk is held".into()).into()); rt.frame(0.016);
    assert_eq!(rt.state.draft.text, "typing while the disk is held");
    assert!(thread_says(&rt, "The late answer."));
    rt.update(|s,_| s.ledger_disk_test = Some(Box::new(|_| panic!("a second read started while the first was held"))));
    rt.update_if(|s,tx| ledger_tick(s, 2.25, tx));
    assert!(rt.state.ledger_disk_test.is_some(), "no second stamp worker was asked");
    rt.update(|s,_| s.ledger_disk_test = None);
    while woke.try_recv().is_ok() {}
    release.send(()).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        rt.update_if(|s,tx| ledger_tick(s, 2.25, tx));
        rt.frame(0.016);
        if thread_says(&rt, "m_a2's question") { break; }
        woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the changed stamp and then the history worker wake this window");
    }
    assert!(thread_says(&rt, "The late answer."));
    assert_eq!(rt.state.draft.text, "typing while the disk is held");
}

/// One read of the open conversation by the road a running turn uses: asked by the tick, answered by its worker.
fn read_once(s: &mut State) {
    s.ledger.as_mut().unwrap().due = 0.0;
    ledger_tick(s, 0.0, &mut Tx::default());
    assert!(s.ledger.as_ref().unwrap().worker.is_none(), "the reader is away on its worker");
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while s.ledger.as_ref().unwrap().worker.is_none() {
        assert!(std::time::Instant::now() < until, "the read never landed");
        std::thread::yield_now();
        ledger_tick(s, 0.0, &mut Tx::default());
    }
}

/// The column's kept rows are found by the list's address, so a read that brings nothing new must not move the list.
#[test]
fn a_read_that_finds_the_same_thread_leaves_the_list_where_it_is() {
    let (dirs, _hook, mut s) = window();
    record(&ledger_folder(&dirs), "m_a", None, true);
    open(&mut s, "m_a", None);
    read_once(&mut s);
    let first = s.ledger.as_ref().unwrap().items.clone();
    assert!(!first.is_empty(), "the record has a thread");
    let at = s.ledger.as_ref().unwrap().items.as_ptr();
    read_once(&mut s);
    assert_eq!(s.ledger.as_ref().unwrap().items, first);
    assert_eq!(s.ledger.as_ref().unwrap().items.as_ptr(), at, "the same thread was copied over itself");
    // New words do replace it.
    append_late_words(&dirs);
    read_once(&mut s);
    let pane = s.ledger.as_ref().unwrap();
    assert!(pane.items.iter().any(|item| matches!(item, ledger::Item::Assistant { text, .. } if text == "The late answer.")),
        "the late answer is in the list: {:?}", pane.items);
    assert_eq!(pane.items, pane.snapshot.items);
}
