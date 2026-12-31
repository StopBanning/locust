use super::*;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const ROOT: &str = "LOCUST_WINDOW_RUN_TEST_ROOT";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "locust-window-run-{}",
            crate::native::uuid_v4().unwrap()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn store(&self) -> Store {
        store_at(&self.0)
    }

    fn peer(&self) -> Peer {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "window_run::tests::window_peer"])
            .env(ROOT, &self.0)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let peer = Peer(child);
        let ready = self.0.join("ready");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready.is_file() {
            assert!(
                Instant::now() < deadline,
                "child did not record its window run"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        peer
    }

    fn peer_record(&self) -> PathBuf {
        let receipts = self.store().root().join(DIRECTORY);
        let mut entries = fs::read_dir(receipts).unwrap();
        let path = entries.next().unwrap().unwrap().path();
        assert!(entries.next().is_none());
        path
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn store_at(root: &Path) -> Store {
    Store::with_codex(root.join("native"), root.join("electron"), Vec::new()).unwrap()
}

struct Peer(Child);

impl Drop for Peer {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}

#[test]
fn window_peer() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        return;
    };
    let run = WindowRun::start(&store_at(&root)).expect("child's window record");
    fs::write(root.join("ready"), []).unwrap();
    std::io::stdin().read_line(&mut String::new()).unwrap();
    run.close();
}

#[test]
fn ordinary_close_leaves_no_record() {
    let fixture = Fixture::new();
    let store = fixture.store();
    let run = WindowRun::start(&store).unwrap();
    assert!(run.path.is_file());
    run.close();
    assert_eq!(
        fs::read_dir(store.root().join(DIRECTORY)).unwrap().count(),
        0
    );
    assert!(!WindowRun::start(&store).unwrap().take_crashes());
}

#[test]
fn a_killed_child_is_noticed_once() {
    let fixture = Fixture::new();
    let mut peer = fixture.peer();
    let path = fixture.peer_record();
    peer.0.kill().unwrap();
    assert!(!peer.0.wait().unwrap().success());
    assert!(path.is_file());

    let store = fixture.store();
    let next = WindowRun::start(&store).unwrap();
    let other = WindowRun::start(&store).unwrap();
    let start = std::sync::Barrier::new(2);
    let (first_notice, second_notice) = std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            start.wait();
            next.take_crashes()
        });
        start.wait();
        let second = other.take_crashes();
        (first.join().unwrap(), second)
    });
    assert_ne!(
        first_notice, second_notice,
        "exactly one window claims the crash"
    );
    assert!(!path.exists());
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 2, "only the two windows' own records are left");
    assert!(!next.take_crashes());
    next.close();
    other.close();
    assert!(!WindowRun::start(&store).unwrap().take_crashes());
}

#[test]
fn a_record_from_before_a_restart_is_silent() {
    let fixture = Fixture::new();
    let mut peer = fixture.peer();
    let path = fixture.peer_record();
    peer.0.kill().unwrap();
    peer.0.wait().unwrap();
    let mut record: Record = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let different = if record.boot.starts_with('0') {
        "1"
    } else {
        "0"
    };
    record.boot.replace_range(..1, different);
    fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();

    assert!(!WindowRun::start(&fixture.store()).unwrap().take_crashes());
    assert!(!path.exists());
}

#[test]
fn a_reused_pid_does_not_keep_the_old_record_alive() {
    let fixture = Fixture::new();
    let peer = fixture.peer();
    let path = fixture.peer_record();
    let mut record: Record = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(record.pid, peer.0.id());
    assert!(matches!(
        process_identity::observe(record.pid),
        Observation::Live { .. }
    ));
    let other_birth = match UnixBirth::parse(&record.birth).unwrap() {
        UnixBirth::Linux { mark } => UnixBirth::Linux { mark: mark ^ 1 },
        UnixBirth::Mac { seconds, micros } => UnixBirth::Mac {
            seconds,
            micros: (micros + 1) % 1_000_000,
        },
    };
    record.birth = other_birth.suffix();
    fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();

    assert!(WindowRun::start(&fixture.store()).unwrap().take_crashes());
    assert!(!path.exists());
}

#[test]
fn a_second_live_window_keeps_its_record() {
    let fixture = Fixture::new();
    let peer = fixture.peer();
    let path = fixture.peer_record();
    let before = fs::read(&path).unwrap();

    let run = WindowRun::start(&fixture.store()).unwrap();
    assert_ne!(path, run.path);
    assert!(!run.take_crashes());
    run.close();
    assert_eq!(fs::read(&path).unwrap(), before);
    drop(peer);
    assert!(
        !path.exists(),
        "the other window removes its own record on close"
    );
}

#[test]
fn a_damaged_record_is_passed_over() {
    let fixture = Fixture::new();
    let store = fixture.store();
    let directory = store.root().join(DIRECTORY);
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("damaged.json"), b"{\"boot\":").unwrap();

    let run = WindowRun::start(&store).unwrap();
    assert!(run.path.is_file());
    assert!(!run.take_crashes());
}

#[test]
fn a_failed_write_yields_no_receipt_or_notice() {
    let fixture = Fixture::new();
    let store = fixture.store();
    fs::create_dir_all(store.root()).unwrap();
    fs::write(store.root().join(DIRECTORY), []).unwrap();
    assert!(WindowRun::start(&store).is_none());
}

/// Only a removed record is told: one another window took, or one that cannot be removed, would be told again and again.
#[test]
fn a_record_that_stays_is_not_announced() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new();
    let mut peer = fixture.peer();
    let path = fixture.peer_record();
    peer.0.kill().unwrap();
    peer.0.wait().unwrap();
    let store = fixture.store();
    let next = WindowRun::start(&store).unwrap();
    let folder = path.parent().unwrap();
    fs::set_permissions(folder, fs::Permissions::from_mode(0o500)).unwrap();
    let told = next.take_crashes();
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(!told && path.is_file());
    assert!(next.take_crashes(), "told once it can be removed");
}

/// Many windows at once on many crashes: each crash has one that tells it.
#[test]
fn each_crash_is_told_by_one_window() {
    let fixture = Fixture::new();
    let store = fixture.store();
    let run = WindowRun::start(&store).unwrap();
    for _ in 0..300 {
        let record = run.path.with_file_name("gone.json");
        fs::write(&record, "{}").unwrap();
        let start = std::sync::Barrier::new(3);
        let told: usize = std::thread::scope(|scope| {
            let windows: Vec<_> = (0..3)
                .map(|_| scope.spawn(|| { start.wait(); usize::from(run.claim(&record)) }))
                .collect();
            windows.into_iter().map(|window| window.join().unwrap()).sum()
        });
        assert_eq!(told, 1);
    }
    run.close();
}

#[test]
fn a_windows_own_receipt_is_left_until_close_even_if_its_boot_mark_is_old() {
    let fixture = Fixture::new();
    let store = fixture.store();
    let run = WindowRun::start(&store).unwrap();
    let mut record: Record = serde_json::from_slice(&fs::read(&run.path).unwrap()).unwrap();
    let different = if record.boot.starts_with('0') { "1" } else { "0" };
    record.boot.replace_range(..1, different);
    let bytes = serde_json::to_vec(&record).unwrap();
    fs::write(&run.path, &bytes).unwrap();

    assert!(!run.take_crashes());
    assert_eq!(
        fs::read(&run.path).ok().as_deref(),
        Some(bytes.as_slice()),
        "a window must not collect its own receipt before it closes"
    );
    run.close();
    assert!(!run.path.exists());
}
