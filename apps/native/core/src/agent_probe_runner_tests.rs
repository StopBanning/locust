use super::*;

/// Wait for the test fixture to have reached exactly the production starting boundary.
#[cfg(unix)]
fn started(runner: &Runner, n: usize) {
    let until = Instant::now() + Duration::from_secs(5);
    while crate::invariants::lock(&runner.0).live.len() != n {
        assert!(Instant::now() < until, "{n} probes never entered the live set");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
fn tempfile() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("probe-child-{}-{}", std::process::id(), next_fixture()))
}

#[cfg(unix)]
fn next_fixture() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

// Electron runtime-adapters.test.ts:1721–1763.
// case: kills every probe still in flight when the app is leaving, tree first
#[cfg(unix)]
#[test]
fn quit_disposes_every_live_probe_and_its_child_tree() {
    let runner = Runner::default();
    let files = [tempfile(), tempfile(), tempfile()];
    // Keep the disappearing shim and its child in each probe's own process group.
    // The descendant writes a marker only if it survives the quit.
    std::thread::scope(|workers| {
        let active = files.iter().enumerate().map(|(i, path)| {
            let runner = &runner;
            // One shim exits after spawning. Its inherited pipe keeps the probe live.
            let script = if i == 2 {
                "(sleep 1; printf survived >> \"$1\") & printf ready > \"$1\""
            } else {
                "(sleep 1; printf survived >> \"$1\") & printf ready > \"$1\"; wait"
            };
            workers.spawn(move || runner.run(Command::new("/bin/sh").args(["-c", script, "probe"]).arg(path), Duration::from_secs(3)))
        }).collect::<Vec<_>>();
        started(&runner, 3);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !files.iter().all(|p| std::fs::read_to_string(p).is_ok_and(|s| s == "ready")) {
            assert!(Instant::now() < deadline, "the descendants were never actually launched");
            std::thread::sleep(Duration::from_millis(5));
        }
        // The third test shim may already have exited; its descendant still holds the probe pipe.
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(crate::invariants::lock(&runner.0).live.len(), 3, "probe remains owned until pipes close");
        runner.dispose();
        runner.dispose();
        assert!(crate::invariants::lock(&runner.0).live.is_empty());
        for worker in active {
            assert!(worker.join().unwrap().unwrap_err().to_string().contains("disposed"));
        }
    });
    std::thread::sleep(Duration::from_millis(1250));
    for file in files {
        let proof = std::fs::read_to_string(&file).unwrap();
        let _ = std::fs::remove_file(file);
        assert_eq!(proof, "ready", "a probe descendant outlived disposal");
    }
}

// Electron runtime-adapters.test.ts:1765–1793.
// case: spawns nothing once it has been disposed
#[cfg(unix)]
#[test]
fn a_disposed_runner_refuses_before_it_can_spawn() {
    let runner = Runner::default();
    runner.dispose();
    let path = tempfile();
    let error = runner.run(Command::new("/bin/sh").args(["-c", "printf spawned > \"$1\"", "probe"]).arg(&path), Duration::from_secs(1)).unwrap_err();
    let spawned = path.exists();
    let _ = std::fs::remove_file(path);
    assert!(error.to_string().contains("disposed"), "{error}");
    assert!(!spawned, "a refused probe must never spawn");
}

// Electron runtime-adapters.test.ts:1795–1812.
// case: does not reach a probe that already closed
#[cfg(unix)]
#[test]
fn normal_close_retires_the_probe_before_quit() {
    let runner = Runner::default();
    let answer = runner.run(Command::new("/bin/sh").args(["-c", "printf ready"]), Duration::from_secs(1)).unwrap();
    assert_eq!((answer.exit, answer.stdout.as_str()), (Some(0), "ready"));
    assert!(crate::invariants::lock(&runner.0).live.is_empty(), "a closed probe is retired before disposal");
    runner.dispose();
}

// Electron runtime-adapters.test.ts:1890–1906.
// case: on Windows, does not detach: a detached child there gets its own console
#[test]
fn windows_probe_creation_flags_create_no_new_console_or_detached_process() {
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    assert_eq!(windows_probe_flags(), CREATE_NO_WINDOW);
    assert_eq!(windows_probe_flags() & (DETACHED_PROCESS | CREATE_NEW_CONSOLE), 0);
}
