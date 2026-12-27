use super::{LocalOwnerGate, LOCK};
use crate::store::Store;
use std::{
    fs, path::{Path, PathBuf}, process::{Child, Command}, sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const CHILD: &str = "engine_process::local_owner_tests::job250_owner_child";
const ROOT: &str = "LOCUST_JOB250_OWNER_TEST_ROOT";
const SIDE: &str = "LOCUST_JOB250_OWNER_TEST_SIDE";

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("locust-owner-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(path.join("native")).unwrap();
        fs::create_dir_all(path.join("electron")).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}
fn store(root: &Path) -> Store {
    Store::new(root.join("native"), root.join("electron")).unwrap()
}
fn wait(root: &Path, name: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    while !root.join(name).is_file() {
        assert!(Instant::now() < end, "fixture did not reach {name}");
        std::thread::sleep(Duration::from_millis(5));
    }
}
struct Worker(Child);
impl Worker {
    fn spawn(root: &Path, side: &str) -> Self {
        Self(Command::new(std::env::current_exe().unwrap()).args(["--exact", CHILD, "--nocapture"])
            .env(ROOT, root).env(SIDE, side).spawn().unwrap())
    }
}
impl Drop for Worker {
    fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); }
}

#[test]
fn job250_owner_child() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else { return };
    let gate = LocalOwnerGate::default();
    let store = store(&root);
    match std::env::var(SIDE).unwrap().as_str() {
        "hold" => {
            gate.claim(&store).unwrap();
            // A roster reload in this window must not refuse its own owner.
            gate.claim(&store).unwrap();
            fs::write(root.join("held"), []).unwrap();
            wait(&root, "release");
        }
        "try" => {
            assert_eq!(gate.claim(&store).unwrap_err(), "Another Locust engine is already running.");
            assert!(!root.join("second-admitted").exists());
            fs::write(root.join("refused"), []).unwrap();
        }
        side => panic!("unexpected fixture side: {side}"),
    }
}

#[test]
fn job250_windows_local_owners_contend_on_the_existing_engine_lock_and_release_on_death() {
    let root = Temp::new();
    let mut first = Worker::spawn(&root.0, "hold");
    wait(&root.0, "held");
    // The separate engine and profile restore use this exact file, not a
    // separate window lock. They may not acquire it while the window owns it.
    let other = fs::OpenOptions::new().read(true).write(true).open(root.0.join("native").join(LOCK)).unwrap();
    assert!(matches!(other.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
    drop(other);
    let mut second = Worker::spawn(&root.0, "try");
    wait(&root.0, "refused");
    assert!(second.0.wait().unwrap().success());
    // Killing the actual holder is not a timer or stale-PID heuristic.
    first.0.kill().unwrap();
    let _ = first.0.wait().unwrap();
    let gate = LocalOwnerGate::default();
    gate.claim(&store(&root.0)).unwrap();
    drop(gate);
    LocalOwnerGate::default().claim(&store(&root.0)).unwrap();
}

#[test]
fn job250_windows_local_owner_never_changes_profile_or_admits_on_an_unreadable_lock() {
    let root = Temp::new();
    let other = Temp::new();
    let gate = LocalOwnerGate::default();
    gate.claim(&store(&root.0)).unwrap();
    assert!(gate.claim(&store(&other.0)).is_err());
    assert!(!other.0.join("native").join(LOCK).exists());
    drop(gate);
    // An existing but unusable lock is not evidence that no engine exists.
    fs::create_dir(other.0.join("native").join(LOCK)).unwrap();
    let failed = LocalOwnerGate::default();
    assert!(failed.claim(&store(&other.0)).unwrap_err().starts_with("The engine's lock could not be opened:"));
    assert!(other.0.join("native").join(LOCK).is_dir());
    fs::remove_dir(other.0.join("native").join(LOCK)).unwrap();
    // The refusal did not leave a false owner in memory.
    failed.claim(&store(&other.0)).unwrap();
}
