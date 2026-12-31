use super::*;
use std::io::Write;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn folder(name: &str) -> Folder {
    let dir = std::env::temp_dir().join(format!("locust-other-app-starts-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Folder(dir)
}

// A store that moves (another profile, a test's own store) is read as it is: what the new folder already holds is not
// a conversation started while the window ran.
#[test]
fn a_folder_looked_at_for_the_first_time_announces_nothing_it_already_holds() {
    let one = folder("one");
    let two = folder("two");
    std::fs::write(one.0.join("mission_a.jsonl"), "{}\n").unwrap();
    std::fs::write(two.0.join("mission_b.jsonl"), "{}\n").unwrap();
    let mut seen = Seen::default();
    assert!(!seen.look(Some(one.0.clone())), "the first look only takes what is there");
    assert!(!seen.look(Some(two.0.clone())), "the store moved: its conversations are not new starts");
    assert!(!seen.look(Some(two.0.clone())), "nothing changed in it");
    std::fs::write(two.0.join("mission_c.jsonl"), "{}\n").unwrap();
    assert!(seen.look(Some(two.0.clone())), "a conversation written after the look is new");
    assert!(!seen.look(Some(two.0.clone())), "and announced once");
}

// A conversation's file can appear empty and get its first record later. Writing into a file that is already there
// does not change the folder's own time, so while a file is empty the folder is read again on every look.
#[test]
fn a_conversation_whose_file_was_empty_is_announced_once_its_record_lands() {
    let dir = folder("empty-then-written");
    std::fs::write(dir.0.join("mission_a.jsonl"), "{}\n").unwrap();
    let mut seen = Seen::default();
    assert!(!seen.look(Some(dir.0.clone())), "the first look only takes what is there");
    std::fs::write(dir.0.join("mission_b.jsonl"), "").unwrap();
    assert!(!seen.look(Some(dir.0.clone())), "an empty file is not yet a conversation");
    let folder_time = std::fs::metadata(&dir.0).unwrap().modified().unwrap();
    std::fs::OpenOptions::new().append(true).open(dir.0.join("mission_b.jsonl")).unwrap().write_all(b"{}\n").unwrap();
    assert_eq!(std::fs::metadata(&dir.0).unwrap().modified().unwrap(), folder_time, "the folder's time did not move");
    assert!(seen.look(Some(dir.0.clone())), "its first record makes it a new conversation");
    assert!(!seen.look(Some(dir.0.clone())), "and announced once");
}

// Electron appends each later record of a turn to the turn's own file (mission-store index.ts at 3f8b2e0b2, appendEvents),
// which leaves the folder's own time where it was: the file's own length and time say it changed.
#[test]
fn a_record_written_into_a_conversation_already_there_is_told_once() {
    let dir = folder("written-again");
    std::fs::write(dir.0.join("mission_a.jsonl"), "{}\n").unwrap();
    std::fs::write(dir.0.join("mission_b.jsonl"), "{}\n").unwrap();
    let mut seen = Seen::default();
    assert!(!seen.look(Some(dir.0.clone())), "the first look only takes what is there");
    assert!(!seen.look(Some(dir.0.clone())), "nothing changed");
    let folder_time = std::fs::metadata(&dir.0).unwrap().modified().unwrap();
    std::fs::OpenOptions::new().append(true).open(dir.0.join("mission_a.jsonl")).unwrap().write_all(b"{}\n").unwrap();
    assert_eq!(std::fs::metadata(&dir.0).unwrap().modified().unwrap(), folder_time, "the folder's time did not move");
    assert!(seen.look(Some(dir.0.clone())), "a record written into a conversation already there is told");
    assert!(!seen.look(Some(dir.0.clone())), "and told once");
}

#[test]
fn the_watcher_loop_keeps_announcing_later_starts_after_a_panicking_wake() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Instant;

    let dir = folder("panic-loop");
    let mut seen = Seen::default();
    seen.look(Some(dir.0.clone()));

    let panicked = Arc::new(AtomicBool::new(false));
    let notified = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));

    let path = dir.0.clone();
    let panicked_bg = panicked.clone();
    let notified_bg = notified.clone();
    let stop_bg = stop.clone();
    let worker = std::thread::spawn(move || {
        watch_loop(
            seen,
            Duration::from_millis(10),
            move || Some(path.clone()),
            move || {
                if !panicked_bg.swap(true, Ordering::SeqCst) {
                    panic!("boom in wake");
                }
                notified_bg.fetch_add(1, Ordering::SeqCst);
            },
            move || stop_bg.load(Ordering::SeqCst),
        );
    });

    std::fs::write(dir.0.join("mission_1.jsonl"), "{}\n").unwrap();
    let deadline = Instant::now() + Duration::from_millis(800);
    while !panicked.load(Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(panicked.load(Ordering::SeqCst), "first change should have triggered the panic");
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(notified.load(Ordering::SeqCst), 0, "first change must not be replayed");

    std::fs::write(dir.0.join("mission_2.jsonl"), "{}\n").unwrap();
    let deadline = Instant::now() + Duration::from_millis(800);
    while notified.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    stop.store(true, Ordering::SeqCst);
    worker.join().unwrap();
    assert_eq!(notified.load(Ordering::SeqCst), 1, "later conversation start should still be announced");
}

#[test]
fn a_folder_that_stays_quiet_is_looked_at_less_often_until_it_changes() {
    assert_eq!(pace(EVERY, 0), EVERY);
    assert_eq!(pace(EVERY, QUIET_LOOKS - 1), EVERY);
    assert_eq!(pace(EVERY, QUIET_LOOKS), Duration::from_secs(2), "still far inside Electron's own 10 s");
    // Quiet long enough to slow down, then a new conversation: it is found, and the next looks are quick again.
    let dir = std::env::temp_dir().join(format!("locust-quiet-look-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut seen = Seen::default();
    seen.look(Some(dir.clone()));
    let looks = std::cell::Cell::new(0u32);
    let found_at = std::cell::Cell::new(None);
    watch_loop(seen, Duration::from_millis(1), || {
        looks.set(looks.get() + 1);
        if looks.get() == QUIET_LOOKS + 5 { std::fs::write(dir.join("new.jsonl"), "{}\n").unwrap(); }
        Some(dir.clone())
    }, || found_at.set(Some(looks.get())), || found_at.get().is_some());
    assert_eq!(found_at.get(), Some(QUIET_LOOKS + 5));
    std::fs::remove_dir_all(dir).unwrap();

    // Verify watch_loop actually slows down after QUIET_LOOKS and speeds back up once a change lands.
    let dir2 = std::env::temp_dir().join(format!("locust-quiet-pace-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir_all(&dir2).unwrap();
    let mut seen2 = Seen::default();
    seen2.look(Some(dir2.clone()));
    let looks2 = std::cell::Cell::new(0u32);
    let t_slow_start = std::cell::Cell::new(None);
    let t_slow_end = std::cell::Cell::new(None);
    // The shortest pause after the change: a busy computer makes pauses longer, never shorter.
    let (last_look, fastest) = (std::cell::Cell::new(None::<std::time::Instant>), std::cell::Cell::new(Duration::MAX));
    watch_loop(seen2, Duration::from_millis(4), || {
        let n = looks2.get() + 1;
        looks2.set(n);
        if n == QUIET_LOOKS {
            t_slow_start.set(Some(std::time::Instant::now()));
        } else if n == QUIET_LOOKS + 10 {
            t_slow_end.set(Some(std::time::Instant::now()));
            std::fs::write(dir2.join("new.jsonl"), "{}\n").unwrap();
        }
        let now = std::time::Instant::now();
        if n > QUIET_LOOKS + 11 && let Some(last) = last_look.get() {
            fastest.set(fastest.get().min(now.duration_since(last)));
        }
        last_look.set(Some(now));
        Some(dir2.clone())
    }, || {}, || looks2.get() >= QUIET_LOOKS + 20);
    let slow_span = t_slow_end.get().unwrap().duration_since(t_slow_start.get().unwrap());
    assert!(slow_span >= Duration::from_millis(100), "expected quiet backoff (>=100ms), got {slow_span:?}");
    assert!(fastest.get() < Duration::from_millis(16), "expected speedup after change: the shortest pause was {:?}", fastest.get());
    std::fs::remove_dir_all(dir2).unwrap();
}
