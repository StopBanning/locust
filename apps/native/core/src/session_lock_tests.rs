//! Electron's session-lock.test.ts (apps/desktop/src/main/session-lock.test.ts on main), case for case, against the
//! port in session_lock.rs. Times come from each test's own clock, from T0 on; nothing reads the wall clock.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Barrier};

/// session-lock.test.ts:23 `T0`: 2026-12-02T06:38:10.000Z.
const T0: i64 = 1_796_193_490_000;
const RUNTIME: &str = "claude";
const SESSION: &str = "784d63d2-d9ba-4ae8-a987-7c9d60584c31";

pub(crate) struct Root(pub PathBuf);
impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
pub(crate) fn root() -> Root {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::SeqCst);
    let p = std::env::temp_dir().join(format!("locust-session-lock-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    Root(p)
}

/// session-lock.test.ts:25 `seams`: pid 100, Electron, every process alive and a Locust, the clock at T0.
pub(crate) fn seams(root: &Path) -> Seams {
    Seams {
        root: root.to_path_buf(),
        pid: 100,
        app: App::Electron,
        now: Arc::new(|| T0),
        alive: Arc::new(|_| true),
        is_locust: Arc::new(|_| true),
        before_beat_write: None,
    }
}
fn other(base: &Seams, pid: i64, app: App) -> Seams {
    Seams { pid, app, ..base.clone() }
}
fn clock(base: &Seams, now: &Arc<AtomicI64>) -> Seams {
    let now = now.clone();
    Seams { now: Arc::new(move || now.load(Ordering::SeqCst)), ..base.clone() }
}
fn dead(base: &Seams, pid: i64) -> Seams {
    Seams { alive: Arc::new(move |p| p != pid), ..base.clone() }
}
fn held(t: Take) -> Held {
    match t {
        Take::Held(h) => h,
        Take::Refused { holder, .. } => panic!("refused, held by {holder:?}"),
        Take::Unlocked { why } => panic!("unlocked: {why}"),
    }
}
fn refused(t: Take) -> (Body, bool) {
    match t {
        Take::Refused { holder, own } => (holder, own),
        Take::Held(h) => panic!("taken (took over {:?})", h.took_over()),
        Take::Unlocked { why } => panic!("unlocked: {why}"),
    }
}
fn path(s: &Seams) -> PathBuf {
    s.root.join(lock_name(RUNTIME, SESSION))
}
fn theirs(pid: i64, mission: &str) -> String {
    Body {
        runtime: RUNTIME.into(),
        session_id: SESSION.into(),
        pid,
        app: App::Native,
        mission_id: mission.into(),
        taken_at: iso(T0),
        beat_at: None,
    }
    .to_text()
}
fn on_disk(s: &Seams) -> Body {
    parse(&std::fs::read_to_string(path(s)).unwrap()).unwrap()
}

// case: a second take of a held session is refused, and says who holds it
#[test]
fn a_second_take_of_a_held_session_is_refused_and_says_who_holds_it() {
    let r = root();
    let mine = seams(&r.0);
    let _first = held(take(&mine, RUNTIME, SESSION, "mission_a"));
    let (holder, own) = refused(take(&other(&mine, 200, App::Native), RUNTIME, SESSION, "mission_b"));
    assert!(!own);
    assert_eq!((holder.pid, holder.app, holder.mission_id.as_str()), (100, App::Electron, "mission_a"));
    // The same app asking again is told it is its own (its queue applies), not the other app's.
    let (_, own) = refused(take(&mine, RUNTIME, SESSION, "mission_c"));
    assert!(own);
}

// case: a released lock can be taken by the other app
#[test]
fn a_released_lock_can_be_taken_by_the_other_app() {
    let r = root();
    let mine = seams(&r.0);
    let first = held(take(&mine, RUNTIME, SESSION, "mission_a"));
    first.release();
    let _other = held(take(&other(&mine, 200, App::Native), RUNTIME, SESSION, "mission_b"));
}

// case: a lock whose holder has died is taken over, and the take says whose it was
#[test]
fn a_lock_whose_holder_has_died_is_taken_over_and_says_whose_it_was() {
    let r = root();
    let base = seams(&r.0);
    let left = held(take(&other(&base, 300, App::Electron), RUNTIME, SESSION, "mission_dead"));
    std::mem::forget(left); // its run ended without a release: the process is gone
    let taker = held(take(&dead(&base, 300), RUNTIME, SESSION, "mission_new"));
    let was = taker.took_over().expect("says whose it was");
    assert_eq!((was.pid, was.mission_id.as_str()), (300, "mission_dead"));
    assert_eq!(on_disk(&base).mission_id, "mission_new");
}

// case: a holder pid now owned by something that is not Locust is stale
#[test]
fn a_holder_pid_now_owned_by_something_that_is_not_locust_is_stale() {
    let r = root();
    let body = parse(&theirs(300, "m")).unwrap();
    let not_locust = Seams { is_locust: Arc::new(|_| false), ..seams(&r.0) };
    assert!(is_stale(Some(&body), &not_locust));
    assert!(!is_stale(Some(&body), &seams(&r.0)));
    if !cfg!(windows) {
        let ps = |comm: &'static str, args: &'static str| {
            move |_file: &str, argv: &[&str]| if argv.contains(&"comm=") { comm.to_owned() } else { args.to_owned() }
        };
        assert!(process_is_locust(4242, &ps("/Applications/Locust.app/Contents/MacOS/Locust\n", "")));
        assert!(process_is_locust(4242, &ps("/Users/x/work/dogfood-bin/locust-native-233d16c46\n", "")));
        assert!(!process_is_locust(4242, &ps("/usr/sbin/cupsd\n", "")));
        // A `ps` that was too slow to answer says nothing about whose it is.
        assert!(process_is_locust(4242, &ps("", "")));
        assert!(process_is_locust(4242, &ps("Electron", "")));
        // The development build is Electron running this app; any other Electron app on a reused pid is not Locust.
        assert!(process_is_locust(4242, &ps("Electron", "/x/Electron /Users/x/work/locust/apps/desktop")));
        assert!(!process_is_locust(4242, &ps("Electron", "/Applications/Slack.app/Contents/MacOS/Electron")));
    }
}

// case: a lock its live holder stopped beating goes stale, so a missed release cannot block the session for ever
#[test]
fn a_lock_its_live_holder_stopped_beating_goes_stale() {
    let r = root();
    let now = Arc::new(AtomicI64::new(T0));
    let base = clock(&seams(&r.0), &now);
    let leaked = held(take(&other(&base, 300, App::Native), RUNTIME, SESSION, "mission_leaked"));
    now.store(T0 + STALE_AFTER_MS - 1_000, Ordering::SeqCst);
    leaked.beat().unwrap();
    now.store(T0 + STALE_AFTER_MS + 5_000, Ordering::SeqCst);
    refused(take(&base, RUNTIME, SESSION, "mission_b"));
    now.store(T0 + 2 * STALE_AFTER_MS + 5_000, Ordering::SeqCst);
    let taker = held(take(&base, RUNTIME, SESSION, "mission_b"));
    assert_eq!(taker.took_over().unwrap().mission_id, "mission_leaked");
    std::mem::forget(leaked);
}

// case: a live holder that slept or stalled keeps its lock well past a missed beat
#[test]
fn a_live_holder_that_slept_or_stalled_keeps_its_lock() {
    let r = root();
    let now = Arc::new(AtomicI64::new(T0));
    let base = clock(&seams(&r.0), &now);
    let _asleep = held(take(&other(&base, 300, App::Native), RUNTIME, SESSION, "mission_asleep"));
    // Five minutes with the lid shut: no beats, holder alive. The other app must not take it over.
    now.store(T0 + 5 * 60_000, Ordering::SeqCst);
    let (_, own) = refused(take(&base, RUNTIME, SESSION, "mission_b"));
    assert!(!own);
}

// case: a beat that lands after another app took the lock over marks it lost and leaves the new holder alone
#[test]
fn a_beat_after_a_takeover_marks_it_lost_and_leaves_the_new_holder_alone() {
    let r = root();
    let base = seams(&r.0);
    let p = path(&base);
    let their = theirs(500, "mission_theirs");
    let write_theirs = {
        let (p, their) = (p.clone(), their.clone());
        Arc::new(move || std::fs::write(&p, &their).unwrap()) as Arc<dyn Fn() + Send + Sync>
    };
    let mine = held(take(&Seams { before_beat_write: Some(write_theirs), ..base.clone() }, RUNTIME, SESSION, "mission_mine"));
    mine.beat().unwrap();
    // The beat saw theirs before writing: it says it is lost, wrote nothing, and never beats or releases again.
    assert!(mine.lost());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), their);
    mine.beat().unwrap();
    mine.release();
    assert_eq!(std::fs::read_to_string(&p).unwrap(), their);
    let tmp: Vec<_> = std::fs::read_dir(&r.0).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
    assert!(tmp.is_empty(), "the beat's scratch file is gone");
}

// case: a lock folder that cannot be written runs the turn unlocked and says why
#[test]
fn a_lock_folder_that_cannot_be_written_runs_the_turn_unlocked_and_says_why() {
    let r = root();
    let base = seams(&r.0);
    let blocker = r.0.join("not-a-folder");
    std::fs::write(&blocker, "x").unwrap();
    match take(&Seams { root: blocker.join("session-locks"), ..base }, RUNTIME, SESSION, "mission_a") {
        Take::Unlocked { why } => assert!(!why.is_empty()),
        _ => panic!("not unlocked"),
    }
}

// case: two takers of one stale lock: exactly one wins
#[test]
fn two_takers_of_one_stale_lock_exactly_one_wins() {
    for _ in 0..20 {
        let r = root();
        let base = seams(&r.0);
        std::mem::forget(held(take(&other(&base, 300, App::Electron), RUNTIME, SESSION, "mission_dead")));
        let gate = Arc::new(Barrier::new(2));
        let taker = |pid: i64, app: App, mission: &'static str| {
            let (s, gate) = (dead(&other(&base, pid, app), 300), gate.clone());
            std::thread::spawn(move || {
                gate.wait();
                match take(&s, RUNTIME, SESSION, mission) {
                    Take::Held(h) => {
                        std::mem::forget(h);
                        true
                    }
                    _ => false,
                }
            })
        };
        let (a, b) = (taker(400, App::Electron, "mission_a"), taker(500, App::Native, "mission_b"));
        let won = [a.join().unwrap(), b.join().unwrap()];
        assert_eq!(won.iter().filter(|w| **w).count(), 1, "{won:?}");
        assert!([400, 500].contains(&on_disk(&base).pid));
        let tmp: Vec<_> = std::fs::read_dir(&r.0).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
        assert!(tmp.is_empty());
    }
}

// case: a stale lock another taker replaced between the look and the removal is left alone
#[test]
fn a_stale_lock_replaced_between_the_look_and_the_removal_is_left_alone() {
    let r = root();
    let base = seams(&r.0);
    std::mem::forget(held(take(&other(&base, 300, App::Electron), RUNTIME, SESSION, "mission_dead")));
    let p = path(&base);
    let raced = Arc::new(AtomicBool::new(false));
    // While this taker judges the dead holder's lock, the other app takes it over first and writes its own.
    let alive = {
        let (p, raced) = (p.clone(), raced.clone());
        Arc::new(move |pid: i64| {
            if pid == 300 && !raced.swap(true, Ordering::SeqCst) {
                std::fs::write(&p, theirs(500, "mission_other")).unwrap();
            }
            pid != 300
        }) as Arc<dyn Fn(i64) -> bool + Send + Sync>
    };
    let (holder, own) = refused(take(&Seams { pid: 400, alive, ..base.clone() }, RUNTIME, SESSION, "mission_mine"));
    assert!(!own);
    assert_eq!((holder.pid, holder.mission_id.as_str()), (500, "mission_other"));
    let now = on_disk(&base);
    assert_eq!((now.pid, now.mission_id.as_str()), (500, "mission_other"));
}

// case: a release only removes a lock that is still its own
#[test]
fn a_release_only_removes_a_lock_that_is_still_its_own() {
    let r = root();
    let base = seams(&r.0);
    let first = held(take(&other(&base, 300, App::Electron), RUNTIME, SESSION, "mission_a"));
    // Taken over by another app after it went stale; the old holder's late release must not remove the new lock.
    std::fs::write(path(&base), theirs(500, "mission_b")).unwrap();
    first.release();
    let now = on_disk(&base);
    assert_eq!((now.pid, now.mission_id.as_str()), (500, "mission_b"));
}

/// session-lock.fixture.json, Electron's own test vector (apps/desktop/src/main/session-lock.fixture.json on main),
/// copied byte for byte.
fn fixture() -> Value {
    serde_json::from_str(include_str!("session_lock.fixture.json")).unwrap()
}

// case: reads a lock the Rust app wrote (the shared fixture)
#[test]
fn reads_a_lock_the_rust_app_wrote_the_shared_fixture() {
    let f = fixture();
    assert_eq!(lock_name(f["runtime"].as_str().unwrap(), f["sessionId"].as_str().unwrap()), f["fileName"].as_str().unwrap());
    let body = parse(&f["body"].to_string()).expect("reads the fixture's body");
    let at = parse_time(&body.taken_at).unwrap();
    let r = root();
    assert!(!is_stale(Some(&body), &Seams { now: Arc::new(move || at), ..seams(&r.0) }));
}

/// The other half of the shared vector: what the Rust app writes is the fixture, byte for byte, so Electron's
/// `parse`/`isStale` (the case above, run in Electron's suite) read the Rust app's own file. Taken and beaten as the
/// fixture's holder, the lock file on disk is named and written exactly as the fixture says.
#[test]
fn the_rust_app_writes_the_shared_fixture_byte_for_byte() {
    let f = fixture();
    let b = &f["body"];
    let at = parse_time(b["takenAt"].as_str().unwrap()).unwrap();
    let r = root();
    let s = Seams {
        pid: b["pid"].as_i64().unwrap(),
        app: App::Native,
        now: Arc::new(move || at),
        ..seams(&r.0)
    };
    let h = held(take(&s, f["runtime"].as_str().unwrap(), f["sessionId"].as_str().unwrap(), b["missionId"].as_str().unwrap()));
    assert_eq!(h.path().file_name().unwrap().to_str().unwrap(), f["fileName"].as_str().unwrap());
    h.beat().unwrap();
    assert_eq!(std::fs::read_to_string(h.path()).unwrap(), b.to_string());
}

// case: names the app that holds it, in the words both apps show
#[test]
fn names_the_app_that_holds_it_in_the_words_both_apps_show() {
    assert_eq!(held_by(App::Native), "the Rust app is running this conversation right now.");
    assert_eq!(held_by(App::Electron), "Locust is running this conversation right now.");
}

// case: lives beside both apps' data folders, never inside either
#[test]
fn lives_beside_both_apps_data_folders_never_inside_either() {
    let teammate = Path::new("Users").join("x").join("Library").join("Application Support").join("@teammate");
    assert_eq!(default_lock_root(&teammate.join("desktop")), teammate.join("session-locks"));
    assert_eq!(default_lock_root(&teammate.join("desktop-native")), teammate.join("session-locks"));
}

/// The beat this app's turns get (codex-mission.ts:1108's interval): a lock at_start took is beaten once BEAT_MS have
/// passed on its clock, and not before; released, it is never beaten again.
#[test]
fn a_turns_lock_is_beaten_every_beat_ms_while_it_runs() {
    let r = root();
    let now = Arc::new(AtomicI64::new(T0));
    let s = clock(&Seams { app: App::Native, ..seams(&r.0) }, &now);
    let Start::Go { held: Some(h), notes } = at_start(&s, RUNTIME, Some(SESSION), false, "mission_a") else { panic!("not held") };
    assert!(notes.is_empty());
    now.store(T0 + BEAT_MS - 1, Ordering::SeqCst);
    hooks::beat_due();
    assert_eq!(on_disk(&s).beat_at, None);
    now.store(T0 + BEAT_MS, Ordering::SeqCst);
    hooks::beat_due();
    assert_eq!(on_disk(&s).beat_at.as_deref(), Some(iso(T0 + BEAT_MS).as_str()));
    h.release();
    assert!(!path(&s).exists());
}

#[test]
fn a_panicking_beat_does_not_kill_the_beater_loop_or_weaken_lost_locks() {
    use std::time::{Duration, Instant};

    let ra = root();
    let rb = root();
    let now_a = Arc::new(AtomicI64::new(T0));
    let now_b = Arc::new(AtomicI64::new(T0));
    let panicked = Arc::new(AtomicBool::new(false));
    let panicked_bg = panicked.clone();
    let sa = Seams {
        app: App::Native,
        before_beat_write: Some(Arc::new(move || {
            if !panicked_bg.swap(true, Ordering::SeqCst) {
                panic!("boom during lock beat");
            }
        })),
        ..clock(&seams(&ra.0), &now_a)
    };
    let sb = clock(&Seams { app: App::Native, ..seams(&rb.0) }, &now_b);

    let Start::Go { held: Some(ha), .. } = at_start(&sa, RUNTIME, Some("sess-panic-a"), false, "mission_a") else {
        panic!("lock a not held")
    };
    let Start::Go { held: Some(hb), .. } = at_start(&sb, RUNTIME, Some("sess-panic-b"), false, "mission_b") else {
        panic!("lock b not held")
    };

    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = stop.clone();
    let worker = std::thread::spawn(move || {
        beater::beat_loop(Duration::from_millis(10), move || stop_bg.load(Ordering::SeqCst));
    });

    now_a.store(T0 + BEAT_MS, Ordering::SeqCst);
    now_b.store(T0 + BEAT_MS, Ordering::SeqCst);

    let want = iso(T0 + BEAT_MS);
    let read_beat = |p: &Path| {
        std::fs::read_to_string(p)
            .ok()
            .as_deref()
            .and_then(parse)
            .and_then(|b| b.beat_at)
    };
    let deadline = Instant::now() + Duration::from_millis(800);
    while read_beat(ha.path()).as_deref() != Some(want.as_str())
        || read_beat(hb.path()).as_deref() != Some(want.as_str())
    {
        assert!(Instant::now() < deadline, "beater loop did not beat both locks after a panic");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(panicked.load(Ordering::SeqCst));

    // A lock overwritten by another holder is still detected as lost and never overwritten.
    let their = theirs(500, "mission_other");
    std::fs::write(hb.path(), &their).unwrap();
    now_b.store(T0 + 2 * BEAT_MS, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_millis(800);
    while !hb.lost() {
        assert!(Instant::now() < deadline, "overwritten lock was not marked lost");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(std::fs::read_to_string(hb.path()).unwrap(), their);

    stop.store(true, Ordering::SeqCst);
    worker.join().unwrap();
    ha.release();
}

/// Both passes used to find the lock due, and the second wrote over whatever stood there by then.
#[test]
fn two_passes_at_once_beat_a_due_lock_once() {
    let r = root();
    let now = Arc::new(AtomicI64::new(T0));
    let beats = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = beats.clone();
    let s = Seams {
        app: App::Native,
        before_beat_write: Some(Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(150));
        })),
        ..clock(&seams(&r.0), &now)
    };
    let Take::Held(h) = take(&s, RUNTIME, SESSION, "mission_a") else { panic!("not held") };
    now.store(T0 + BEAT_MS, Ordering::SeqCst);
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                start.wait();
                beater::beat_list(std::slice::from_ref(&h.inner));
            });
        }
    });
    assert_eq!(beats.load(Ordering::SeqCst), 1);
    assert_eq!(on_disk(&s).beat_at.as_deref(), Some(iso(T0 + BEAT_MS).as_str()));
}

#[test]
fn beat_due_keeps_beating_other_locks_in_the_same_pass_after_a_panic() {
    let ra = root();
    let rb = root();
    let now_a = Arc::new(AtomicI64::new(T0));
    let now_b = Arc::new(AtomicI64::new(T0));
    let test_thread = std::thread::current().id();
    let panicked = Arc::new(AtomicBool::new(false));
    let panicked_in = panicked.clone();
    let now_a_in = now_a.clone();
    let now_b_in = now_b.clone();

    // Only expose the advanced clock to this test thread so any concurrent beat_loop ignores these locks.
    let sa = Seams {
        app: App::Native,
        now: Arc::new(move || {
            if std::thread::current().id() == test_thread { now_a_in.load(Ordering::SeqCst) } else { T0 }
        }),
        before_beat_write: Some(Arc::new(move || {
            if !panicked_in.swap(true, Ordering::SeqCst) {
                panic!("boom during single beat_due pass");
            }
        })),
        ..seams(&ra.0)
    };
    let sb = Seams {
        app: App::Native,
        now: Arc::new(move || {
            if std::thread::current().id() == test_thread { now_b_in.load(Ordering::SeqCst) } else { T0 }
        }),
        ..seams(&rb.0)
    };

    let Start::Go { held: Some(ha), .. } = at_start(&sa, RUNTIME, Some("sess-direct-a"), false, "mission_a") else {
        panic!("lock a not held")
    };
    let Start::Go { held: Some(hb), .. } = at_start(&sb, RUNTIME, Some("sess-direct-b"), false, "mission_b") else {
        panic!("lock b not held")
    };

    now_a.store(T0 + BEAT_MS, Ordering::SeqCst);
    now_b.store(T0 + BEAT_MS, Ordering::SeqCst);

    let read_beat = |p: &Path| {
        std::fs::read_to_string(p)
            .ok()
            .as_deref()
            .and_then(parse)
            .and_then(|b| b.beat_at)
    };
    let want = iso(T0 + BEAT_MS);

    // One direct beat_due pass must catch lock a's panic and still beat lock b in the same call.
    beater::beat_due();
    assert!(panicked.load(Ordering::SeqCst), "lock a should have panicked on its first beat");
    assert_eq!(read_beat(ha.path()), None, "panicking lock a should not have written its beat yet");
    assert_eq!(
        read_beat(hb.path()).as_deref(),
        Some(want.as_str()),
        "lock b should still be beaten in the same beat_due pass after lock a panics"
    );

    // The next direct beat_due pass beats lock a cleanly once it stops panicking.
    beater::beat_due();
    assert_eq!(
        read_beat(ha.path()).as_deref(),
        Some(want.as_str()),
        "lock a should be beaten on the next beat_due pass"
    );

    ha.release();
    hb.release();
}

/// codex-mission.ts:3062: only a resumed session is locked; a first turn and a side question take none.
#[test]
fn a_first_turn_and_a_side_question_take_no_lock() {
    let r = root();
    let s = seams(&r.0);
    for (resume, side) in [(None, false), (Some(SESSION), true)] {
        let Start::Go { held, notes } = at_start(&s, RUNTIME, resume, side, "mission_a") else { panic!("refused") };
        assert!(held.is_none() && notes.is_empty());
    }
    assert!(std::fs::read_dir(&r.0).unwrap().next().is_none(), "nothing written");
}

/// codex-mission.ts:3067-3083: own -> the busy words its queue waits on; the other app -> its heldBy words; a dead
/// holder -> taken over with a note; an unusable folder -> runs unlocked with a note.
#[test]
fn at_start_answers_as_electrons_start_does() {
    let r = root();
    let s = Seams { app: App::Native, ..seams(&r.0) };
    std::fs::write(path(&s), theirs(500, "mission_b").replace("\"native\"", "\"electron\"")).unwrap();
    let Start::Refused(words) = at_start(&s, RUNTIME, Some(SESSION), false, "mission_a") else { panic!("not refused") };
    assert_eq!(words, held_by(App::Electron));
    std::fs::write(path(&s), theirs(100, "mission_b")).unwrap();
    let Start::Refused(words) = at_start(&s, RUNTIME, Some(SESSION), false, "mission_a") else { panic!("not refused") };
    assert_eq!(words, OWN_BUSY);
    std::fs::write(path(&s), theirs(300, "mission_gone")).unwrap();
    let Start::Go { held: Some(_h), notes } = at_start(&dead(&s, 300), RUNTIME, Some(SESSION), false, "mission_a") else { panic!("not taken") };
    assert_eq!(
        notes,
        vec![("host.session_lock.taken_over", "Took over the session lock left by the Rust app (mission_gone), whose run had ended.".to_owned())]
    );
    let blocker = r.0.join("file");
    std::fs::write(&blocker, "x").unwrap();
    let Start::Go { held: None, notes } = at_start(&Seams { root: blocker.join("x"), ..s }, RUNTIME, Some(SESSION), false, "m") else { panic!("not unlocked") };
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].0, "host.session_lock.unavailable");
    assert!(notes[0].1.starts_with("The session lock could not be used ("), "{}", notes[0].1);
    assert!(notes[0].1.ends_with("), so this turn ran without it."));
}


/// The engine's own turns (native.rs `send_from`), against Electron's a-session-is-resumed-by-one-locust-at-a-time.test.ts
/// on main: a follow-up resumes its runtime session only when no other Locust is running it. The fake app-server
/// (scripts/fixtures/m1-app-server.py) stands in for Codex; the conversation is Electron's, resuming `thread_fake`.
mod engine {
    use super::*;
    use crate::engine::Teammate;
    use crate::native::{self, hooks as engine_hooks};
    use crate::store::Store;
    use std::time::Duration;

    /// The Rust app's own turns, as this test's seams see them: pid 100, the clock at T0.
    const OWN: i64 = 100;
    /// The other app's process, holding the conversation's session.
    const OTHER: i64 = 60050;
    const THREAD: &str = "thread_fake";

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let p = root();
            let path = p.0.clone();
            std::mem::forget(p);
            std::fs::create_dir_all(path.join("electron/mission-ledger")).unwrap();
            std::fs::create_dir_all(path.join("work")).unwrap();
            Self(path)
        }
        fn store(&self) -> Store {
            Store::new(self.0.join("native"), self.0.join("electron")).unwrap()
        }
        /// session-locks beside the store's own folder, as the app's default puts it.
        fn locks(&self) -> PathBuf {
            default_lock_root(&self.0.join("native"))
        }
        fn lock(&self) -> PathBuf {
            self.locks().join(lock_name("codex", THREAD))
        }
        fn listed(&self) -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(self.locks())
                .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
                .unwrap_or_default();
            v.sort();
            v
        }
        /// The Electron conversation a follow-up continues: one finished Codex turn on `thread_fake`, ending on `said`.
        fn electron_turn(&self, id: &str, said: &str) {
            let ev = |seq: u32, kind: &str, payload: Value| {
                json!({"schemaVersion":27,"recordType":"mission.event","ledgerSequence":seq + 1,"occurredAt":"2026-11-01T00:00:01.000Z",
                    "event":{"id":format!("e{seq}"),"runId":"run_prior","missionId":id,"sequence":seq,"occurredAt":"2026-11-01T00:00:01.000Z","sourceAdapter":"codex","type":kind,"payload":payload}})
            };
            let lines = [
                json!({"schemaVersion":27,"recordType":"mission.created","ledgerSequence":1,"occurredAt":"2026-11-01T00:00:00.000Z","metadata":{"missionId":id,"prompt":"Earlier question","runtime":"codex","model":"synthetic-model","createdAt":"2026-11-01T00:00:00.000Z"}}),
                ev(1, "run.started", json!({"runtimeThreadId": THREAD})),
                ev(2, "message.delta", json!({"itemId": "m", "operation": "replace", "text": said, "final": true})),
                ev(3, "run.completed", json!({"runtimeThreadId": THREAD})),
            ];
            let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
            let path = self.0.join("electron/mission-ledger").join(format!("{id}.jsonl"));
            std::fs::write(&path, text).unwrap();
        }
        fn ledgers(&self) -> Vec<PathBuf> {
            let mut v: Vec<PathBuf> = std::fs::read_dir(self.store().ledger_dir().unwrap())
                .map(|d| d.flatten().map(|e| e.path()).collect())
                .unwrap_or_default();
            v.sort();
            v
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The engine over the temp store with the fake, and this test's lock seams over the store's lock folder.
    struct Using {
        _locks: hooks::Using,
        _engine: engine_hooks::Guard,
    }
    fn using(t: &Temp, scenario: &str, alive: impl Fn(i64) -> bool + Send + Sync + 'static, root: Option<PathBuf>) -> Using {
        let engine = engine_hooks::install(t.store(), fake(scenario));
        let s = Seams {
            root: root.unwrap_or_else(|| t.locks()),
            pid: OWN,
            app: App::Native,
            alive: Arc::new(alive),
            ..seams(&t.0)
        };
        Using { _locks: hooks::using(s), _engine: engine }
    }
    fn fake(scenario: &str) -> Option<(PathBuf, Vec<String>)> {
        Some((
            PathBuf::from("python3"),
            vec![concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m1-app-server.py").into(), scenario.into()],
        ))
    }
    fn codex(t: &Temp) -> Teammate {
        Teammate {
            id: "tm_codec".into(),
            name: "Codec".into(),
            role: "Code & Migrations".into(),
            runtime: Some("codex".into()),
            model: Some("synthetic-model".into()),
            account: None,
            busy: false,
            runs_in: "ask".into(),
            folder: Some(t.0.join("work").to_string_lossy().into()),
        }
    }
    /// What the fake answers a resumed turn for (m1-app-server.py `PROMPT`): any other prompt fails its turn.
    fn job(t: &Temp, conversation: &str, prompt: &str) -> native::Send {
        native::Send {
            teammate: codex(t),
            conversation: Some(conversation.into()),
            prompt: prompt.into(),
            model: Some("synthetic-model".into()),
            effort: None,
        }
    }
    fn wait(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + crate::load_waits::UNDER_LOAD;
        while !done() {
            assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn finished(id: &str) {
        wait("the turn to end", || !native::owns(id));
    }
    fn records(path: &Path) -> Vec<Value> {
        std::fs::read_to_string(path).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }
    /// The run's own event types: the host's notes after its end (observed edits, start timing) left out, as
    /// native/tests.rs `kinds` does.
    fn kinds(path: &Path) -> Vec<String> {
        records(path)
            .iter()
            .filter(|r| r["event"]["payload"]["toolKind"] != "observed_edit")
            .filter(|r| r["event"]["payload"]["code"] != "host.start-timing")
            .filter_map(|r| r["event"]["type"].as_str().map(str::to_owned))
            .collect()
    }
    fn lock_notes(path: &Path) -> Vec<(String, String)> {
        records(path)
            .iter()
            .map(|r| &r["event"])
            .filter(|e| e["type"] == "adapter.diagnostic" && e["payload"]["code"].as_str().is_some_and(|c| c.starts_with("host.session_lock")))
            .map(|e| (e["payload"]["code"].as_str().unwrap().to_owned(), e["payload"]["message"].as_str().unwrap().to_owned()))
            .collect()
    }
    /// A lock held by `app` at `pid`, as that app writes it.
    fn held_by_other(t: &Temp, pid: i64, app: App, mission: &str) -> String {
        let text = Body {
            runtime: "codex".into(),
            session_id: THREAD.into(),
            pid,
            app,
            mission_id: mission.into(),
            taken_at: iso(T0),
            beat_at: Some(iso(T0)),
        }
        .to_text();
        std::fs::create_dir_all(t.locks()).unwrap();
        std::fs::write(t.lock(), &text).unwrap();
        text
    }
    fn on_disk_lock(t: &Temp) -> Option<Body> {
        std::fs::read_to_string(t.lock()).ok().as_deref().and_then(parse)
    }

    // case: refuses a follow-up while the other app runs its session: nothing recorded, spawned or queued
    #[test]
    fn refuses_a_follow_up_while_the_other_app_runs_its_session() {
        let t = Temp::new();
        t.electron_turn("root_held", "Done.");
        let theirs = held_by_other(&t, OTHER, App::Electron, "mission_electron");
        let _u = using(&t, "resume", |_| true, None);
        let refused = native::send(job(&t, "root_held", "Restart it now (I restart from the Mac). Continue with that.")).unwrap_err();
        // The other app's words, never this app's busy words: the window's queue and the relay keep a message that is
        // refused as "already running", and a kept answer would go to the agent again after the other app acted on it.
        assert_eq!(refused, held_by(App::Electron));
        assert!(!refused.contains("already running") && !refused.contains("already active"));
        assert!(t.ledgers().is_empty(), "nothing recorded, so nothing spawned");
        assert!(!native::owns("root_held"));
        // Nothing waits to go later: neither the window's queue nor the apps' queue has a file.
        let store = t.store();
        assert!(!store.queued_messages_path().unwrap().exists());
        assert!(!store.root().join("app-queued-messages.json").exists());
        // The other app's lock is untouched.
        assert_eq!(t.listed(), [lock_name("codex", THREAD)]);
        assert_eq!(std::fs::read_to_string(t.lock()).unwrap(), theirs);
    }

    /// The same, held by this app's own other process: the busy words its queues keep a message on, nothing recorded.
    #[test]
    fn a_follow_up_its_own_app_holds_gets_the_busy_words_its_queue_waits_on() {
        let t = Temp::new();
        t.electron_turn("root_own", "Done.");
        let ours = held_by_other(&t, OWN, App::Native, "mission_native_other_window");
        let _u = using(&t, "resume", |_| true, None);
        let refused = native::send(job(&t, "root_own", "Synthetic follow-up")).unwrap_err();
        assert_eq!(refused, OWN_BUSY);
        assert!(refused.contains("already running"), "the window's composer and the relay keep it waiting");
        assert!(t.ledgers().is_empty());
        assert_eq!(std::fs::read_to_string(t.lock()).unwrap(), ours);
    }

    // case: takes the lock for its own run, and lets it go when the run ends
    #[test]
    fn takes_the_lock_for_its_own_run_and_lets_it_go_when_the_run_ends() {
        let t = Temp::new();
        t.electron_turn("root_mine", "Done.");
        let _u = using(&t, "resume", |_| true, None);
        engine_hooks::HOLD_WIND_DOWN.store(true, Ordering::SeqCst);
        crate::invariants::lock(&engine_hooks::AT_WIND_DOWN).clear();
        let let_go = Defer(|| engine_hooks::HOLD_WIND_DOWN.store(false, Ordering::SeqCst));
        native::send(job(&t, "root_mine", "Synthetic follow-up")).unwrap();
        wait("the run's end", || !crate::invariants::lock(&engine_hooks::AT_WIND_DOWN).is_empty());
        let mission = crate::invariants::lock(&engine_hooks::AT_WIND_DOWN)[0].clone();
        // Its whole run held it: the record is written, the turn still this window's.
        let held = on_disk_lock(&t).expect("held while the turn is this window's");
        assert_eq!((held.pid, held.app, held.mission_id.as_str()), (OWN, App::Native, mission.as_str()));
        assert_eq!(kinds(&t.ledgers()[0]).last().map(String::as_str), Some("run.completed"));
        // The other app, asking now, would be refused.
        let other = Seams { pid: OTHER, app: App::Electron, root: t.locks(), ..seams(&t.0) };
        let (holder, own) = refused(take(&other, "codex", THREAD, "mission_electron"));
        assert!(!own && holder.mission_id == mission);
        drop(let_go);
        finished("root_mine");
        wait("the lock to go", || t.listed().is_empty());
        assert!(lock_notes(&t.ledgers()[0]).is_empty(), "a lock taken free leaves no note");
    }

    // case: takes over a lock the other app left when it quit, and starts
    #[test]
    fn takes_over_a_lock_the_other_app_left_when_it_quit_and_starts() {
        let t = Temp::new();
        t.electron_turn("root_left", "Done.");
        held_by_other(&t, OTHER, App::Electron, "mission_electron_quit");
        let _u = using(&t, "resume", |pid| pid != OTHER, None);
        native::send(job(&t, "root_left", "Synthetic follow-up")).unwrap();
        finished("root_left");
        let child = &t.ledgers()[0];
        assert_eq!(kinds(child).last().map(String::as_str), Some("run.completed"));
        // The switch is in the turn's record (AGENTS.md), under a host code Runtime notices never show.
        assert_eq!(
            lock_notes(child),
            [("host.session_lock.taken_over".to_owned(), "Took over the session lock left by Locust (mission_electron_quit), whose run had ended.".to_owned())]
        );
        let note = records(child).into_iter().find(|r| r["event"]["payload"]["code"] == "host.session_lock.taken_over").unwrap();
        assert_eq!(note["event"]["payload"], note_payload("host.session_lock.taken_over", "Took over the session lock left by Locust (mission_electron_quit), whose run had ended."));
        let first_event = records(child).into_iter().find(|r| r["recordType"] == "mission.event").unwrap();
        assert_eq!(first_event["event"]["payload"]["code"], "host.session_lock.taken_over", "first in the turn's record");
        wait("the lock to go", || t.listed().is_empty());
    }

    /// The same for a pid the other app held that is now another program's (session-lock.ts `processIsLocust`).
    #[test]
    fn a_lock_whose_pid_is_now_another_program_is_taken_over() {
        let t = Temp::new();
        t.electron_turn("root_reused", "Done.");
        held_by_other(&t, OTHER, App::Electron, "mission_electron_reused");
        let engine = engine_hooks::install(t.store(), fake("resume"));
        let s = Seams { root: t.locks(), pid: OWN, app: App::Native, is_locust: Arc::new(|pid| pid != OTHER), ..seams(&t.0) };
        let locks = hooks::using(s);
        native::send(job(&t, "root_reused", "Synthetic follow-up")).unwrap();
        finished("root_reused");
        assert_eq!(lock_notes(&t.ledgers()[0]).iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["host.session_lock.taken_over"]);
        drop(locks);
        drop(engine);
    }

    // case: runs unlocked when the lock folder cannot be written, and records why
    #[test]
    fn runs_unlocked_when_the_lock_folder_cannot_be_written_and_records_why() {
        let t = Temp::new();
        t.electron_turn("root_unlocked", "Done.");
        let blocker = t.0.join("not-a-folder");
        std::fs::write(&blocker, "x").unwrap();
        let _u = using(&t, "resume", |_| true, Some(blocker.join("session-locks")));
        native::send(job(&t, "root_unlocked", "Synthetic follow-up")).unwrap();
        finished("root_unlocked");
        let child = &t.ledgers()[0];
        assert_eq!(kinds(child).last().map(String::as_str), Some("run.completed"));
        let notes = lock_notes(child);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].0, "host.session_lock.unavailable");
        assert!(notes[0].1.starts_with("The session lock could not be used (") && notes[0].1.ends_with("), so this turn ran without it."));
    }

    // case: lets the lock go when the start fails after taking it, so the next send is not refused
    #[test]
    fn lets_the_lock_go_when_the_start_fails_after_taking_it() {
        let t = Temp::new();
        t.electron_turn("root_unrecorded", "Done.");
        let _u = using(&t, "resume", |_| true, None);
        // The turn's record cannot be made: its folder is a file.
        let ledger_dir = t.store().ledger_dir().unwrap();
        std::fs::create_dir_all(ledger_dir.parent().unwrap()).unwrap();
        std::fs::write(&ledger_dir, "x").unwrap();
        let failed = native::send(job(&t, "root_unrecorded", "Synthetic follow-up")).unwrap_err();
        assert!(failed.contains("Locust"), "the record could not be made: {failed}");
        assert!(!native::owns("root_unrecorded"));
        assert!(t.listed().is_empty(), "let go: {:?}", t.listed());
        std::fs::remove_file(&ledger_dir).unwrap();
        native::send(job(&t, "root_unrecorded", "Synthetic follow-up")).unwrap();
        finished("root_unrecorded");
        assert_eq!(kinds(&t.ledgers()[0]).last().map(String::as_str), Some("run.completed"));
    }

    /// A run that fails lets its lock go, and the next send takes it (codex-mission.ts clearActive on every end).
    #[test]
    fn a_run_that_fails_lets_the_lock_go_and_the_next_send_takes_it() {
        let t = Temp::new();
        t.electron_turn("root_fails", "Done.");
        let _u = using(&t, "resume-refused", |_| true, None);
        native::send(job(&t, "root_fails", "Synthetic follow-up")).unwrap();
        finished("root_fails");
        assert_eq!(kinds(&t.ledgers()[0]).last().map(String::as_str), Some("run.failed"));
        wait("the lock to go", || t.listed().is_empty());
        // Codex said it has the conversation no more, so the next send starts a new one there.
        *crate::invariants::lock(&engine_hooks::STATE) = (Some(t.store()), fake("cold-earlier"));
        native::send(job(&t, "root_fails", "Synthetic follow-up")).unwrap();
        finished("root_fails");
        assert!(t.ledgers().iter().any(|p| kinds(p).last().map(String::as_str) == Some("run.completed")));
    }

    /// A run the person stops lets its lock go, and the next send takes it.
    #[test]
    fn a_run_that_is_stopped_lets_the_lock_go_and_the_next_send_takes_it() {
        let t = Temp::new();
        t.electron_turn("root_stopped", "Done.");
        let _u = using(&t, "resume-interrupt", |_| true, None);
        native::send(job(&t, "root_stopped", "Synthetic follow-up")).unwrap();
        wait("the turn to start", || t.ledgers().first().is_some_and(|p| kinds(p).iter().any(|k| k == "run.started")));
        assert!(on_disk_lock(&t).is_some_and(|b| b.app == App::Native), "held while it runs");
        // A second send in this process is refused as busy, and waits in the queue as any busy reply does.
        assert!(native::send(job(&t, "root_stopped", "Synthetic follow-up")).unwrap_err().contains("already running"));
        native::stop("root_stopped").unwrap();
        finished("root_stopped");
        assert_eq!(kinds(&t.ledgers()[0]).last().map(String::as_str), Some("run.cancelled"));
        wait("the lock to go", || t.listed().is_empty());
        *crate::invariants::lock(&engine_hooks::STATE) = (Some(t.store()), fake("resume"));
        native::send(job(&t, "root_stopped", "Synthetic follow-up")).unwrap();
        finished("root_stopped");
        assert!(t.ledgers().iter().any(|p| kinds(p).last().map(String::as_str) == Some("run.completed")));
    }

    const QUESTION: &str = "Batch 8 is done.\n\n<locust-ask>\nShould I restart it now?\n- Restart it now :: I restart from the Mac\n- Wait for the review :: restart once it is in\n</locust-ask>";

    /// A press on a question card counts as a send (door_tools.rs answer_question sends exactly what the card's press
    /// sends): held by the other app, it is refused with its words, nothing starts and nothing is queued for later.
    #[test]
    fn a_decision_press_is_a_send_refused_while_the_other_app_runs_the_session() {
        let t = Temp::new();
        t.electron_turn("root_asked", QUESTION);
        held_by_other(&t, OTHER, App::Electron, "mission_electron_answering");
        let _u = using(&t, "resume", |_| true, None);
        native::set_open_folder(&t.store(), &t.0.join("work")).unwrap();
        let tools = crate::door::tools_over_seeing(t.store());
        let pressed = tools.call("answer_question", &json!({"conversation_id": "root_asked", "choice": 1}));
        assert!(pressed.is_error, "{}", pressed.text);
        assert!(pressed.text.contains(held_by(App::Electron)), "{}", pressed.text);
        assert!(t.ledgers().is_empty());
        // An app's send_message is refused the same way, and nothing waits in the apps' queue.
        let sent = tools.call("send_message", &json!({"conversation_id": "root_asked", "message": "Restart it now."}));
        assert!(sent.is_error && sent.text.contains(held_by(App::Electron)), "{}", sent.text);
        assert!(crate::app_queue::AppQueue::at(t.store().root()).list().unwrap().is_empty());
        assert!(t.ledgers().is_empty());
    }

    /// An app's message waits for a turn's end, and the end sends it. The engine that saw the end may have gone before it
    /// did: the next one to open its door sends the message, once, where that turn completed.
    #[test]
    fn a_message_left_waiting_by_an_engine_that_went_away_is_sent_as_the_next_one_opens_its_door() {
        let t = Temp::new();
        t.electron_turn("root_left", "Done.");
        let _u = using(&t, "resume", |_| true, None);
        native::set_open_folder(&t.store(), &t.0.join("work")).unwrap();
        let queue = crate::app_queue::AppQueue::at(t.store().root());
        queue.add("root_left", "Synthetic follow-up", "msg_left", "2026-12-29T00:00:00.000Z").unwrap().1.then_some(()).unwrap();
        let door = crate::door::Door::for_store(t.store(), "fixture-locust");
        assert!(t.ledgers().is_empty(), "making a door sends nothing");
        // The turn before it is the person's own here, which the person lets apps see.
        door.set_conversations(true);
        door.load();
        wait("the waiting message's turn", || t.ledgers().first().is_some_and(|p| kinds(p).last().map(String::as_str) == Some("run.completed")));
        wait("the message to leave the queue", || queue.list().unwrap().is_empty());
        finished("root_left");
        // A window that joins later loads the same door again.
        door.load();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(t.ledgers().len(), 1);
        door.dispose();
    }

    /// The same press with the session free starts the turn and takes the lock.
    #[test]
    fn a_decision_press_with_the_session_free_takes_the_lock() {
        let t = Temp::new();
        t.electron_turn("root_free", QUESTION);
        let _u = using(&t, "resume", |_| true, None);
        engine_hooks::HOLD_WIND_DOWN.store(true, Ordering::SeqCst);
        crate::invariants::lock(&engine_hooks::AT_WIND_DOWN).clear();
        let let_go = Defer(|| engine_hooks::HOLD_WIND_DOWN.store(false, Ordering::SeqCst));
        native::set_open_folder(&t.store(), &t.0.join("work")).unwrap();
        let tools = crate::door::tools_over_seeing(t.store());
        let pressed = tools.call("answer_question", &json!({"conversation_id": "root_free", "choice": 1}));
        assert!(!pressed.is_error, "{}", pressed.text);
        wait("the run's end", || !crate::invariants::lock(&engine_hooks::AT_WIND_DOWN).is_empty());
        assert!(on_disk_lock(&t).is_some_and(|b| b.app == App::Native && b.pid == OWN));
        drop(let_go);
        finished("root_free");
        wait("the lock to go", || t.listed().is_empty());
    }

    /// Runs its closure when dropped, so a failed assertion still lets a held wind-down go.
    struct Defer<F: FnMut()>(F);
    impl<F: FnMut()> Drop for Defer<F> {
        fn drop(&mut self) {
            (self.0)();
        }
    }
}

/// The window tells a held refusal from any other by its words (App.tsx:6010 matches `SESSION_HELD`): both apps'
/// `held_by` lines, and nothing else, not even this app's own busy words.
#[test]
fn a_held_refusal_is_either_apps_held_by_words_and_nothing_else() {
    assert!(is_held_refusal(held_by(App::Native)));
    assert!(is_held_refusal(held_by(App::Electron)));
    assert!(!is_held_refusal(OWN_BUSY));
    assert!(!is_held_refusal("Not sent: the Rust app is running this conversation right now."));
    assert!(!is_held_refusal(""));
}

// Regression (CI run 47616862356, 6 Dec): both takers of one stale lock won, [true, true]. Reading the stale lock
// again and removing it were two steps, so a second taker could remove the first one's new lock. Eight takers at
// once make that window wide enough to hit every run when the takeover is missing.
#[test]
fn eight_takers_of_one_stale_lock_leave_exactly_one_holder_and_no_takeover_file() {
    for round in 0..100 {
        let r = root();
        let base = seams(&r.0);
        std::mem::forget(held(take(&other(&base, 300, App::Electron), RUNTIME, SESSION, "mission_dead")));
        let gate = Arc::new(Barrier::new(8));
        let takers: Vec<_> = (0..8)
            .map(|i| {
                let (s, gate) = (dead(&other(&base, 400 + i, App::Native), 300), gate.clone());
                std::thread::spawn(move || {
                    gate.wait();
                    match take(&s, RUNTIME, SESSION, "mission_many") {
                        Take::Held(h) => {
                            std::mem::forget(h);
                            true
                        }
                        _ => false,
                    }
                })
            })
            .collect();
        let won: Vec<bool> = takers.into_iter().map(|t| t.join().unwrap()).collect();
        assert_eq!(won.iter().filter(|w| **w).count(), 1, "round {round}: {won:?}");
        let left: Vec<_> = std::fs::read_dir(&r.0)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".takeover"))
            .collect();
        assert!(left.is_empty(), "round {round}: a takeover file was left behind");
    }
}

// A taker that died while it replaced a stale lock leaves its takeover file behind. Once that is old, the next taker
// clears it and takes the lock; a fresh one is waited for, and the lock is not taken past it.
#[test]
fn a_takeover_left_by_a_dead_taker_is_cleared_once_old_and_a_fresh_one_is_respected() {
    let r = root();
    let base = seams(&r.0);
    std::mem::forget(held(take(&other(&base, 300, App::Electron), RUNTIME, SESSION, "mission_dead")));
    let lock = base.root.join(lock_name(RUNTIME, SESSION));
    let takeover = std::path::PathBuf::from(format!("{}.takeover", lock.display()));
    let file = std::fs::File::create(&takeover).unwrap();
    // Fresh: another taker is replacing the lock right now, so this one does not take it.
    let taker = dead(&other(&base, 400, App::Native), 300);
    assert!(!matches!(take(&taker, RUNTIME, SESSION, "mission_a"), Take::Held(_)), "a fresh takeover is respected");
    // Old: its taker is gone.
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60)).unwrap();
    drop(file);
    match take(&taker, RUNTIME, SESSION, "mission_a") {
        Take::Held(h) => std::mem::forget(h),
        _ => panic!("an abandoned takeover kept the stale lock from being taken"),
    }
    assert_eq!(on_disk(&base).pid, 400);
    assert!(!takeover.exists());
}

// The same race made certain: each taker pauses between finding the stale lock unchanged and removing it, so without
// the takeover both get through that check and the second removes the first one's new lock.
#[test]
fn two_takers_paused_inside_the_stale_check_still_leave_exactly_one_winner() {
    let r = root();
    let base = seams(&r.0);
    std::mem::forget(held(take(&other(&base, 300, App::Electron), RUNTIME, SESSION, "mission_dead")));
    let gate = Arc::new(Barrier::new(2));
    // The first replaces the stale lock after 10 ms; the second, still holding its "unchanged" reading, would remove
    // that new lock at 60 ms.
    let taker = |pid: i64, mission: &'static str, pause_ms: u64| {
        let (s, gate) = (dead(&other(&base, pid, App::Native), 300), gate.clone());
        std::thread::spawn(move || {
            crate::session_lock::PAUSE_AFTER_STALE_CHECK.with(|p| p.set(Some(std::time::Duration::from_millis(pause_ms))));
            gate.wait();
            match take(&s, RUNTIME, SESSION, mission) {
                Take::Held(h) => {
                    std::mem::forget(h);
                    true
                }
                _ => false,
            }
        })
    };
    let (a, b) = (taker(400, "mission_a", 10), taker(500, "mission_b", 60));
    let won = [a.join().unwrap(), b.join().unwrap()];
    assert_eq!(won.iter().filter(|w| **w).count(), 1, "{won:?}");
}

#[test]
fn beater_sleeps_when_no_lock_is_held_and_wakes_on_first_lock_or_stop() {
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let held_list: Arc<Mutex<Vec<Weak<Inner>>>> = Arc::new(Mutex::new(Vec::new()));
    let wake = Arc::new(std::sync::Condvar::new());
    let stop = Arc::new(AtomicBool::new(false));
    let wakes = Arc::new(AtomicUsize::new(0));
    let (done_tx, done_rx) = mpsc::channel();

    let (held_bg, wake_bg, stop_bg, wakes_bg) = (held_list.clone(), wake.clone(), stop.clone(), wakes.clone());
    let worker = std::thread::spawn(move || {
        beater::beat_loop_on(
            &held_bg,
            &wake_bg,
            Duration::from_millis(10),
            move || stop_bg.load(Ordering::SeqCst),
            Some(&wakes_bg),
        );
        let _ = done_tx.send(());
    });

    // Empty lock list: must enter the wait and stay asleep across 250 ms without waking every 10 ms.
    assert!(done_rx.recv_timeout(Duration::from_millis(250)).is_err(), "beater must keep running until stopped");
    let idle_wakes = wakes.load(Ordering::Relaxed);
    assert!(idle_wakes >= 1, "beater must have entered its wait before checking wake-ups");
    assert!(
        idle_wakes <= 2,
        "session_lock beater woke {idle_wakes} times in 250 ms with no locks held"
    );

    // First lock added wakes the beater and gets beaten once due.
    let r = root();
    let now = Arc::new(AtomicI64::new(T0));
    let s = clock(&Seams { app: App::Native, ..seams(&r.0) }, &now);
    let Take::Held(lock_held) = take(&s, RUNTIME, "sess-wake-first", "mission_wake") else {
        panic!("lock not held")
    };
    now.store(T0 + BEAT_MS, Ordering::SeqCst);
    {
        crate::invariants::lock(&held_list).push(Arc::downgrade(&lock_held.inner));
        wake.notify_all();
    }
    let want = iso(T0 + BEAT_MS);
    let beat_deadline = Instant::now() + Duration::from_secs(2);
    while std::fs::read_to_string(lock_held.path())
        .ok()
        .as_deref()
        .and_then(parse)
        .and_then(|b| b.beat_at)
        .as_deref()
        != Some(want.as_str())
    {
        assert!(Instant::now() < beat_deadline, "woken beater did not beat the first lock");
        std::thread::sleep(Duration::from_millis(5));
    }

    // Release the lock and verify stop wakes the beater immediately.
    lock_held.release();
    {
        let _g = crate::invariants::lock(&held_list);
        stop.store(true, Ordering::SeqCst);
        wake.notify_all();
    }
    done_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("stop must end session_lock beater immediately");
    worker.join().unwrap();
}

/// The app's own beater sleeps once no lock is held. The next turn's lock must wake it: a lock never beaten looks
/// abandoned, and another Locust could then take a conversation that is still running.
#[test]
fn a_turn_that_starts_after_a_quiet_spell_has_its_lock_beaten() {
    use std::time::{Duration, Instant};
    let r = root();
    let now = Arc::new(AtomicI64::new(T0));
    let s = clock(&Seams { app: App::Native, ..seams(&r.0) }, &now);
    let start = |mission: &str| {
        let Start::Go { held: Some(h), .. } = at_start(&s, RUNTIME, Some(SESSION), false, mission) else { panic!("not held") };
        h
    };
    start("mission_a").release();
    // The beater looks once a second: by now it has seen that nothing is held.
    std::thread::sleep(Duration::from_millis(2500));
    let second = start("mission_b");
    now.store(T0 + BEAT_MS, Ordering::SeqCst);
    let want = iso(T0 + BEAT_MS);
    let until = Instant::now() + Duration::from_secs(30);
    while std::fs::read_to_string(second.path()).ok().as_deref().and_then(parse).and_then(|b| b.beat_at).as_deref() != Some(want.as_str()) {
        assert!(Instant::now() < until, "the second turn's lock was never beaten");
        std::thread::sleep(Duration::from_millis(20));
    }
    second.release();
}
