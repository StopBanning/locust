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

