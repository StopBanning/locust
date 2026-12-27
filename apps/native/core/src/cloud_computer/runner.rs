//! Explicit local transport; never constructed by the window until cloud launch is enabled.
use super::{
    CommandAnswer, GhRequest, GitRequest, MAX_BUNDLE_BYTES, SignInEvent, SignInIo,
    needs_codespace_permission,
};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    os::{fd::AsRawFd, unix::process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, ChildStderr, ChildStdout, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const TICK: Duration = Duration::from_millis(5);
const GIT_TIMEOUT: Duration = Duration::from_secs(120);
const GH_LIMIT: usize = 16 * 1024 * 1024;
const TAIL: usize = 4_000;
const MAX_STREAM: usize = 1024 * 1024;

fn nonblocking(pipe: &impl AsRawFd) -> io::Result<()> {
    let fd = pipe.as_raw_fd();
    // SAFETY: these file descriptors are owned by this process and remain open for both calls.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags == -1 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

struct Running {
    child: Option<Child>,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
}

impl Running {
    fn spawn(command: &mut Command) -> io::Result<Self> {
        let mut child = command
            .process_group(0)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let running = Self {
            child: Some(child),
            stdout,
            stderr,
        };
        nonblocking(running.stdout.as_ref().unwrap())?;
        nonblocking(running.stderr.as_ref().unwrap())?;
        Ok(running)
    }
    fn status(&mut self) -> io::Result<Option<i32>> {
        let Some(child) = self.child.as_ref() else {
            return Ok(Some(1));
        };
        // SAFETY: siginfo is a C output struct. WNOWAIT leaves the leader
        // waitable, so its pid cannot be reused before we signal its group.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let result = unsafe {
            libc::waitid(
                libc::P_PID,
                child.id() as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        if result < 0 {
            let err = io::Error::last_os_error();
            return if err.kind() == io::ErrorKind::Interrupted {
                Ok(None)
            } else {
                Err(err)
            };
        }
        if unsafe { info.si_pid() } == 0 {
            return Ok(None);
        }
        let mut child = self.child.take().unwrap();
        kill_group(&mut child);
        Ok(Some(child.wait()?.code().unwrap_or(1)))
    }
}

fn kill_group(child: &mut Child) {
    // SAFETY: spawn created a private process group; its leader has not been reaped.
    unsafe {
        libc::killpg(child.id() as libc::pid_t, libc::SIGKILL);
    }
    let _ = child.kill();
}
impl Drop for Running {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            kill_group(&mut child);
            let _ = child.wait();
        }
    }
}

fn chunk(stream: &mut Option<impl Read>) -> io::Result<Vec<u8>> {
    let Some(pipe) = stream.as_mut() else {
        return Ok(Vec::new());
    };
    let mut buffer = [0; 8192];
    match pipe.read(&mut buffer) {
        Ok(0) => {
            *stream = None;
            Ok(Vec::new())
        }
        Ok(n) => Ok(buffer[..n].to_vec()),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(Vec::new())
        }
        Err(e) => Err(e),
    }
}

fn stderr_tail(tail: &mut Vec<u8>, bytes: &[u8]) {
    tail.extend_from_slice(bytes);
    if tail.len() > TAIL {
        tail.drain(..tail.len() - TAIL);
    }
}

fn once(command: &mut Command, mut input: &[u8], timeout: Duration, limit: usize) -> CommandAnswer {
    let started = Instant::now();
    let mut answer = CommandAnswer {
        code: 127,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let Ok(mut running) = Running::spawn(command) else {
        return answer;
    };
    let mut stdin = running.child.as_mut().and_then(|child| child.stdin.take());
    if let Some(pipe) = &stdin
        && nonblocking(pipe).is_err()
    {
        return answer;
    }
    answer.code = loop {
        if started.elapsed() >= timeout {
            break 124;
        }
        let (Ok(out), Ok(err)) = (chunk(&mut running.stdout), chunk(&mut running.stderr)) else {
            break 1;
        };
        if answer.stdout.len() + out.len() > limit {
            // Never let an apparently valid prefix stand in for a complete answer.
            answer.stdout.clear();
            answer.stderr.clear();
            break 125;
        }
        let progress = !(out.is_empty() && err.is_empty());
        answer.stdout.extend_from_slice(&out);
        stderr_tail(&mut answer.stderr, &err);
        if input.is_empty() {
            stdin = None;
        } else if let Some(pipe) = &mut stdin {
            match pipe.write(input) {
                Ok(n) => input = &input[n..],
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    ()
                }
                Err(_) => {
                    stdin = None;
                }
            }
        }
        // Wait for pipe EOF before reaping: on timeout we still own the group, even
        // if a descendant inherited the pipe and its parent has already exited.
        if running.stdout.is_none() && running.stderr.is_none() {
            match running.status() {
                Ok(Some(0)) if !input.is_empty() => break 1,
                Ok(Some(code)) => break code,
                Ok(None) => (),
                Err(_) => break 1,
            }
        }
        if !progress {
            thread::sleep(TICK.min(timeout.saturating_sub(started.elapsed())));
        }
    };
    answer
}

pub(super) fn gh_command(executable: &Path, args: &[String]) -> Command {
    let mut command = Command::new(executable);
    command.args(args).envs([
        // Keep codespace commands on the same host as the scoped receipt
        // account/name verification; do not inherit GH_HOST from another GH CLI use.
        ("GH_HOST", "github.com"),
        ("GH_PROMPT_DISABLED", "1"),
        ("GH_NO_UPDATE_NOTIFIER", "1"),
        ("NO_COLOR", "1"),
    ]);
    command
}

/// Electron cloud-computer.ts:528–550. The executable must be supplied explicitly.
pub fn run_gh(executable: &Path, req: GhRequest<'_>) -> CommandAnswer {
    once(
        gh_command(executable, req.args).stdin(Stdio::piped()),
        req.input.unwrap_or_default(),
        req.timeout,
        GH_LIMIT,
    )
}

/// Electron cloud-computer.ts:555–567. Keep byte output for git bundles.
pub fn run_git(executable: &Path, req: GitRequest<'_>) -> CommandAnswer {
    let folder=match crate::child_paths::ordinary(req.folder){
        Ok(path)=>path,Err(error)=>return CommandAnswer{code:-1,stdout:vec![],stderr:error.to_string().into_bytes()},
    };
    let env=match req.env.iter().map(|(key,path)|crate::child_paths::ordinary(path).map(|p|(*key,p))).collect::<io::Result<Vec<_>>>(){
        Ok(env)=>env,Err(error)=>return CommandAnswer{code:-1,stdout:vec![],stderr:error.to_string().into_bytes()},
    };
    let mut command = Command::new(executable);
    command
        .args(req.args)
        .current_dir(folder)
        .stdin(Stdio::null())
        .envs(env)
        .env("GIT_TERMINAL_PROMPT", "0");
    once(&mut command, &[], GIT_TIMEOUT, MAX_BUNDLE_BYTES + 1)
}
/// Long-running gh bridge (Electron cloud-computer.ts:503–524). No app
/// constructs it yet. Unlike LocalSignIn, this accepts protocol input.
pub fn start_gh(executable: &Path, argv: &[String], lifetime: Duration) -> io::Result<GhProcess> {
    let mut running = Running::spawn(gh_command(executable, argv).stdin(Stdio::piped()))
        .map_err(|err| err.kind())?;
    let stdin = running
        .child
        .as_mut()
        .and_then(|child| child.stdin.take())
        .unwrap();
    nonblocking(&stdin).map_err(|err| err.kind())?;
    Ok(GhProcess {
        running: Some(running),
        stdin: Some(stdin),
        started: Instant::now(),
        lifetime,
        tail: Vec::new(),
        exit: None,
    })
}

/// Output remains bytes, with no credentials or stderr in process-exit events.
pub enum GhEvent {
    Output(Vec<u8>),
    Pending,
    Exited(i32),
}

pub struct GhProcess {
    running: Option<Running>,
    stdin: Option<std::process::ChildStdin>,
    started: Instant,
    lifetime: Duration,
    tail: Vec<u8>,
    exit: Option<i32>,
}
impl GhProcess {
    /// Attempt at most one 8 KiB protocol write. The caller retries the
    /// unwritten bytes after polling output, including on WouldBlock.
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.expire();
        let stdin = self.stdin.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
        stdin
            .write(&bytes[..bytes.len().min(8192)])
            .map_err(|err| err.kind().into())
    }
    pub fn close_input(&mut self) {
        self.stdin = None;
    }
    pub fn stop(&mut self) {
        self.close_input();
        self.running = None;
        self.exit.get_or_insert(130);
    }
    fn expire(&mut self) {
        if self.running.is_some() && self.started.elapsed() >= self.lifetime {
            self.stop();
            self.exit = Some(124);
        }
    }

    /// Nonblocking. Drain one chunk from each stream to bound each poll.
    pub fn poll(&mut self) -> GhEvent {
        self.expire();
        let Some(running) = &mut self.running else {
            return GhEvent::Exited(self.exit.unwrap_or(1));
        };
        let (Ok(out), Ok(err)) = (chunk(&mut running.stdout), chunk(&mut running.stderr)) else {
            self.stop();
            return GhEvent::Exited(130);
        };
        stderr_tail(&mut self.tail, &err);
        if self.exit.is_none() {
            match running.status() {
                Ok(exit) => self.exit = exit,
                Err(_) => {
                    self.stop();
                    return GhEvent::Exited(130);
                }
            }
        }
        if !out.is_empty() {
            return GhEvent::Output(out);
        }
        if running.stdout.is_none()
            && running.stderr.is_none()
            && let Some(code) = self.exit
        {
            self.close_input();
            self.running = None;
            return GhEvent::Exited(code);
        }
        GhEvent::Pending
    }

    /// Do not return the transcript of stderr: it may contain a sign-in
    /// address or credential. Return only the known classification.
    pub fn permission_denied(&self) -> bool {
        needs_codespace_permission(&String::from_utf8_lossy(&self.tail))
    }
}

fn loopback(port: u16) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, port))
}

/// Release only a listener we created. On Linux, another thread may be
/// between fork and exec and briefly hold a CLOEXEC copy of our descriptor.
/// Shutdown withdraws our listening socket before even that copy is closed.
fn release_probe(listener: TcpListener) -> io::Result<u16> {
    let port = listener.local_addr()?.port();
    // SAFETY: listener owns the open socket throughout this call.
    #[cfg(target_os = "linux")]
    if unsafe { libc::shutdown(listener.as_raw_fd(), libc::SHUT_RDWR) } != 0 {
        return Err(io::Error::last_os_error());
    }
    drop(listener);
    Ok(port)
}

/// Electron cloud-computer.ts:468–477. The port is released before returning.
pub fn free_port() -> io::Result<u16> {
    TcpListener::bind(loopback(0)).and_then(release_probe)
}

fn http_answer(port: u16, total: Duration) -> bool {
    let start = Instant::now();
    let Ok(mut stream) = TcpStream::connect_timeout(&loopback(port), total) else {
        return false;
    };
    let left = || {
        total
            .saturating_sub(start.elapsed())
            .max(Duration::from_nanos(1))
    };
    if stream.set_write_timeout(Some(left())).is_err()
        || stream
            .write_all(b"GET / HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n")
            .is_err()
    {
        return false;
    }
    let mut header = Vec::new();
    let mut buf = [0; 512];
    while start.elapsed() < total && header.len() < 8192 {
        if stream.set_read_timeout(Some(left())).is_err() {
            return false;
        }
        let Ok(n) = stream.read(&mut buf) else {
            return false;
        };
        if n == 0 {
            return false;
        }
        header.extend_from_slice(&buf[..n]);
        if header.windows(4).any(|w| w == b"\r\n\r\n") {
            return (header.starts_with(b"HTTP/1.0 ") || header.starts_with(b"HTTP/1.1 "))
                && header
                    .get(9..12)
                    .is_some_and(|code| code.iter().all(u8::is_ascii_digit));
        }
    }
    false
}

struct SignInChild {
    running: Running,
    tail: Vec<u8>,
    bytes: usize,
}

/// Electron cloud-computer.ts:503–524, 313–340. No browser/UI is started here.
pub struct LocalSignIn {
    gh: PathBuf,
    children: BTreeMap<u64, SignInChild>,
    next: u64,
}
impl LocalSignIn {
    pub fn new(executable: PathBuf) -> Self {
        Self {
            gh: executable,
            children: BTreeMap::new(),
            next: 0,
        }
    }
    fn live(&mut self, id: u64) -> bool {
        self.children
            .get_mut(&id)
            .is_some_and(|child| matches!(child.running.status(), Ok(None)))
    }
}

impl SignInIo for LocalSignIn {
    fn start(&mut self, argv: &[String]) -> Result<u64, ()> {
        self.next = self.next.checked_add(1).ok_or(())?;
        // Neither SSH nor the remote agent can ask for input from the desktop.
        let running =
            Running::spawn(gh_command(&self.gh, argv).stdin(Stdio::null())).map_err(|_| ())?;
        self.children.insert(
            self.next,
            SignInChild {
                running,
                tail: Vec::new(),
                bytes: 0,
            },
        );
        Ok(self.next)
    }
    fn next_event(&mut self, max_wait: Duration) -> SignInEvent {
        let start = Instant::now();
        // Yield frequently so the caller can recheck cancellation.
        let wait = max_wait.min(Duration::from_millis(100));
        loop {
            let mut ended = None;
            for (&id, child) in &mut self.children {
                match (
                    chunk(&mut child.running.stdout),
                    chunk(&mut child.running.stderr),
                ) {
                    (Ok(out), Ok(err)) => {
                        stderr_tail(&mut child.tail, &err);
                        child.bytes += out.len();
                        if child.bytes > MAX_STREAM {
                            ended = Some((id, false));
                            break;
                        }
                        if !out.is_empty() {
                            return SignInEvent::Output {
                                process: id,
                                bytes: out,
                            };
                        }
                        if child.running.stdout.is_none()
                            && child.running.stderr.is_none()
                            && !matches!(child.running.status(), Ok(None))
                        {
                            ended = Some((
                                id,
                                needs_codespace_permission(&String::from_utf8_lossy(&child.tail)),
                            ));
                            break;
                        }
                    }
                    _ => {
                        ended = Some((id, false));
                        break;
                    }
                }
            }
            if let Some((id, permission_denied)) = ended {
                self.stop(id);
                return SignInEvent::Exited {
                    process: id,
                    permission_denied,
                };
            }
            if start.elapsed() >= wait {
                if max_wait <= wait {
                    return SignInEvent::TimedOut;
                }
                return SignInEvent::Output {
                    process: 0,
                    bytes: Vec::new(),
                };
            }
            thread::sleep(TICK.min(wait.saturating_sub(start.elapsed())));
        }
    }
    fn port_free(&mut self, port: u16) -> bool {
        port != 0
            && TcpListener::bind(loopback(port))
                .and_then(release_probe)
                .is_ok()
    }
    fn reaches(&mut self, relay: u64, forward: u64, port: u16, max_wait: Duration) -> bool {
        if relay == forward || port == 0 {
            return false;
        }
        let started = Instant::now();
        while let Some(left) = max_wait
            .checked_sub(started.elapsed())
            .filter(|left| !left.is_zero())
        {
            if !self.live(relay) || !self.live(forward) {
                return false;
            }
            if http_answer(port, left.min(Duration::from_secs(2))) {
                return self.live(relay) && self.live(forward);
            }
            thread::sleep(
                Duration::from_millis(400).min(max_wait.saturating_sub(started.elapsed())),
            );
        }
        false
    }
    fn stop(&mut self, process: u64) {
        self.children.remove(&process);
    }
}

#[cfg(test)]
mod tests;
