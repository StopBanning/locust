//! Owns the actual discovery children, not its callers' short-lived sweep receipts.
use std::{
    collections::BTreeMap,
    io::{self, Read},
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

use super::Answer;

#[derive(Default)]
pub(super) struct Runner(Mutex<State>);

#[derive(Default)]
struct State {
    disposed: bool,
    live: BTreeMap<u32, Child>,
}

/// The Windows probe is neither detached nor given a fresh console (probe-runner.ts).
#[cfg(any(windows, test))]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(any(windows, test))]
fn windows_probe_flags() -> u32 {
    CREATE_NO_WINDOW
}

impl Runner {
    fn start(&self, command: &mut Command) -> io::Result<(u32, impl Read + Send + 'static, impl Read + Send + 'static)> {
        let mut state = crate::invariants::lock(&self.0);
        if state.disposed {
            return Err(io::Error::other("The runtime probe runner was disposed."));
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(windows_probe_flags());
        }
        let mut child = crate::runtime::process::spawn(command, Stdio::null(), Stdio::piped())?;
        let (pid, stdout, stderr) = (
            child.id(),
            child.stdout.take().expect("probe stdout is piped"),
            child.stderr.take().expect("probe stderr is piped"),
        );
        state.live.insert(pid, child);
        Ok((pid, stdout, stderr))
    }

    pub(super) fn run(&self, command: &mut Command, limit: Duration) -> io::Result<Answer> {
        let (pid, stdout, stderr) = self.start(command)?;
        let stdout = drain(stdout);
        let stderr = drain(stderr);
        let until = Instant::now() + limit;
        let exit = loop {
            {
                let mut state = crate::invariants::lock(&self.0);
                let child = state.live.get_mut(&pid).ok_or_else(|| io::Error::other("The runtime probe runner was disposed."))?;
                if let Some(exit) = child.try_wait()? {
                    state.live.remove(&pid);
                    break exit.code();
                }
                if Instant::now() >= until {
                    let mut child = state.live.remove(&pid).expect("probe is held until checkout");
                    end(&mut child);
                    return Ok(timed_out());
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        // A descendant may still hold the pipe after its shim closed. Do not wait past the probe budget or
        // target the now-reaped shim's PID. Captures are drained concurrently and bounded.
        let output = |receiver: std::sync::mpsc::Receiver<String>| receiver.recv_timeout(until.saturating_duration_since(Instant::now()));
        let (Ok(stdout), Ok(stderr)) = (output(stdout), output(stderr)) else { return Ok(timed_out()); };
        Ok(Answer { exit, stdout, stderr, timed_out: false })
    }

    pub(super) fn dispose(&self) {
        let mut state = crate::invariants::lock(&self.0);
        state.disposed = true;
        for (_, mut child) in std::mem::take(&mut state.live) {
            if child.try_wait().is_ok_and(|status| status.is_none()) {
                end(&mut child);
            }
        }
    }
}

fn timed_out() -> Answer {
    Answer { exit: None, stdout: String::new(), stderr: String::new(), timed_out: true }
}

fn drain(mut pipe: impl Read + Send + 'static) -> std::sync::mpsc::Receiver<String> {
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        const LIMIT: u64 = 256 * 1024;
        let mut bytes = Vec::new();
        let _ = pipe.by_ref().take(LIMIT).read_to_end(&mut bytes);
        let _ = io::copy(&mut pipe, &mut io::sink());
        let _ = send.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    recv
}

fn end(child: &mut Child) {
    // While we still own the child, end the descendants before taking away their parent.
    #[cfg(unix)]
    crate::runtime::process::end_terminal_tree(child.id());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill.exe").creation_flags(windows_probe_flags())
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    crate::runtime::process::kill_reap(child);
}

#[cfg(test)]
#[path = "agent_probe_runner_tests.rs"]
mod tests;
