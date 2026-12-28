//! Assertions for program data, never for filesystem, network, or runtime output.
/// A source regex built once for the whole process on first use, handed out as `&'static Regex` (speed-3 row 2).
///
/// Use it where a regex is searched often, on a frame or on every reply: [`regex`] hands out a clone, and a clone of a
/// `Regex` starts with an empty search cache, so each search through one rebuilt its lazy DFA from nothing (the thread
/// view did that for every reply on every rebuild of the window). One `Regex` shared keeps its cache warm across calls
/// and threads.
#[macro_export]
macro_rules! static_regex {
    ($pattern:expr $(,)?) => {{
        static BUILT: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect("valid source regex"));
        &*BUILT
    }};
}

thread_local! {
    static HANDED_OUT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times [`regex`] was asked for a pattern on this thread. Each asks a table, so a path searched on every
/// rebuild of a window takes none (its regexes are [`static_regex!`]s): tests read this before and after such a path.
pub fn regexes_handed_out() -> usize {
    HANDED_OUT.with(std::cell::Cell::get)
}

pub fn regex(pattern: &'static str) -> &'static regex::Regex {
    // Callers supply only source literals (or entries in literal arrays), exercised by tests.
    // A bad pattern is a programming error; no external input can make compilation fail.
    //
    // Built once for the whole program and kept: the patterns are the ones written in the source, so the table stops
    // growing. The one regex itself is handed out, never a clone. A clone shares the compiled program but starts with an
    // empty search cache, and filling those was most of what a search cost while a long conversation was drawn.
    static BUILT: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<&'static str, &'static regex::Regex>>> =
        std::sync::LazyLock::new(Default::default);
    thread_local! {
        // This thread's own copy of the table, so a pattern it has asked for before takes no lock.
        static KNOWN: std::cell::RefCell<std::collections::HashMap<&'static str, &'static regex::Regex>> = Default::default();
    }
    HANDED_OUT.with(|n| n.set(n.get() + 1));
    KNOWN.with(|known| {
        *known.borrow_mut().entry(pattern).or_insert_with(|| {
            *lock(&BUILT)
                .entry(pattern)
                .or_insert_with(|| Box::leak(Box::new(regex::Regex::new(pattern).expect("valid source regex"))))
        })
    })
}

#[cfg(test)]
mod regex_tests {
    #[test]
    fn a_pattern_is_built_once_and_matches_the_same_each_time() {
        let a = super::regex(r"(?i)\bquota (?:exceeded|exhausted)\b");
        let b = super::regex(r"(?i)\bquota (?:exceeded|exhausted)\b");
        assert!(a.is_match("Quota exhausted") && b.is_match("quota exceeded") && !b.is_match("quota resets"));
        // Two patterns never share an entry.
        assert!(!super::regex(r"^a$").is_match("b") && super::regex(r"^b$").is_match("b"));
    }

    #[test]
    fn every_caller_on_every_thread_is_handed_the_same_regex() {
        const P: &str = r"^one of a kind$";
        let here = super::regex(P);
        assert!(std::ptr::eq(here, super::regex(P)), "a second ask takes the first one's search cache with it");
        assert!(std::ptr::eq(here, std::thread::spawn(|| super::regex(P)).join().unwrap()));
    }

    #[test]
    fn building_once_is_much_faster_than_building_every_time() {
        // A typical pattern from the code (protocol_tags' tag line), 2,000 calls each way.
        const P: &str = r"(?i)</?(?:locust-share|locust-memory|locust-ask|locust-task|locust-file|locust-tidy|locust-instructions|locust-key|locust-next)\b[^<>]{0,400}>";
        let built = std::time::Instant::now();
        for _ in 0..2_000 {
            assert!(regex::Regex::new(P).unwrap().is_match("<locust-ask>"));
        }
        let built = built.elapsed();
        let cached = std::time::Instant::now();
        for _ in 0..2_000 {
            assert!(super::regex(P).is_match("<locust-ask>"));
        }
        let cached = cached.elapsed();
        eprintln!("2,000 calls: built every time {built:?}, built once {cached:?}");
        assert!(cached * 5 < built, "caching should be far faster: {built:?} vs {cached:?}");
    }
}
pub fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // These locks protect internal state. Poison requires an earlier panic during mutation;
    // continuing with that partially updated state would violate the owner's invariants.
    mutex
        .lock()
        .expect("internal state mutation must not panic")
}

/// Takes a serialization gate that holds no data. There is no guarded value to leave half changed,
/// so an earlier panic under the gate must not lock out later callers until a restart.
pub fn gate(mutex: &std::sync::Mutex<()>) -> std::sync::MutexGuard<'_, ()> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod gate_tests {
    #[test]
    fn gate_still_opens_after_a_panic_under_it() {
        let m = std::sync::Mutex::new(());
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _g = super::gate(&m);
                panic!("boom under gate");
            }))
            .is_err()
        );
        let _g = super::gate(&m);
    }
}

/// Nanoseconds since 1970 that never repeat within this process: the clock, or one past the last value handed out,
/// whichever is later. Names and ids built from the clock alone collided when two were made in the same tick: two
/// approval cards raised together got the same id, the second overwrote the first, and both turns failed with
/// "Approval channel closed" (found 11/11 by a Board test). Every clock-based id or temp name uses this.
pub fn unique_nanos() -> u128 {
    static LAST: std::sync::Mutex<u128> = std::sync::Mutex::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut last = lock(&LAST);
    *last = (*last + 1).max(now);
    *last
}

#[cfg(test)]
mod unique_tests {
    #[test]
    fn unique_nanos_never_repeat_even_across_threads() {
        let threads: Vec<_> = (0..8)
            .map(|_| std::thread::spawn(|| (0..2000).map(|_| super::unique_nanos()).collect::<Vec<_>>()))
            .collect();
        let mut all: Vec<u128> = threads.into_iter().flat_map(|t| t.join().expect("thread")).collect();
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n, "a value repeated");
    }
}

/// The longest path a Unix socket may have on macOS is 104 bytes (SUN_LEN), counting the terminator; Linux allows 108.
#[cfg(unix)]
const SOCKET_PATH_MAX: usize = 103;

/// A private (0700) folder for a local socket, with a path short enough to bind `<folder>/host`. An app opened from
/// Finder has a long TMPDIR (/var/folders/xx/…/T/), and a folder named with a whole UUID inside it made the socket
/// path 105 bytes: "path must be shorter than SUN_LEN", found live on 11/11 when a native OpenCode turn started. The
/// name is short and unique, and when TMPDIR is still too long the folder goes under /tmp instead.
#[cfg(unix)]
pub fn socket_dir(prefix: &str) -> std::io::Result<std::path::PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let name = format!("{prefix}-{}-{:x}", std::process::id(), unique_nanos() % 0xffff_ffff_ffff);
    let fits = |base: &std::path::Path| base.join(&name).join("host").as_os_str().len() <= SOCKET_PATH_MAX;
    let temp = std::env::temp_dir();
    let base = if fits(&temp) { temp } else { std::path::PathBuf::from("/tmp") };
    if !fits(&base) {
        return Err(std::io::Error::other("No folder is short enough for a local socket."));
    }
    let dir = base.join(name);
    std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

#[cfg(all(test, unix))]
mod socket_tests {
    #[test]
    fn a_socket_folder_is_short_enough_even_under_a_long_tmpdir() {
        let dir = super::socket_dir("lcb").expect("folder");
        assert!(dir.join("host").as_os_str().len() <= super::SOCKET_PATH_MAX);
        let listener = std::os::unix::net::UnixListener::bind(dir.join("host")).expect("binds");
        drop(listener);
        let _ = std::fs::remove_dir_all(&dir);
        // The macOS TMPDIR shape an app opened from Finder gets, padded: too long, so /tmp is used.
        let long = std::path::Path::new("/var/folders/fs/3vxqwxln38s78yklvph78d_40000gn/T/a-much-longer-tmp-folder-name");
        assert!(long.join("lcb-99999-ffffffffffff").join("host").as_os_str().len() > super::SOCKET_PATH_MAX);
    }
}
