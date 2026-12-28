//! Keep running in the background and keep awake (`main/keep-running.ts`, `main/keep-awake.ts`).
//!
//! The decision is pure; the OS power blocker (`IOPMAssertion` / `caffeinate`) is behind `PowerBlocker`.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

pub const BACKGROUND_FILE: &str = "background.json";
pub const AWAKE_FILE: &str = "awake.json";
pub const KEEP_AWAKE_BEAT_MS: u64 = 5_000;

pub fn keep_running_from(value: &Value) -> bool {
    value.get("keepRunning").and_then(Value::as_bool) == Some(true)
}

pub fn read_keep_running(file: &Path) -> bool {
    let Ok(text) = fs::read_to_string(file) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    keep_running_from(&value)
}

pub fn write_keep_running(file: &Path, keep_running: bool) -> Result<(), String> {
    write_bool_json(file, "keepRunning", keep_running)
}

pub fn read_stay_awake(file: &Path) -> bool {
    let Ok(text) = fs::read_to_string(file) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    value.get("stayAwake").and_then(Value::as_bool) == Some(true)
}

pub fn write_stay_awake(file: &Path, stay_awake: bool) -> Result<(), String> {
    write_bool_json(file, "stayAwake", stay_awake)
}

fn write_bool_json(file: &Path, key: &str, on: bool) -> Result<(), String> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create dir: {e}"))?;
    }
    let tmp = file.with_extension("json.tmp");
    let body = format!("{}\n", json!({ key: on }));
    fs::write(&tmp, body).map_err(|e| format!("write tmp: {e}"))?;
    fs::rename(&tmp, file).map_err(|e| format!("rename: {e}"))?;
    Ok(())
}

pub trait PowerBlocker {
    fn start(&mut self) -> Result<u64, String>;
    fn stop(&mut self, id: u64);
}

/// Windows `SetThreadExecutionState` flags matching Electron `powerSaveBlocker.start('prevent-app-suspension')`:
/// keep the system awake and let the display sleep (`apps/desktop/src/main/index.ts:3209`, `keep-awake.ts:10`).
pub const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
pub const ES_CONTINUOUS: u32 = 0x8000_0000;
pub const PREVENT_APP_SUSPENSION_FLAGS: u32 = ES_CONTINUOUS | ES_SYSTEM_REQUIRED;

/// Runtime stub when no OS power assertion is implemented on this platform: never reports a hold as taken.
#[derive(Default)]
pub struct UnwiredPowerBlocker;

impl PowerBlocker for UnwiredPowerBlocker {
    fn start(&mut self) -> Result<u64, String> {
        Err("No OS power blocker is available on this platform.".into())
    }

    fn stop(&mut self, _id: u64) {}
}

type ApplyExecutionState = std::sync::Arc<dyn Fn(u32) -> u32 + Send + Sync>;

struct HeldThread {
    release: Option<std::sync::mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for HeldThread {
    fn drop(&mut self) {
        self.release.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Holds a per-thread execution state (`SetThreadExecutionState`) on one thread that lives as long as the hold does.
/// `SetThreadExecutionState` is scoped to the calling thread, so start and stop must run on that same thread.
pub struct ThreadExecutionBlocker {
    apply: ApplyExecutionState,
    next: u64,
    held: std::collections::HashMap<u64, HeldThread>,
}

impl ThreadExecutionBlocker {
    pub fn with_apply(apply: impl Fn(u32) -> u32 + Send + Sync + 'static) -> Self {
        Self {
            apply: std::sync::Arc::new(apply),
            next: 0,
            held: std::collections::HashMap::new(),
        }
    }

    #[cfg(windows)]
    pub fn windows() -> Self {
        Self::with_apply(windows_execution_state)
    }
}

impl PowerBlocker for ThreadExecutionBlocker {
    fn start(&mut self) -> Result<u64, String> {
        let (started_tx, started_rx) = std::sync::mpsc::channel::<Result<(), String>>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let apply = self.apply.clone();
        let handle = std::thread::Builder::new()
            .name("locust-keep-awake".into())
            .spawn(move || {
                // Non-zero return is the previous execution state; 0 means Windows refused the hold.
                if (apply)(PREVENT_APP_SUSPENSION_FLAGS) == 0 {
                    let _ = started_tx.send(Err("SetThreadExecutionState failed".into()));
                    return;
                }
                let _ = started_tx.send(Ok(()));
                let _ = release_rx.recv();
                let _ = (apply)(ES_CONTINUOUS);
            })
            .map_err(|e| e.to_string())?;
        match started_rx.recv() {
            Ok(Ok(())) => {
                self.next += 1;
                self.held.insert(
                    self.next,
                    HeldThread {
                        release: Some(release_tx),
                        thread: Some(handle),
                    },
                );
                Ok(self.next)
            }
            Ok(Err(why)) => {
                let _ = handle.join();
                Err(why)
            }
            Err(_) => {
                let _ = handle.join();
                Err("keep-awake thread stopped before taking a hold".into())
            }
        }
    }

    fn stop(&mut self, id: u64) {
        self.held.remove(&id);
    }
}

/// Pure rule for Windows `GetSystemPowerStatus`: AC online (`1`) only; battery (`0`), unknown (`255`), or API failure
/// never grant a standing hold (`apps/desktop/src/main/index.ts:3214-3220`).
pub fn windows_ac_power_from(ok: i32, ac_line_status: u8) -> bool {
    ok != 0 && ac_line_status == 1
}

#[cfg(windows)]
#[repr(C)]
struct SystemPowerStatus {
    ac_line_status: u8,
    battery_flag: u8,
    battery_life_percent: u8,
    system_status_flag: u8,
    battery_life_time: u32,
    battery_full_life_time: u32,
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetThreadExecutionState(es_flags: u32) -> u32;
    fn GetSystemPowerStatus(status: *mut SystemPowerStatus) -> i32;
}

#[cfg(windows)]
pub fn windows_execution_state(flags: u32) -> u32 {
    unsafe { SetThreadExecutionState(flags) }
}

#[cfg(windows)]
pub fn windows_plugged_in() -> bool {
    let mut status = SystemPowerStatus {
        ac_line_status: 255,
        battery_flag: 0,
        battery_life_percent: 255,
        system_status_flag: 0,
        battery_life_time: u32::MAX,
        battery_full_life_time: u32::MAX,
    };
    let ok = unsafe { GetSystemPowerStatus(&mut status) };
    windows_ac_power_from(ok, status.ac_line_status)
}

pub struct KeepAwake<B: PowerBlocker> {
    blocker: B,
    hold: Option<u64>,
    disposed: bool,
}

impl<B: PowerBlocker> KeepAwake<B> {
    pub fn new(blocker: B) -> Self {
        Self {
            blocker,
            hold: None,
            disposed: false,
        }
    }

    pub fn blocker(&self) -> &B {
        &self.blocker
    }

    pub fn holding(&self) -> bool {
        self.hold.is_some()
    }

    /// The host's power sample applies only to the opted-in standing reason.
    /// A live run holds on battery as well (Electron main/index.ts:3222).
    pub fn update_for_supply(&mut self, live_runs: usize, opted_in: bool, plugged_in: impl FnOnce() -> bool) {
        self.update(live_runs, opted_in && plugged_in());
    }

    pub fn update(&mut self, live_runs: usize, standing: bool) {
        if self.disposed {
            return;
        }
        let wanted = live_runs > 0 || standing;
        if wanted && self.hold.is_none() {
            self.hold = self.blocker.start().ok();
        } else if !wanted {
            self.release();
        }
    }

    pub fn dispose(&mut self) {
        self.disposed = true;
        self.release();
    }

    fn release(&mut self) {
        if let Some(id) = self.hold.take() {
            self.blocker.stop(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DropDir(std::path::PathBuf);
    impl Drop for DropDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp_file(name: &str) -> (DropDir, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "locust-awake-{}",
            crate::native::uuid_v4().unwrap_or_else(|_| "test".into())
        ));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(name);
        (DropDir(dir), file)
    }

    struct FakeBlocker {
        calls: Vec<String>,
        next: u64,
        fails_to_start: bool,
    }

    impl FakeBlocker {
        fn new(next: u64, fails_to_start: bool) -> Self {
            Self {
                calls: Vec::new(),
                next,
                fails_to_start,
            }
        }
    }

    impl PowerBlocker for FakeBlocker {
        fn start(&mut self) -> Result<u64, String> {
            self.calls.push("start".into());
            if self.fails_to_start {
                return Err("no".into());
            }
            let id = self.next;
            self.next += 1;
            Ok(id)
        }

        fn stop(&mut self, id: u64) {
            self.calls.push(format!("stop {id}"));
        }
    }

    #[test]
    fn holds_on_first_live_run_once_and_releases_when_none() {
        let mut awake = KeepAwake::new(FakeBlocker::new(7, false));
        awake.update(0, false);
        assert!(!awake.holding());
        awake.update(1, false);
        awake.update(3, false);
        awake.update(2, false);
        assert!(awake.holding());
        assert_eq!(awake.blocker().calls, vec!["start"]);

        awake.update(0, false);
        assert!(!awake.holding());
        assert_eq!(awake.blocker().calls, vec!["start", "stop 7"]);

        awake.update(1, false);
        assert_eq!(awake.blocker().calls, vec!["start", "stop 7", "start"]);
    }

    // apps/desktop/src/main/keep-awake.test.ts:44
    // case: lets go for good when the app quits, whatever is running
    #[test]
    fn dispose_releases_for_good() {
        let mut awake = KeepAwake::new(FakeBlocker::new(7, false));
        awake.update(2, false);
        awake.dispose();
        awake.update(2, false);
        assert!(!awake.holding());
        assert_eq!(awake.blocker().calls, vec!["start", "stop 7"]);
    }

    // apps/desktop/src/main/keep-awake.test.ts:54
    // case: a machine that will not be held is left as it is, and asked again on the next beat
    #[test]
    fn failure_to_start_leaves_unheld_and_retries_next_beat() {
        let mut awake = KeepAwake::new(FakeBlocker::new(7, true));
        awake.update(1, false);
        assert!(!awake.holding());
        awake.update(1, false);
        assert_eq!(awake.blocker().calls, vec!["start", "start"]);
    }

    // apps/desktop/src/main/a-plugged-in-computer-stays-awake-for-what-is-scheduled.test.ts:30
    // case: holds with nothing running while plugged in and asked to, and lets go on battery
    #[test]
    fn plugged_in_standing_holds_without_runs_and_releases_on_battery() {
        let mut awake = KeepAwake::new(FakeBlocker::new(1, false));
        awake.update_for_supply(0, false, || panic!("opted-out must not request a standing power hold"));
        assert!(!awake.holding());
        awake.update_for_supply(0, true, || true);
        assert!(awake.holding(), "plugged in, asked to, and no runs still holds");
        awake.update_for_supply(0, true, || false);
        assert!(!awake.holding());
        assert_eq!(awake.blocker().calls, vec!["start", "stop 1"]);
    }

    // apps/desktop/src/main/a-plugged-in-computer-stays-awake-for-what-is-scheduled.test.ts:41
    // case: a live run still holds on battery, and one hold covers both reasons
    #[test]
    fn live_run_and_standing_power_share_a_single_blocker() {
        let mut awake = KeepAwake::new(FakeBlocker::new(1, false));
        awake.update_for_supply(1, true, || false);
        assert!(awake.holding());
        awake.update_for_supply(1, true, || true);
        awake.update_for_supply(0, true, || true);
        assert!(awake.holding());
        assert_eq!(awake.blocker().calls, vec!["start"]);
        awake.update_for_supply(0, true, || false);
        assert!(!awake.holding());
        assert_eq!(awake.blocker().calls, vec!["start", "stop 1"]);
    }

    // apps/desktop/src/main/a-plugged-in-computer-stays-awake-for-what-is-scheduled.test.ts:53
    // case: is off until it is turned on, and remembers what was chosen
    #[test]
    fn stay_awake_file_defaults_false_and_persists() {
        let (_dir, file) = temp_file("awake.json");
        assert!(!read_stay_awake(&file));
        write_stay_awake(&file, true).unwrap();
        assert!(read_stay_awake(&file), "the real preference writer records stayAwake");
        assert_eq!(
            serde_json::from_str::<Value>(&fs::read_to_string(&file).unwrap()).unwrap(),
            json!({ "stayAwake": true })
        );
        write_stay_awake(&file, false).unwrap();
        assert!(!read_stay_awake(&file));
        fs::write(&file, r#"{"stayAwake":"yes"}"#).unwrap();
        assert!(!read_stay_awake(&file));
        fs::write(&file, "not json").unwrap();
        assert!(!read_stay_awake(&file));
    }

    #[test]
    fn keep_running_file_defaults_false_and_persists() {
        let (_dir2, bg) = temp_file("background.json");
        assert!(!read_keep_running(&bg));
        write_keep_running(&bg, true).unwrap();
        assert!(read_keep_running(&bg));
        write_keep_running(&bg, false).unwrap();
        assert!(!read_keep_running(&bg));
    }

    #[test]
    fn unwired_power_blocker_never_reports_an_untaken_hold() {
        let mut awake = KeepAwake::new(UnwiredPowerBlocker);
        awake.update(1, false);
        assert!(!awake.holding());
    }

    #[test]
    fn thread_execution_blocker_holds_and_releases_on_one_dedicated_thread() {
        use std::sync::{Arc, Mutex};
        use std::thread::ThreadId;

        let calls: Arc<Mutex<Vec<(ThreadId, u32)>>> = Arc::new(Mutex::new(Vec::new()));
        let seen = calls.clone();
        let blocker = ThreadExecutionBlocker::with_apply(move |flags| {
            seen.lock().unwrap().push((std::thread::current().id(), flags));
            ES_CONTINUOUS
        });
        let main_thread = std::thread::current().id();
        let mut awake = KeepAwake::new(blocker);

        awake.update(1, false);
        assert!(awake.holding());
        {
            let recorded = calls.lock().unwrap();
            assert_eq!(recorded.len(), 1);
            assert_ne!(recorded[0].0, main_thread);
            // prevent-app-suspension keeps the system awake and lets the display sleep (no ES_DISPLAY_REQUIRED = 0x2).
            assert_eq!(recorded[0].1, ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
            assert_eq!(recorded[0].1 & 0x2, 0);
        }

        awake.update(0, false);
        assert!(!awake.holding());
        let recorded = calls.lock().unwrap();
        assert_eq!(recorded.len(), 2);
        assert_eq!(recorded[0].0, recorded[1].0, "start and stop must run on the exact same thread");
        assert_eq!(recorded[1].1, ES_CONTINUOUS);
    }

    #[test]
    fn thread_execution_blocker_refuses_hold_when_windows_returns_zero() {
        let attempts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = attempts.clone();
        let blocker = ThreadExecutionBlocker::with_apply(move |_flags| {
            seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            0
        });
        let mut awake = KeepAwake::new(blocker);
        awake.update(1, false);
        assert!(!awake.holding(), "a failed SetThreadExecutionState must not report a hold as taken");
        awake.update(1, false);
        assert!(!awake.holding());
        assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn thread_execution_blocker_releases_on_drop() {
        use std::sync::{Arc, Mutex};
        let calls: Arc<Mutex<Vec<u32>>> = Arc::new(Mutex::new(Vec::new()));
        let seen = calls.clone();
        {
            let mut blocker = ThreadExecutionBlocker::with_apply(move |flags| {
                seen.lock().unwrap().push(flags);
                ES_CONTINUOUS
            });
            let _id = blocker.start().unwrap();
            assert_eq!(*calls.lock().unwrap(), vec![PREVENT_APP_SUSPENSION_FLAGS]);
        }
        assert_eq!(*calls.lock().unwrap(), vec![PREVENT_APP_SUSPENSION_FLAGS, ES_CONTINUOUS]);
    }

    #[test]
    fn windows_ac_power_requires_successful_online_status() {
        assert!(windows_ac_power_from(1, 1));
        assert!(!windows_ac_power_from(1, 0));
        assert!(!windows_ac_power_from(1, 255));
        assert!(!windows_ac_power_from(0, 1));
    }
}
