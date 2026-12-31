use super::*;
use std::sync::mpsc;

const AT: &str = "2026-12-06T15:30:00.000Z";
const ASK: &str = "Read the opening fixture";
const ANSWER: &str = "The first frame already has this answer.";

// The real native Session has one engine store. The runner gives this child
// a throwaway profile, so other tests never see a store chosen by this fixture.
fn in_test_process(name: &str) -> bool {
    const CHILD: &str = "LOCUST_WARM_LEDGER_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() { return true; }
    let name = format!("ledger_warming::tests::{name}");
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--nocapture"])
        .env(CHILD, "1")
        .output()
        .expect("start the isolated warm-ledger test");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}", String::from_utf8_lossy(&out.stderr));
    false
}

struct Fixture {
    root: PathBuf,
    dir: PathBuf,
    _engine: native::hooks::Guard,
    state: State,
}

impl Fixture {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!("locust-warm-{}-{}", std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)));
        let dir = root.join("electron/mission-ledger");
        std::fs::create_dir_all(&dir).unwrap();
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let guard = native::hooks::install(store.clone(), None);
        let mut state = State::default();
        state.data = Some(store);
        Self { root, dir, _engine: guard, state }
    }

    fn write(&self, id: &str) {
        let header = serde_json::json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
            "missionId":id,"prompt":ASK,"runtime":"claude","model":"claude","createdAt":AT,"sandbox":"read-only"
        }});
        let row = |sequence, kind, payload: serde_json::Value| serde_json::json!({
            "schemaVersion":27,"recordType":"mission.event",
            "event":{"sequence":sequence,"type":kind,"occurredAt":AT,"payload":payload}
        });
        std::fs::write(self.dir.join(format!("{id}.jsonl")), format!("{header}\n{}\n{}\n{}\n",
            row(1, "run.started", serde_json::json!({})),
            row(2, "message.delta", serde_json::json!({"itemId":"answer","operation":"append","text":ANSWER,"final":true})),
            row(3, "run.completed", serde_json::json!({})))).unwrap();
        // A record on disk was written before anyone reads it: the folder's time is outside the
        // reader's same-moment window (ledger.rs folders_unchanged), as a real record's is.
        let earlier = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for path in [self.dir.join(format!("{id}.jsonl")), self.dir.clone()] {
            std::fs::File::open(&path).unwrap().set_times(std::fs::FileTimes::new().set_modified(earlier)).unwrap();
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}

fn candidate(id: &str) -> Candidate {
    Candidate {
        row: ConversationRow { id: id.into(), title: ASK.into(), teammate: "Claude Code".into(),
            started_by: "ledger".into(), state: "completed".into(), updated: AT.into() },
        header: Teammate { id: LEDGER_TARGET.into(), name: "Claude Code".into(), role: "Conversation".into(),
            runtime: Some("claude".into()), model: Some("claude".into()), account: None, busy: false,
            runs_in: String::new(), folder: None },
        kept: false,
        known: None,
    }
}

fn batch(ids: impl IntoIterator<Item = &'static str>) -> RecentBatch {
    let rows: Vec<_> = ids.into_iter().map(|id| candidate(id).row).collect();
    let summaries = rows.iter().map(|row| (row.id.clone(), ledger::Summary {
        mission_id: row.id.clone(), title: ASK.into(), runtime: "claude".into(), model: "claude".into(),
        updated: row.updated.clone(), ..Default::default()
    })).collect();
    RecentBatch { rows, summaries, workroom_messages: HashMap::new(), mission_owners: HashMap::new(),
        relay_hop_cap: 0, local: true, total: None, damage: Default::default() }
}

fn waker(s: &State) -> mpsc::Receiver<()> {
    let (send, ready) = mpsc::channel();
    s.recents.warmer.job.set_waker(Arc::new(move || { let _ = send.send(()); }));
    ready
}

fn land(s: &mut State, ready: mpsc::Receiver<()>) {
    let until = std::time::Instant::now() + Duration::from_secs(60);
    // The warm read replies first; its adoption stamp check then replies on
    // the same slot. The old assertions still concern the admitted pane.
    loop {
        if take(s) { break; }
        ready.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the history warmer did not finish");
    }
}

fn warming(s: &State) -> bool {
    s.recents.warmer.staged.is_some()
}

fn history_poll(s: &mut State, _now: f64, tx: &mut Tx) -> bool {
    super::super::land_recent(s, tx, 0.0)
}

fn thread(s: &State, cx: &mut Cx<State>) -> El {
    let p = Palette::new(cx.system_dark());
    if let Some(pane) = &s.ledger {
        return col().children([text(s.status.clone()), crate::messages::message_column(&pane.items, "Claude Code", &p, s)]);
    }
    crate::sidebar::sidebar(s, &p)
}

#[test]
fn a_first_sidebar_press_draws_the_unopened_conversation_without_loading() {
    if !in_test_process("a_first_sidebar_press_draws_the_unopened_conversation_without_loading") { return; }
    let mut f = Fixture::new();
    f.write("m_first");
    let folder = f.root.join("owned-project");
    std::fs::create_dir(&folder).unwrap();
    let folder = folder.to_string_lossy().into_owned();
    let mut owner = candidate("m_first").header;
    owner.id = "tm_wren".into();
    owner.name = "Wren".into();
    owner.folder = Some(folder.clone());
    f.state.teammates.push(owner);
    locust_core::people::record_owner(f.state.data.as_ref().unwrap(), "m_first", "tm_wren").unwrap();
    let (send, listed) = mpsc::channel();
    f.state.recents.list.set_waker(Arc::new(move || { let _ = send.send(()); }));
    let ready = waker(&f.state);
    f.state.recents.request((), |()| {
        let mut batch = batch(["m_first"]);
        batch.mission_owners.insert("m_first".into(), "tm_wren".into());
        Ok(batch)
    });
    listed.recv_timeout(Duration::from_secs(60)).expect("the listing did not finish");
    history_poll(&mut f.state, 0.0, &mut Tx::default());
    assert_eq!(f.state.recent.first().map(|row| row.id.as_str()), Some("m_first"), "the list shows before its warm readers");
    let until = std::time::Instant::now() + Duration::from_secs(60);
    while warming(&f.state) {
        history_poll(&mut f.state, 0.0, &mut Tx::default());
        if !warming(&f.state) { break; }
        ready.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("warming did not finish");
    }
    assert!(f.state.ledger.is_none());
    assert_eq!(f.state.recent[0].id, "m_first");
    let s = std::mem::take(&mut f.state);
    let mut rt = rune::Runtime::new(s, thread, (1215., 800.), rune::Env::new(true, 1.));
    rt.frame(0.0);
    let (x, y) = rt.find("conversation-open-m_first").expect("the listed row");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.status, "Ready");
    let pane = rt.state.ledger.as_ref().unwrap();
    assert!(!pane.loading);
    assert_eq!(pane.header.folder.as_deref(), Some(folder.as_str()));
    let words: Vec<_> = rt.elements().iter().filter_map(|el| el.text.clone()).collect();
    assert!(words.iter().any(|word| word.contains(ANSWER)), "{words:?}");
    assert!(!words.iter().any(|word| word.contains("Loading conversation")));
}

#[test]
fn a_paused_reader_never_stops_a_window_frame_and_never_rereads_a_kept_tip() {
    if !in_test_process("a_paused_reader_never_stops_a_window_frame_and_never_rereads_a_kept_tip") { return; }
    let mut f = Fixture::new();
    f.write("m_first");
    let ready = waker(&f.state);
    let ui = std::thread::current().id();
    let (started, off_window) = mpsc::channel();
    let (resume, paused) = mpsc::channel();
    let _ = stage_with(&mut f.state, batch(["m_first"]), move |candidate, dir| {
        let on = std::thread::current().id();
        started.send(on).unwrap();
        if on != ui {
            paused.recv_timeout(Duration::from_secs(60)).expect("the window did not release the worker");
        }
        read(candidate, dir)
    });
    assert!(warming(&f.state));
    let worker = off_window.recv_timeout(Duration::from_secs(60)).expect("the warm job did not start");
    assert_ne!(worker, ui);
    assert!(!take(&mut f.state));
    assert!(f.state.parked_ledgers.is_empty());
    resume.send(()).unwrap();
    land(&mut f.state, ready);
    assert_eq!(f.state.parked_ledgers.len(), 1);
    let _ = stage_with(&mut f.state, batch(["m_first"]), |_, _| panic!("a parked tip must not be read again"));
    assert!(!warming(&f.state), "nothing is left to warm");
}

fn sizes(f: &Fixture, budget: u64, sizes: &[u64]) -> Vec<String> {
    for id in ["a", "b", "c"] { f.write(id); }
    read_prefix(["a", "b", "c"].into_iter().take(sizes.len()).map(candidate).collect(),
        f.dir.clone(), budget, COUNT, |candidate, dir| {
            let index = candidate.row.id.as_bytes()[0] as usize - b'a' as usize;
            let mut warm = read(candidate, dir).unwrap();
            warm.stamps[0].len = sizes[index];
            Some(warm)
        }).entries.into_iter().map(|warm| warm.id().to_owned()).collect()
}

// case: stops adding missions once the response would exceed its budget
#[test]
fn stops_warming_at_the_first_record_that_exceeds_the_budget() {
    if !in_test_process("stops_warming_at_the_first_record_that_exceeds_the_budget") { return; }
    let f = Fixture::new();
    assert_eq!(sizes(&f, BYTES, &[BYTES / 2, BYTES / 2, 1]), ["a", "b"]);
    assert_eq!(sizes(&f, BYTES, &[BYTES / 2, BYTES, 1]), ["a"], "no skipping over the large second row");
}

// case: always returns the first mission even when it alone is over budget
#[test]
fn warmlist_always_keeps_the_first_record() {
    if !in_test_process("warmlist_always_keeps_the_first_record") { return; }
    let f = Fixture::new();
    assert_eq!(sizes(&f, BYTES, &[BYTES + 1, 1, 1]), ["a"]);
}

// case: keeps everything when the whole response fits
#[test]
fn warmlist_keeps_every_record_that_fits() {
    if !in_test_process("warmlist_keeps_every_record_that_fits") { return; }
    let f = Fixture::new();
    assert_eq!(sizes(&f, BYTES, &[120, 120, 120]), ["a", "b", "c"]);
}

#[test]
fn deleted_and_moved_records_do_not_come_back_from_a_late_reader() {
    if !in_test_process("deleted_and_moved_records_do_not_come_back_from_a_late_reader") { return; }
    let mut f = Fixture::new();
    f.write("m_deleted");
    f.write("m_moved");
    let ready = waker(&f.state);
    let _ = stage(&mut f.state, batch(["m_deleted", "m_moved"]));
    assert!(warming(&f.state));
    ready.recv_timeout(Duration::from_secs(60)).expect("the worker did not finish");
    std::fs::remove_file(f.dir.join("m_deleted.jsonl")).unwrap();
    std::fs::rename(f.dir.join("m_moved.jsonl"), f.root.join("m_moved.jsonl")).unwrap();
    assert!(!take(&mut f.state), "the adoption check has been requested");
    ready.recv_timeout(Duration::from_secs(60)).expect("the validation did not finish");
    assert!(take(&mut f.state));
    assert!(f.state.parked_ledgers.is_empty());
}

#[test]
fn job216_warm_adoption_has_exactly_one_validation_phase() {
    if !in_test_process("job216_warm_adoption_has_exactly_one_validation_phase") { return; }
    let mut f = Fixture::new();
    f.write("m_first");
    let ready = waker(&f.state);
    let _ = stage(&mut f.state, batch(["m_first"]));
    ready.recv_timeout(Duration::from_secs(60)).expect("read ends");
    assert!(!take(&mut f.state), "a warm pane is not admitted before its receipt's stamps are checked");
    ready.recv_timeout(Duration::from_secs(60)).expect("validation ends");
    assert!(take(&mut f.state), "it is admitted after exactly one validation");
    assert_eq!(f.state.parked_ledgers.len(), 1);
    assert!(!warming(&f.state));
}

#[test]
fn job216_an_empty_warm_answer_needs_no_adoption_scan() {
    if !in_test_process("job216_an_empty_warm_answer_needs_no_adoption_scan") { return; }
    let mut f = Fixture::new();
    f.write("m_first");
    let ready = waker(&f.state);
    let _ = stage_with(&mut f.state, batch(["m_first"]), |_,_| None);
    ready.recv_timeout(Duration::from_secs(60)).expect("the read answered");
    assert!(take(&mut f.state), "no panes to validate means no second request");
    assert!(f.state.parked_ledgers.is_empty());
    assert!(!warming(&f.state));
}

#[test]
fn job216_a_new_list_cancels_held_validation_and_requires_its_own_stamp_check() {
    if !in_test_process("job216_a_new_list_cancels_held_validation_and_requires_its_own_stamp_check") { return; }
    let mut f = Fixture::new();
    f.write("m_first");
    f.write("m_second");
    let ready = waker(&f.state);
    let (started, entered) = mpsc::channel();
    let (release, held) = mpsc::channel();
    f.state.recents.warmer.validate_once = Some(Box::new(move |stamp| {
        started.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
        stamp.holds()
    }));
    let _ = stage(&mut f.state, batch(["m_first"]));
    ready.recv_timeout(Duration::from_secs(60)).expect("first read");
    assert!(!take(&mut f.state));
    entered.recv_timeout(Duration::from_secs(30)).expect("old validation held");
    let _ = stage(&mut f.state, batch(["m_second"]));
    release.send(()).unwrap();
    ready.recv_timeout(Duration::from_secs(60)).expect("second read");
    std::fs::remove_file(f.dir.join("m_second.jsonl")).unwrap();
    assert!(!take(&mut f.state), "new list needs its own validation, even when replacing that phase");
    ready.recv_timeout(Duration::from_secs(60)).expect("second validation");
    assert!(take(&mut f.state));
    assert!(f.state.parked_ledgers.is_empty(), "neither the stale pane nor newly missing pane was admitted");
}

// Electron mission-history.ts:897–916,930–943: reading a whole warm
// history answer is never renderer I/O. Native's late stamp validation
// likewise belongs on its worker; a sidebar press still opens while held.
#[test]
fn job216_a_held_warm_stamp_check_leaves_the_sidebar_pressable_and_wakes_on_release() {
    if !in_test_process("job216_a_held_warm_stamp_check_leaves_the_sidebar_pressable_and_wakes_on_release") { return; }
    let mut f = Fixture::new();
    f.write("m_first");
    f.write("m_other");
    let ready = waker(&f.state);
    let (started, entered) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let window = std::thread::current().id();
    f.state.recents.warmer.validate_once = Some(Box::new(move |stamp| {
        let worker = std::thread::current().id();
        started.send(worker).unwrap();
        if worker == window { return false; }
        held.recv_timeout(Duration::from_secs(30)).expect("release the held stamp");
        stamp.holds()
    }));
    let listed = stage(&mut f.state, batch(["m_first", "m_other"]));
    f.state.recent = listed.rows;
    f.state.ledger_summaries = listed.summaries.into();
    // The list landed with its owners read: a press asks for no second list, which would drop this batch.
    f.state.mission_owners_known = true;
    ready.recv_timeout(Duration::from_secs(60)).expect("the read did not finish");
    let mut rt = Box::new(rune::Runtime::new(std::mem::take(&mut f.state), thread,
        (1215., 800.), rune::Env::new(true, 1.)));
    rt.update_if(|s,tx| history_poll(s, 0.0, tx));
    let worker = entered.recv_timeout(Duration::from_secs(30)).expect("validation starts");
    assert_ne!(worker, window, "adoption validation is worker I/O");
    rt.frame(0.0);
    assert!(rt.state.parked_ledgers.is_empty(), "unvalidated history is not yet a ready pane");
    let (x,y) = rt.find("conversation-open-m_other").expect("the real sidebar row remains");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.016);
    assert_eq!(rt.state.ledger.as_ref().unwrap().conversation.conversation_id.as_deref(), Some("m_other"),
        "a sidebar press does not wait for a held validation");
    // The second entry's stamp may follow the first in the same batch.
    release.send(()).unwrap();
    release.send(()).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(60);
    while warming(&rt.state) {
        rt.update_if(|s,tx| history_poll(s, 0.0, tx));
        if !warming(&rt.state) { break; }
        ready.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("validation wakes the window");
    }
    assert_eq!(rt.state.ledger.as_ref().unwrap().conversation.conversation_id.as_deref(), Some("m_other"));
    assert_eq!(rt.state.parked_ledgers.len(), 1, "only the unopened, validated pane is parked");
    assert!(already_has_pane(&rt.state, "m_first"));
}

// A project change between the read and its stamp receipt must not park
// that project's history in another project's window.
#[test]
fn job216_a_stamp_receipt_cannot_adopt_a_pane_after_the_project_changed() {
    if !in_test_process("job216_a_stamp_receipt_cannot_adopt_a_pane_after_the_project_changed") { return; }
    let mut f = Fixture::new();
    f.write("m_first");
    let ready = waker(&f.state);
    let (started, entered) = mpsc::channel();
    let (release, held) = mpsc::channel();
    f.state.home.folder_path = Some("project_a".into());
    f.state.recents.warmer.validate_once = Some(Box::new(move |stamp| {
        started.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
        stamp.holds()
    }));
    let _ = stage(&mut f.state, batch(["m_first"]));
    ready.recv_timeout(Duration::from_secs(60)).expect("read completes");
    assert!(!take(&mut f.state), "adoption must await validation");
    entered.recv_timeout(Duration::from_secs(30)).expect("validation begins");
    f.state.home.folder_path = Some("project_b".into());
    release.send(()).unwrap();
    ready.recv_timeout(Duration::from_secs(60)).expect("validation completes");
    assert!(!take(&mut f.state));
    assert!(f.state.parked_ledgers.is_empty());
}

#[test]
fn an_opened_pane_outlasts_warmed_ones_when_the_cache_fills() {
    if !in_test_process("an_opened_pane_outlasts_warmed_ones_when_the_cache_fills") { return; }
    let mut f = Fixture::new();
    let rows: Vec<_> = (0..20).map(|n| format!("m_warm_{n:02}")).collect();
    let ids: Vec<_> = rows.iter().map(String::as_str).collect();
    for id in &ids { f.write(id); }
    let ready = waker(&f.state);
    let mut entries = batch([]);
    for id in &ids {
        let row = candidate(id).row;
        entries.summaries.insert(row.id.clone(), ledger::Summary { mission_id: row.id.clone(), runtime: "claude".into(),
            model: "claude".into(), ..Default::default() });
        entries.rows.push(row);
    }
    let _ = stage(&mut f.state, entries);
    assert!(warming(&f.state));
    let _ = land(&mut f.state, ready);
    assert_eq!(f.state.parked_ledgers.len(), 20);
    open_recent_for_test(&mut f.state, "m_person", ASK);
    // The oldest warm pane is what the person asks to see while the cache is full.
    // Parking the current pane must not evict that target before it is opened.
    begin_ledger(&mut f.state, "m_warm_19".into(), ASK.into(), candidate("m_warm_19").header,
        None, &mut Tx::default());
    assert_eq!(f.state.status, "Ready", "the oldest warm pane still opens immediately");
    assert!(!f.state.ledger.as_ref().unwrap().loading);
    open_recent_for_test(&mut f.state, "m_next", ANSWER);
    assert_eq!(f.state.parked_ledgers.len(), 20);
    assert!(already_has_pane(&f.state, "m_person"));
    assert!(already_has_pane(&f.state, "m_warm_19"), "a clicked pane stays ahead of warmed ones");
    assert!(already_has_pane(&f.state, "m_warm_00"));
    assert!(!already_has_pane(&f.state, "m_warm_18"));
}

fn open_recent_for_test(s: &mut State, id: &str, words: &str) {
    begin_ledger(s, id.into(), "fixture".into(), candidate(id).header, None, &mut Tx::default());
    let pane = s.ledger.as_mut().unwrap();
    pane.items = vec![ledger::Item::User(words.into())];
    pane.loading = false;
}

#[test]
fn a_warm_result_from_the_previous_project_never_lands() {
    if !in_test_process("a_warm_result_from_the_previous_project_never_lands") { return; }
    let mut f = Fixture::new();
    f.write("m_first");
    f.state.home.folder_path = Some("project_a".into());
    let ready = waker(&f.state);
    let _ = stage(&mut f.state, batch(["m_first"]));
    assert!(warming(&f.state));
    ready.recv_timeout(Duration::from_secs(60)).expect("the worker did not finish");
    f.state.home.folder_path = Some("project_b".into());
    assert!(!take(&mut f.state));
    assert!(f.state.parked_ledgers.is_empty());
}

#[test]
fn history_waits_for_the_recorded_owners_folder_when_the_team_is_still_landing() {
    if !in_test_process("history_waits_for_the_recorded_owners_folder_when_the_team_is_still_landing") { return; }
    let mut f = Fixture::new();
    f.write("m_first");
    let path = f.root.join("owned");
    std::fs::create_dir(&path).unwrap();
    let folder = path.to_string_lossy().into_owned();
    let mut owner = candidate("m_first").header;
    owner.id = "tm_wren".into();
    owner.folder = Some(folder.clone());
    let mut listing = batch(["m_first"]);
    listing.mission_owners.insert("m_first".into(), owner.id.clone());
    let warm_ready = waker(&f.state);
    let (send_team, team_ready) = mpsc::channel();
    f.state.team.set_waker(Arc::new(move || { let _ = send_team.send(()); }));
    let (release, paused) = mpsc::channel();
    f.state.team.request((), move |()| {
        paused.recv_timeout(Duration::from_secs(60)).expect("the fixture did not release its team");
        Ok((Kind::Native, vec![owner], None))
    });
    let _ = stage(&mut f.state, listing);
    assert!(warming(&f.state));
    assert!(f.state.recents.warmer.waiting_for_team);
    assert!(f.state.parked_ledgers.is_empty());
    release.send(()).unwrap();
    team_ready.recv_timeout(Duration::from_secs(60)).expect("the team did not arrive");
    f.state.teammates = f.state.team.take().unwrap().unwrap().1;
    assert!(!take(&mut f.state), "the reader is started off the window thread");
    let _ = land(&mut f.state, warm_ready);
    assert_eq!(f.state.parked_ledgers[0].header.folder.as_ref(), Some(&folder));
}

#[test]
fn a_warmed_pane_the_cap_pushes_out_is_forgotten_by_the_warmer() {
    if !in_test_process("a_warmed_pane_the_cap_pushes_out_is_forgotten_by_the_warmer") { return; }
    let mut f = Fixture::new();
    let rows: Vec<_> = (0..20).map(|n| format!("m_cap_{n:02}")).collect();
    let ids: Vec<_> = rows.iter().map(String::as_str).collect();
    for id in &ids { f.write(id); }
    let ready = waker(&f.state);
    let mut entries = batch([]);
    for id in &ids {
        let row = candidate(id).row;
        entries.summaries.insert(row.id.clone(), ledger::Summary { mission_id: row.id.clone(), runtime: "claude".into(),
            model: "claude".into(), ..Default::default() });
        entries.rows.push(row);
    }
    let _ = stage(&mut f.state, entries);
    assert!(warming(&f.state));
    let _ = land(&mut f.state, ready);
    assert_eq!(f.state.recents.warmer.warmed.len(), 20);
    let oldest = f.state.parked_ledgers[0].conversation.conversation_id.clone().unwrap();
    open_recent_for_test(&mut f.state, "m_person", ASK);
    open_recent_for_test(&mut f.state, "m_next", ANSWER);
    assert!(!already_has_pane(&f.state, &oldest), "the cap pushed the oldest warm pane out");
    assert!(!f.state.recents.warmer.warmed.contains(&oldest), "the warmer still counts a pane it no longer has");
    assert_eq!(f.state.recents.warmer.warmed.len(), 19);
}

#[test]
fn a_conversation_already_open_or_kept_is_never_read_by_the_warmer() {
    if !in_test_process("a_conversation_already_open_or_kept_is_never_read_by_the_warmer") { return; }
    let mut f = Fixture::new();
    for id in ["m_open", "m_parked", "m_cold"] { f.write(id); }
    open_recent_for_test(&mut f.state, "m_parked", ASK);
    open_recent_for_test(&mut f.state, "m_open", ANSWER);
    assert!(already_has_pane(&f.state, "m_parked") && already_has_pane(&f.state, "m_open"));
    let ready = waker(&f.state);
    let (seen, read_ids) = mpsc::channel();
    let _ = stage_with(&mut f.state, batch(["m_open", "m_parked", "m_cold"]), move |candidate, dir| {
        seen.send(candidate.row.id.clone()).unwrap();
        read(candidate, dir)
    });
    land(&mut f.state, ready);
    let read_ids: Vec<String> = read_ids.try_iter().collect();
    assert_eq!(read_ids, ["m_cold"], "a shown or kept conversation was read again");
    assert!(already_has_pane(&f.state, "m_cold"));
}

#[test]
fn a_newer_list_with_nothing_to_warm_drops_the_earlier_lists_warming() {
    if !in_test_process("a_newer_list_with_nothing_to_warm_drops_the_earlier_lists_warming") { return; }
    let mut f = Fixture::new();
    f.write("m_older");
    let (resume, paused) = mpsc::channel::<()>();
    let _ = stage_with(&mut f.state, batch(["m_older"]), move |candidate, dir| {
        paused.recv_timeout(Duration::from_secs(60)).expect("the test did not release the worker");
        read(candidate, dir)
    });
    assert!(warming(&f.state));
    // The next list no longer has it: nothing is left to warm, and the earlier read is not this list's.
    let _ = stage(&mut f.state, batch([]));
    assert!(!warming(&f.state), "the earlier list's warming is still waiting to land");
    // A cancelled job may already have let its worker go; either way nothing of it lands.
    let _ = resume.send(());
    assert!(!take(&mut f.state));
    assert!(f.state.parked_ledgers.is_empty());
}


// A real warm receipt reaches the sidebar and thread before the window
// paints; repainting the same history must never reproject its step pieces.
#[test]
fn job207_a_warm_thread_paints_without_rebuilding_the_recorded_step_projection() {
    if !in_test_process("job207_a_warm_thread_paints_without_rebuilding_the_recorded_step_projection") { return; }
    let mut f = Fixture::new();
    f.write("m_first");
    let ready = waker(&f.state);
    let listed = stage_with(&mut f.state, batch(["m_first"]), read);
    f.state.recent = listed.rows;
    f.state.ledger_summaries = listed.summaries.into();
    land(&mut f.state, ready);
    let mut rt = Box::new(rune::Runtime::new(std::mem::take(&mut f.state), thread, (1215., 800.), rune::Env::new(true, 1.)));
    rt.frame(0.0);
    let (x, y) = rt.find("conversation-open-m_first").expect("the warmed sidebar row");
    locust_core::steps_fold::take_thread_piece_calls();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.elements().iter().filter_map(|e| e.text.as_deref()).any(|words| words.contains(ANSWER)));
    assert_eq!(locust_core::steps_fold::take_thread_piece_calls(), 0, "a worker already prepared the drawn history");
    // Force another actual view commit (as typing does), still the same receipt.
    rt.update(|s, _| s.status = "Repaint".into());
    rt.frame(0.016);
    assert!(rt.elements().iter().filter_map(|e| e.text.as_deref()).any(|words| words.contains(ANSWER)));
    assert_eq!(locust_core::steps_fold::take_thread_piece_calls(), 0, "drawing unchanged history cannot fold its steps again");
}

// A real prepared receipt and the unprepared rendering of the very same
// items must make the same drawn row sequence and geometry, not merely the
// same piece count. The ledger includes tool folds, a plan and a continuation.
#[test]
fn job207_the_prepared_thread_draws_the_exact_cold_rows() {
    if !in_test_process("job207_the_prepared_thread_draws_the_exact_cold_rows") { return; }
    let mut f = Fixture::new();
    // Use the channel that posts on disk, not fabricated projected peer
    // rows: the actual ledger links are joined to the actual workroom read.
    let workroom = locust_core::workroom::Workroom::for_store(f.state.data.as_ref().unwrap());
    let peer = workroom.post(
        &locust_core::workroom::Party { teammate_id: "tm_peer".into(), name: "Fixture peer".into() },
        "m_peer",
        &locust_core::workroom::Party { teammate_id: "tm_owner".into(), name: "Fixture owner".into() },
        "The peer checked the sample.", None,
    ).unwrap();
    f.state.workroom_messages = workroom.read().messages.into_iter().map(|m| (m.message_id.clone(), m)).collect();
    let row = |id: &str, parent: Option<(&str, &str)>, words: &str, ending: &str| {
        let handoff = parent.is_some_and(|(_, reason)| reason == "route-switch");
        let mut metadata = serde_json::json!({"missionId":id,"prompt":words,"runtime":if handoff {"codex"} else {"claude"},"model":if handoff {"gpt-5"} else {"claude"},"createdAt":AT,"sandbox":"read-only"});
        if let Some((parent, reason)) = parent {
            metadata["continuesFrom"] = serde_json::json!({"missionId":parent,"reason":reason});
        }
        if handoff { metadata["startedBy"] = serde_json::json!({"kind":"carry-on","from":"claude"}); }
        let header = serde_json::json!({"schemaVersion":27,"recordType":"mission.created","metadata":metadata});
        let event = |sequence, kind, payload: serde_json::Value| serde_json::json!({
            "schemaVersion":27,"recordType":"mission.event",
            "event":{"sequence":sequence,"type":kind,"occurredAt":AT,"payload":payload}
        });
        let mut events = vec![event(1,"run.started",serde_json::json!({}))];
        if ending != "run.cancelled" {
            events.extend([
                event(2,"tool.started",serde_json::json!({"itemId":format!("{id}-read"),"name":"Read","toolKind":"file_read","arguments":{"file_path":"sample.txt"}})),
                event(3,"tool.completed",serde_json::json!({"itemId":format!("{id}-read"),"name":"Read","toolKind":"file_read","output":"Sample"})),
                event(4,"plan.updated",serde_json::json!({"itemId":format!("{id}-plan"),"plan":[{"content":"Check the sample","status":"completed"}]})),
                event(5,"message.delta",serde_json::json!({"itemId":format!("{id}-answer"),"operation":"append","text":ANSWER,"final":true})),
            ]);
        }
        let payload = if ending == "run.failed" { serde_json::json!({"kind":"authentication-failed","message":"Provider needs sign-in"}) } else { serde_json::json!({}) };
        events.push(event(if ending == "run.cancelled" { 2 } else { 6 },ending,payload));
        if id == "m_first" {
            events.push(serde_json::json!({"schemaVersion":27,"recordType":"mission.peer","ledgerSequence":9,
                "occurredAt":AT,"link":{"direction":"received","messageId":peer.message_id,
                "peerTeammateId":"tm_peer","occurredAt":AT}}));
        }
        let lines = std::iter::once(header).chain(events).map(|v|v.to_string()).collect::<Vec<_>>().join("\n");
        std::fs::write(f.dir.join(format!("{id}.jsonl")), format!("{lines}\n")).unwrap();
    };
    row("m_first",None,ASK,"run.completed");
    // Keep the handoff and resend as two independent logical turns. A
    // stitched handoff replaces its turn metadata with the carry-on starter
    // (ledger.rs), whose own prompt is not a person's bubble.
    row("m_before_handoff",Some(("m_first","follow-up")),"Prepare another sample","run.failed");
    row("m_handoff",Some(("m_before_handoff","route-switch")),"Carry on","run.completed");
    row("m_stopped",Some(("m_handoff","follow-up")),"Check again","run.cancelled");
    row("m_retry",Some(("m_stopped","follow-up")),"Check again","run.completed");
    let ready = waker(&f.state);
    let listed = stage_with(&mut f.state, batch(["m_first"]), read);
    f.state.recent = listed.rows;
    f.state.ledger_summaries = listed.summaries.into();
    land(&mut f.state, ready);
    let mut rt = Box::new(rune::Runtime::new(std::mem::take(&mut f.state), thread, (1215., 3000.), rune::Env::new(true, 1.)));
    rt.frame(0.0);
    let (x, y) = rt.find("conversation-open-m_first").expect("the real warmed row");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.settle_all();
    rt.frame(0.016);
    assert!(rt.state.ledger_history.is_some());
    let actual = |rt: &rune::Runtime<State>| rt.elements().into_iter()
        .filter(|e| !e.exiting)
        .map(|e| (e.key,e.role,e.text,e.rect)).collect::<Vec<_>>();
    let all_paths = |rt: &rune::Runtime<State>| rt.elements().into_iter()
        .filter(|e| !e.exiting).map(|e| (e.path, e.parent, e.visible, e.label, e.help)).collect::<Vec<_>>();
    let prepared = actual(&rt);
    let prepared_paths = all_paths(&rt);
    assert!(prepared.iter().any(|(_,_,words,_)| words.as_ref().is_some_and(|w| w.contains(ANSWER))));
    let items = &rt.state.ledger.as_ref().unwrap().items;
    assert!(items.iter().any(|item| matches!(item,ledger::Item::Tool { .. })));
    assert!(items.iter().any(|item| matches!(item,ledger::Item::Plan { .. })));
    assert!(items.iter().any(|item| matches!(item,ledger::Item::Handoff { .. })));
    assert_eq!(locust_core::sent_again::given_way(items).len(), 1, "the stopped copy really gives way");
    assert_eq!(prepared.iter().filter(|(_,_,words,_)| words.as_deref() == Some("Check again")).count(), 1);
    assert!(prepared.iter().any(|(_,_,words,_)| words.as_deref() == Some("Handed off")), "the real stitched handoff is drawn");
    assert!(prepared.iter().any(|(key,_,_,_)| key.as_deref().is_some_and(|k| k.starts_with("peer-toggle-"))), "the ledger-linked workroom card is drawn");
    assert!(prepared.iter().any(|(_,_,words,_)| words.as_ref().is_some_and(|w| w.contains("The peer checked the sample."))), "its real workroom text comes through");
    rt.update(|s,_| s.ledger_history = None);
    rt.frame(0.016);
    rt.settle_all();
    rt.frame(0.016);
    assert_eq!(actual(&rt), prepared, "all mounted element keys, roles, text, order and rectangles agree");
    assert_eq!(all_paths(&rt), prepared_paths, "all mounted paths, parents, visible rectangles and accessible words agree");
}

// The warm worker is part of startup. Its validated parked history
// must be usable on the very next press without rebuilding the sidebar
// on receipt: only a held running turn can change its live captions.
#[test]
fn job248_a_finished_warm_receipt_saves_the_next_open_without_rebuilding_the_window(){
    if !in_test_process("job248_a_finished_warm_receipt_saves_the_next_open_without_rebuilding_the_window"){return;}
    let mut f=Fixture::new();f.write("m_first");
    let ready=waker(&f.state);
    let (release,held)=mpsc::channel();
    let listed=stage_with(&mut f.state,batch(["m_first"]),move|candidate,dir|{
        let _=held.recv();read(candidate,dir)
    });
    f.state.recent=listed.rows;f.state.ledger_summaries=listed.summaries.into();
    f.state.mission_owners_known=true;
    let mut rt=Box::new(rune::Runtime::new(std::mem::take(&mut f.state),thread,(1215.,800.),rune::Env::new(true,1.)));
    rt.poll=Some(history_poll);
    rt.frame(0.0);rt.settle_all();rt.frame(0.0);
    let commits=rt.stats.commits;
    assert!(rt.find("conversation-open-m_first").is_some());
    release.send(()).unwrap();
    let until=std::time::Instant::now()+Duration::from_secs(60);
    let mut wakes=0;
    while warming(&rt.state){
        ready.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the warm read or validation wakes");
        rt.frame(0.0);wakes+=1;
    }
    assert_eq!(rt.stats.commits,commits,"a completed warm receipt never rebuilds the unchanged sidebar");
    assert!(already_has_pane(&rt.state,"m_first"));
    eprintln!("JOB248_WARM_RECEIPT wakes={wakes} commits=0");
    let (x,y)=rt.find("conversation-open-m_first").unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    assert!(rt.elements().iter().filter_map(|e|e.text.as_deref()).any(|words|words.contains(ANSWER)));
    assert!(!rt.state.ledger.as_ref().unwrap().loading);
}

/// A turn that says nothing for a quarter of an hour looks over from the age of its record. The engine still runs it, so
/// the list says so too.
#[test]
fn a_quiet_turn_the_engine_still_runs_is_listed_at_work() {
    if !in_test_process("a_quiet_turn_the_engine_still_runs_is_listed_at_work") { return; }
    let mut f = Fixture::new();
    for id in ["m_quiet", "m_ended", "m_over"] { f.write(id); }
    f.state.engine_presentation_known = true;
    let mut known = locust_core::engine_api::PresentationReads::default();
    known.running = vec!["m_quiet".into(), "m_ended".into()];
    f.state.engine_presentation = Some(Arc::new(known));
    let (send, listed) = mpsc::channel();
    f.state.recents.list.set_waker(Arc::new(move || { let _ = send.send(()); }));
    f.state.recents.request((), |()| {
        let mut batch = batch(["m_quiet", "m_ended", "m_over"]);
        batch.summaries.get_mut("m_ended").unwrap().run_end = Some(ledger::RunEnd::Completed);
        Ok(batch)
    });
    listed.recv_timeout(Duration::from_secs(60)).expect("the listing did not finish");
    history_poll(&mut f.state, 0.0, &mut Tx::default());
    let state = |id: &str| f.state.recent.iter().find(|row| row.id == id).unwrap().state.clone();
    assert_eq!(state("m_quiet"), "running");
    assert_eq!(state("m_ended"), "completed", "its record has its end");
    assert_eq!(state("m_over"), "completed");
}
