//! Electron's `main/a-bang-runs-in-the-conversations-folder.test.ts` (main 3dd0bca), the two cases on the host's own
//! seams: the organization's word on the terminal, asked before anything runs, and a stop that ends the whole tree.
use super::*;
#[cfg(unix)]
use std::sync::Mutex as StdMutex;

fn folder(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("locust-bang-{tag}-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

// case: does not run when the organization turns the terminal off
#[test]
fn does_not_run_when_the_organization_turns_the_terminal_off() {
    // :48-62. The policy file says {terminal: false}: refused in words that name the terminal, and nothing spawned.
    let dir = folder("policy");
    let policy = dir.join("policy.json");
    std::fs::write(&policy, r#"{"terminal": false}"#).unwrap();
    let marker = dir.join("ran");
    let refusal = || crate::terminal::check_policy_at(&policy.to_string_lossy());
    let refused = Running::start_in(&format!("touch {}", marker.display()), &dir, &refusal, process::release_terminal_tree)
        .err()
        .expect("refused");
    assert!(refused.contains("terminal"), "{refused}");
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(!marker.exists(), "nothing ran");
    // The same command runs once the organization allows the terminal.
    std::fs::write(&policy, r#"{"terminal": true}"#).unwrap();
    let mut r = Running::start_in(&format!("touch {}", marker.display()), &dir, &refusal, process::release_terminal_tree).unwrap();
    let until = Instant::now() + crate::load_waits::UNDER_LOAD;
    while r.poll().unwrap().is_none() {
        assert!(Instant::now() < until, "the allowed command did not finish");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(marker.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
static RELEASED: StdMutex<Vec<u32>> = StdMutex::new(Vec::new());
#[cfg(unix)]
static NOT_RELEASED: StdMutex<Vec<u32>> = StdMutex::new(Vec::new());

/// Says the tree was released and leaves it be, so only Running itself could end the shell.
#[cfg(unix)]
fn released(pid: u32) -> bool {
    RELEASED.lock().unwrap().push(pid);
    true
}
/// Could not release the tree: the shell is Running's to end.
#[cfg(unix)]
fn not_released(pid: u32) -> bool {
    NOT_RELEASED.lock().unwrap().push(pid);
    false
}

// case: stops everything the command started, and the shell itself only when that fails
// Probes child liveness with libc::kill(pid, 0) and runs Unix `sleep 30`.
#[cfg(unix)]
#[test]
fn stops_everything_the_command_started_and_the_shell_itself_only_when_that_fails() {
    // :91-121. `!npm run dev` kept its server after Stop when only the shell was killed (0.797).
    let dir = folder("stop");
    let allowed = || Ok(());
    for (release, ended) in [(released as fn(u32) -> bool, &RELEASED), (not_released, &NOT_RELEASED)] {
        let mut r = Running::start_in("sleep 30", &dir, &allowed, release).unwrap();
        let pid = r.child.id();
        r.stop();
        assert_eq!(*ended.lock().unwrap(), vec![pid], "the stop asks to release the command's tree, once");
        let releasing = std::ptr::fn_addr_eq(release, released as fn(u32) -> bool);
        if releasing {
            // Released: the shell is not killed on its own as well, so the command is still there to be read.
            let watch = Instant::now() + std::time::Duration::from_millis(300);
            while Instant::now() < watch {
                assert!(r.poll().unwrap().is_none(), "the shell was killed although the tree was released");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(alive(pid));
            process::release_terminal_tree(pid);
        }
        let until = Instant::now() + crate::load_waits::UNDER_LOAD;
        let result = loop {
            if let Some(result) = r.poll().unwrap() {
                break result;
            }
            assert!(Instant::now() < until, "the stopped command did not end (released: {releasing})");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert!(result.stopped);
        assert_eq!(result.exit, None);
    }

    // A child in a session of its own is outside the shell's group, so only its own signal can end it. Perl, because a Mac
    // has no `setsid` command.
    {
        let mut r = Running::start_in(
            r#"perl -MPOSIX -e 'POSIX::setsid(); exec "sh", "-c", "echo \$\$ > detached.pid; exec sleep 180"' & wait"#,
            &dir,
            &allowed,
            process::release_terminal_tree,
        ).unwrap();
        let until = Instant::now() + crate::load_waits::UNDER_LOAD;
        let detached = loop {
            if let Some(pid) = std::fs::read_to_string(dir.join("detached.pid"))
                .ok()
                .and_then(|text| text.trim().parse::<u32>().ok())
            {
                break pid;
            }
            assert!(Instant::now() < until, "the detached child never started");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let working = || {
            let said = std::process::Command::new("/bin/ps").args(["-o", "stat=", "-p", &detached.to_string()]).output().unwrap();
            String::from_utf8_lossy(&said.stdout).trim().chars().next().is_some_and(|state| state != 'Z' && state != 'X')
        };
        assert!(working(), "the detached child must be running before Stop");
        r.stop();
        let until = Instant::now() + crate::load_waits::UNDER_LOAD;
        while working() && Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let survived = working();
        if survived {
            unsafe { libc::kill(detached as i32, libc::SIGKILL); }
        }
        assert!(!survived, "Stop left the detached child running");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
