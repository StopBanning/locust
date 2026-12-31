use super::*;

fn short_child() -> OwnedChild {
    spawn(Command::new("sh").args(["-c","exit 0"]),Stdio::null(),Stdio::null()).unwrap()
}

// case: packages/runtime-adapters/src/process-runner.ts:968-988
#[test]
fn a_live_child_remains_watchable_when_a_nonblocking_reap_has_no_status() {
    let mut child=spawn(Command::new("sh").args(["-c","read -r _ || :"]),Stdio::piped(),Stdio::null()).unwrap();
    let control = Arc::new(Control::default());
    assert!(control.try_wait(&mut child).unwrap().is_none());
    // The callback records one force without sending any signal, even under mutation.
    let signals = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let calls = signals.clone();
    control.cancel_at(Instant::now());
    control.watch_with(child.id(), move |_| { calls.fetch_add(1, Ordering::Relaxed); }).join().unwrap();
    // Always clean up the fixture before asserting about the call.
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
    assert_eq!(signals.load(Ordering::Relaxed), 1, "a pending wait must not disarm the actual deadline");
    assert!(control.forced());
}

// case: packages/runtime-adapters/src/process-runner.ts:899-903,968-978
#[test]
fn no_foreground_stop_signal_is_sent_after_a_confirmed_reap() {
    let mut child = short_child();
    assert!(child.wait().unwrap().success());
    let control = Control::default();
    assert!(control.try_wait(&mut child).unwrap().is_some());
    let mut signals = 0;
    control.signal_if_live(child.id(), |_| signals += 1);
    assert_eq!(signals, 0, "an already reaped child cannot receive a foreground signal");
}

// case: packages/runtime-adapters/src/process-runner.ts:888-901,976-988
#[test]
fn closing_a_previously_reaped_child_does_not_signal_its_group() {
    let mut child = short_child();
    // std::process caches a wait result; close_and_reap must recognize it even without a prior poll.
    assert!(child.wait().unwrap().success());
    let control = Arc::new(Control::default());
    let mut signals = 0;
    control.close_and_reap_with(&mut child, |_| signals += 1);
    assert_eq!(signals, 0, "closing a reaped child must not signal its former group");
    assert!(crate::invariants::lock(&control.state).closed);
}

/// Asked to stop, a child is reaped only once it is seen to have ended. One that is no child of ours any more has to be
/// said to be so, or a stopped turn would wait for it for ever.
#[test]
fn a_stopped_child_reaped_by_somebody_else_is_not_waited_for() {
    let mut child = spawn(Command::new("sh").args(["-c", "read -r _ || :"]), Stdio::piped(), Stdio::null()).unwrap();
    let control = Control::default();
    control.cancel_at(Instant::now() + Duration::from_secs(600));
    assert!(control.try_wait(&mut child).unwrap().is_none(), "it still runs");
    drop(child.stdin.take());
    let mut status = 0;
    assert_eq!(unsafe { libc::waitpid(child.id() as i32, &mut status, 0) }, child.id() as i32);
    assert!(control.try_wait(&mut child).is_err());
    assert!(crate::invariants::lock(&control.state).closed);
}

/// A command in a process group of its own. Not `set -m`: without a terminal, Linux's sh leaves the job in the shell's group.
#[cfg(unix)]
const OF_ITS_OWN: &str = "perl -e 'setpgrp(0, 0); exec \"sleep\", \"60\"'";

/// A Stop as the drivers make it: the watchdog on, the grace time set, the polite signal, then the poll that reaps.
/// `job` is how the shell starts the command it leaves behind; the shell itself obeys the signal at once.
fn a_stop_leaves_nothing_of(job: &str) {
    use crate::load_waits::wait_for;
    let dir = std::env::temp_dir().join(format!("locust-stop-left-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("left.pid");
    let script = format!("trap 'exit 0' INT; {job} echo $! > \"$1.new\"; mv \"$1.new\" \"$1\"; i=0; while [ $i -lt 900 ]; do sleep 0.1; i=$((i+1)); done");
    let mut child = spawn(
        Command::new("/bin/sh").args(["-c", &script, "sh", file.to_str().unwrap()]),
        Stdio::null(),
        Stdio::null(),
    )
    .unwrap();
    let control = Arc::new(Control::default());
    control.watch(&child);
    let mut left = 0u32;
    wait_for("the command left running", || {
        left = std::fs::read_to_string(&file).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        left > 1
    });
    if job.contains("setpgrp") {
        wait_for("the job to be in a group of its own", || unsafe { libc::getpgid(left as i32) } == left as i32);
    }
    // A grace time no test run reaches: only the reap can end what is left.
    control.cancel_at(Instant::now() + Duration::from_secs(600));
    control.interrupt(&child);
    let mut ended = false;
    let until = Instant::now() + crate::load_waits::UNDER_LOAD;
    while !ended && Instant::now() < until {
        ended = control.try_wait(&mut child).unwrap().is_some();
        std::thread::sleep(Duration::from_millis(5));
    }
    let gone_by = Instant::now() + Duration::from_secs(5);
    while !started_at(&[left]).is_empty() && Instant::now() < gone_by {
        std::thread::sleep(Duration::from_millis(20));
    }
    let survived = !started_at(&[left]).is_empty();
    // Clean up before any assertion: neither process may outlive a failing test.
    if survived {
        unsafe {
            libc::kill(left as i32, libc::SIGKILL);
        }
    }
    control.close_and_reap(&mut child);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ended, "the shell did not end at the polite signal");
    assert!(!control.forced(), "the grace time ran out, so this proved nothing");
    assert!(!survived, "Stop left a command running: {job}");
}

#[test]
fn a_stop_ends_a_background_job_that_ignores_the_polite_signal() {
    a_stop_leaves_nothing_of("(trap '' INT; exec sleep 60) </dev/null >/dev/null 2>&1 &");
}

#[test]
fn a_stop_ends_a_background_job_in_a_group_of_its_own() {
    a_stop_leaves_nothing_of(&format!("(trap '' INT; exec {OF_ITS_OWN}) </dev/null >/dev/null 2>&1 &"));
}

/// A turn is dropped after a Stop, and the agent ends in the moment between the look at it and the reap.
#[cfg(unix)]
fn a_stopped_agent_that_ends_as_it_is_closed_leaves_nothing_of(job: &str) {
    // The agent ignores the polite signal, and so does what it started.
    let script = format!("trap '' INT; {job} echo $!; exec >&-; while :; do sleep 0.1; done");
    let mut child = spawn(
        Command::new("/bin/sh").args(["-c", &script]),
        Stdio::null(),
        Stdio::null(),
    )
    .unwrap();
    let mut said = String::new();
    child.stdout.take().unwrap().read_to_string(&mut said).unwrap();
    let left: u32 = said.trim().parse().unwrap();
    let control = Control::default();
    control.cancel_at(Instant::now() + Duration::from_secs(600));
    let pid = child.id();
    if job.contains("setpgrp") {
        crate::load_waits::wait_for("the job to be in a group of its own", || unsafe { libc::getpgid(left as i32) } == left as i32);
    }
    control.interrupt(&child);
    AFTER_THE_LOOK.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move || {
            unsafe { libc::kill(pid as i32, libc::SIGKILL) };
            crate::load_waits::wait_for("the agent to end", || ended_unreaped(pid));
        }));
    });
    control.close_and_reap(&mut child);
    let gone_by = Instant::now() + Duration::from_secs(5);
    while !started_at(&[left]).is_empty() && Instant::now() < gone_by {
        std::thread::sleep(Duration::from_millis(20));
    }
    let survived = !started_at(&[left]).is_empty();
    if survived {
        unsafe { libc::kill(left as i32, libc::SIGKILL) };
    }
    assert!(!survived, "what the stopped agent had started went on: {job}");
}

#[cfg(unix)]
#[test]
fn a_stopped_agent_that_ends_as_it_is_closed_leaves_nothing_running() {
    a_stopped_agent_that_ends_as_it_is_closed_leaves_nothing_of("sleep 60 </dev/null >/dev/null 2>&1 &");
}

#[cfg(unix)]
#[test]
fn a_stopped_agent_that_ends_as_it_is_closed_leaves_nothing_in_a_group_of_its_own() {
    a_stopped_agent_that_ends_as_it_is_closed_leaves_nothing_of(
        &format!("{OF_ITS_OWN} </dev/null >/dev/null 2>&1 &"),
    );
}

#[test]
fn an_agent_that_ends_by_itself_keeps_what_it_left_running() {
    // Nobody asked for a stop, so a server the agent was asked to start is not ended with it.
    let mut child = spawn(
        Command::new("/bin/sh").args(["-c", "sleep 60 </dev/null >/dev/null 2>&1 & echo $!"]),
        Stdio::null(),
        Stdio::null(),
    )
    .unwrap();
    let mut said = String::new();
    child.stdout.take().unwrap().read_to_string(&mut said).unwrap();
    let left: u32 = said.trim().parse().unwrap();
    let control = Control::default();
    crate::load_waits::wait_for("the shell to end", || control.try_wait(&mut child).unwrap().is_some());
    let kept = !started_at(&[left]).is_empty();
    unsafe {
        libc::kill(left as i32, libc::SIGKILL);
    }
    assert!(kept, "an ordinary end took the command it had started with it");
}

/// Linux refuses to start a program that a fork in another thread still holds open for writing. An agent that was just
/// written or updated starts once it is let go; the turn does not fail for it.
#[cfg(unix)]
#[test]
fn a_program_still_held_open_for_writing_starts_once_it_is_let_go() {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    let program = std::env::temp_dir().join(format!("locust-busy-agent-{}", crate::invariants::unique_nanos()));
    let mut held = std::fs::File::create(&program).unwrap();
    held.write_all(b"#!/bin/sh\necho started\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let let_go = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        drop(held);
    });
    let child = super::spawn(&mut std::process::Command::new(&program), std::process::Stdio::null(), std::process::Stdio::null());
    let_go.join().unwrap();
    let said = child.map(|child| child.wait_with_output().unwrap().stdout);
    let _ = std::fs::remove_file(&program);
    assert_eq!(said.unwrap(), b"started\n");
}
