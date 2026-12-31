//! Shared child-process mechanics. Drivers retain protocol parsing and lifecycle policy.
use std::{
    io::{self, BufRead, BufReader, Read},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};
#[cfg(any(windows,test))]
pub(crate) const WINDOWS_NO_WINDOW:u32=0x0800_0000;
#[cfg(windows)]
pub use super::process_windows::OwnedChild;
#[cfg(not(windows))]
pub type OwnedChild=Child;

#[cfg(any(windows,test))]
pub(super) fn assign_then_resume(assign:impl FnOnce()->io::Result<()>,resume:impl FnOnce()->io::Result<()>)->io::Result<()>{
    assign()?;
    resume()
}

#[cfg(any(windows,test))]
pub(super) fn ended_only_when_job_empty<T>(root:Option<T>,empty:impl FnOnce()->io::Result<bool>)->io::Result<Option<T>>{
    if root.is_some()&&!empty()?{return Ok(None);}
    Ok(root)
}

/// A delayed signal belongs to the exact owned child. On Windows it has
/// only a weak reference to the actual job, never a numeric lookup.
#[derive(Clone)]
pub(crate) struct Signal{
    #[cfg(windows)]
    job:std::sync::Weak<super::process_windows::Job>,
    #[cfg(not(windows))]
    pid:u32,
}
pub(crate) fn signal(child:&OwnedChild)->Signal{
    Signal{
        #[cfg(windows)]
        job:child.signal(),
        #[cfg(not(windows))]
        pid:child.id(),
    }
}
impl Signal{
    pub(crate) fn group(&self){
        #[cfg(windows)]
        if let Some(job)=self.job.upgrade(){let _=job.terminate();}
        #[cfg(not(windows))]
        kill(self.pid);
    }
    pub(crate) fn force(&self){
        #[cfg(windows)]
        self.group();
        #[cfg(not(windows))]
        kill_process(self.pid);
    }
    pub(crate) fn terminal(&self){
        #[cfg(windows)]
        self.group();
        #[cfg(not(windows))]
        end_terminal_tree(self.pid);
    }
}
pub fn copy_command(c: &Command) -> Command {
    let mut out = Command::new(c.get_program());
    out.args(c.get_args());
    if let Some(dir) = c.get_current_dir() {
        out.current_dir(dir);
    }
    for (k, v) in c.get_envs() {
        if let Some(v) = v {
            out.env(k, v);
        } else {
            out.env_remove(k);
        }
    }
    out
}

pub struct Process {
    pub child: OwnedChild,
    pub lines: Receiver<String>,
    pub stderr: Arc<Mutex<String>>,
    pub overflow: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    lock: Arc<Mutex<()>>,
    reaped: bool,
    /// The thread that drains stderr: finished once every holder of the pipe has closed it.
    stderr_reader: std::thread::JoinHandle<()>,
}
impl Process {
    pub fn spawn(c: &mut Command) -> io::Result<Self> {
        let mut child = spawn(c, Stdio::null(), Stdio::piped())?;
        let closed = Arc::new(AtomicBool::new(false));
        let lock = Arc::new(Mutex::new(()));
        let overflow = Arc::new(AtomicBool::new(false));
        let target = signal(&child);
        let (stderr, stderr_reader) = drain(
            child
                .stderr
                .take()
                // Invariant: spawn configured this pipe and it has not been taken.
                .expect("spawn configured this pipe and it has not been taken"),
            |held| super::events::text(held, 16384),
        );
        let (tx, lines) = mpsc::sync_channel(crate::runtime::records::MAX_QUEUED_RECORDS);
        let out = child
            .stdout
            .take()
            // Invariant: spawn configured this pipe and it has not been taken.
            .expect("spawn configured this pipe and it has not been taken");
        let done = closed.clone();
        let guard = lock.clone();
        let full = overflow.clone();
        std::thread::spawn(move || {
            let mut r = BufReader::new(out);
            loop {
                let mut b = vec![];
                match read_line(&mut r, &mut b) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if b.len() > 8 * 1024 * 1024 => {
                        full.store(true, Ordering::Relaxed);
                        break;
                    }
                    _ => {}
                }
                match tx.try_send(String::from_utf8_lossy(&b).into_owned()) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(_)) => {
                        full.store(true, Ordering::Relaxed);
                        break;
                    }
                    Err(_) => break,
                }
            }
            if full.load(Ordering::Relaxed) {
                let _g = crate::invariants::gate(&guard);
                if !done.load(Ordering::Relaxed) {
                    target.group();
                }
            }
        });
        Ok(Self {
            child,
            lines,
            stderr,
            overflow,
            closed,
            lock,
            reaped: false,
            stderr_reader,
        })
    }
    /// Wait, at most `within`, for the last words on stderr: a process that has exited may still have words in the
    /// pipe, or a child of its own still holding it. True once the pipe is done.
    pub fn stderr_settled(&self, within: Duration) -> bool {
        let until = Instant::now() + within;
        while !self.stderr_reader.is_finished() {
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }
    pub fn exited(&mut self) -> io::Result<Option<i32>> {
        if self.reaped {
            return Ok(Some(-1));
        }
        let _g = crate::invariants::gate(&self.lock);
        if let Some(status) = self.child.try_wait()? {
            self.closed.store(true, Ordering::Relaxed);
            self.reaped = true;
            return Ok(Some(status.code().unwrap_or(-1)));
        }
        Ok(None)
    }
    /// Ctrl-C, once, to the program itself: it passes it on to its own, and a second one could end it before it has done
    /// what it does on the first. False where there is no such thing to send, or nobody to send it to.
    pub fn interrupt_once(&mut self) -> bool {
        if !matches!(self.exited(), Ok(None)) {
            return false;
        }
        #[cfg(unix)]
        // SAFETY: a plain signal to a child that has not been waited for, so its number is still its own.
        return unsafe { libc::kill(self.child.id() as i32, libc::SIGINT) == 0 };
        #[cfg(not(unix))]
        false
    }
    pub fn stop(&mut self) -> bool {
        let _g = crate::invariants::gate(&self.lock);
        self.closed.store(true, Ordering::Relaxed);
        let budget=if self.reaped {
            // The root no longer belongs to the signal capability. Query,
            // but don't signal it again or spend another Drop grace period.
            Duration::ZERO
        } else {
            signal(&self.child).force();
            let _ = self.child.kill();
            Duration::from_secs(1)
        };
        let result=await_owned_tree(&mut self.child,budget);
        self.reaped|=result.root.is_some();
        result.confirmed
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        self.stop();
        #[cfg(not(windows))]
        if !self.reaped {let _=self.child.wait();}
    }
}

/// Kill the owned process group. ACP/OpenCode intentionally signal only the group.
pub fn kill(pid: u32) {
    #[cfg(not(unix))]
    let _=pid;
    #[cfg(unix)]
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
    }
}
pub fn kill_process(pid: u32) {
    #[cfg(not(unix))]
    let _=pid;
    // Read detached descendants before signaling the parent: once the parent exits, detached children are reparented.
    #[cfg(unix)]
    unsafe {
        let outside=read_descendants_outside_group(pid);
        kill(pid);
        libc::kill(pid as i32, libc::SIGKILL);
        for child in outside {
            libc::kill(child as i32, libc::SIGKILL);
        }
    }
}
pub fn interrupt_process(pid: u32) {
    #[cfg(not(unix))]
    let _=pid;
    // Read detached descendants before signaling the parent: a CLI that obeys SIGINT exits at once, orphaning them.
    #[cfg(unix)]
    interrupt_tree(pid, &read_descendants_outside_group(pid));
}
#[cfg(unix)]
fn interrupt_tree(pid: u32, outside: &[u32]) {
    unsafe {
        libc::kill(-(pid as i32), libc::SIGINT);
        libc::kill(pid as i32, libc::SIGINT);
        for &child in outside {
            libc::kill(child as i32, libc::SIGINT);
        }
    }
}
pub fn own_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
}
/// On Windows, a program asked something in the background opens no console window over what the person is doing.
pub(crate) fn no_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(WINDOWS_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}
#[derive(Default)]
pub struct ControlState {
    pub failure: Option<String>,
    pub deadline: Option<Instant>,
    pub closed: bool,
    /// The deadline passed with the process still watched, so it was ended by force (not by its own exit).
    pub forced: bool,
    /// What the run had started outside its own process group when it was asked to stop, each with the moment it
    /// began: once its parent has gone, only that moment says the number is still the same process.
    #[cfg(unix)]
    outside: Vec<(u32, String)>,
}
#[derive(Default)]
pub struct Control {
    pub state: Mutex<ControlState>,
    pub wake: std::sync::Condvar,
}
impl Control {
    pub fn fail(&self, message: impl ToString) {
        let mut state = crate::invariants::lock(&self.state);
        if state.failure.is_none() {
            state.failure = Some(message.to_string());
        }
        self.wake.notify_one();
    }
    pub fn failure(&self) -> Option<String> {
        crate::invariants::lock(&self.state).failure.clone()
    }
    /// Whether the watchdog ended the process by force when its deadline came.
    pub fn forced(&self) -> bool {
        crate::invariants::lock(&self.state).forced
    }
    pub fn cancel_at(&self, deadline: Instant) {
        crate::invariants::lock(&self.state).deadline = Some(deadline);
        self.wake.notify_one();
    }
    /// Waitpid releases the PID. Serialize the reap itself, not just the notification after it.
    pub fn try_wait(&self, child: &mut OwnedChild) -> io::Result<Option<ExitStatus>> {
        let mut state = crate::invariants::lock(&self.state);
        #[cfg(unix)]
        {
            // It may end between this look and the reap below: then what it leaves behind would be out of reach.
            if !state.closed && state.deadline.is_some() && still_runs(child.id()) {
                return Ok(None);
            }
            Self::end_left_behind(&mut state, child.id());
        }
        let status = child.try_wait();
        if Self::no_longer_owned(&status) {
            self.close(&mut state);
        }
        status
    }

    /// A stopped agent can end at the polite signal and leave a command it started running: a shell's `&` job ignores
    /// SIGINT. The watchdog has nothing left to watch then, so what is left is ended here, before the reap: until
    /// waitpid has answered, the agent's number names its own group and nobody else's.
    #[cfg(unix)]
    fn end_left_behind(state: &mut ControlState, pid: u32) {
        if state.closed || state.deadline.is_none() || !ended_unreaped(pid) {
            return;
        }
        kill(pid);
        Self::end_outside(state);
    }

    /// Ends what Stop saw outside the agent's own group, each only while its number still names the same process.
    #[cfg(unix)]
    fn end_outside(state: &mut ControlState) {
        let outside = std::mem::take(&mut state.outside);
        if outside.is_empty() {
            return;
        }
        let numbers: Vec<u32> = outside.iter().map(|(child, _)| *child).collect();
        for left in started_at(&numbers) {
            if outside.contains(&left) {
                unsafe {
                    libc::kill(left.0 as i32, libc::SIGKILL);
                }
            }
        }
    }

    fn no_longer_owned(status: &io::Result<Option<ExitStatus>>) -> bool {
        if matches!(status, Ok(Some(_))) {
            return true;
        }
        #[cfg(unix)]
        if status.as_ref().is_err_and(|e| e.raw_os_error() == Some(libc::ECHILD)) {
            return true;
        }
        false
    }

    fn close(&self, state: &mut ControlState) {
        state.closed = true;
        self.wake.notify_one();
    }

    fn signal_if_live(&self, pid: u32, signal: impl FnOnce(u32)) {
        let state = crate::invariants::lock(&self.state);
        if !state.closed {
            signal(pid);
        }
    }

    pub fn interrupt(&self, child: &OwnedChild) {
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut state = crate::invariants::lock(&self.state);
        if state.closed {
            return;
        }
        #[cfg(unix)]
        {
            let outside = read_descendants_outside_group(child.id());
            // Read before the signal: what obeys it is gone at once.
            state.outside = started_at(&outside);
            interrupt_tree(child.id(), &outside);
        }
        #[cfg(not(unix))]
        signal(child).group();
    }

    /// The same wait that closes the signal/watchdog capability on reap also
    /// proves the owned tree, not merely the root. Never use a numeric PID to
    /// send a signal after this wait.
    pub(super) fn await_tree(&self, child:&mut OwnedChild, budget:Duration)->TreeExit {
        let pid=child.id();
        await_tree(budget,||self.try_wait(child),||group_empty(pid))
    }

    pub fn force(&self, child: &OwnedChild) {
        let target=signal(child);
        self.signal_if_live(child.id(), |_|target.force());
    }

    pub fn close_and_reap(&self, child: &mut OwnedChild) {
        self.close_and_reap_with(child, |child| {
            signal(child).force();
            // Keep the Child fallback even where the process-group signal is unavailable.
            let _ = child.kill();
        });
    }

    fn close_and_reap_with(&self, child: &mut OwnedChild, signal: impl FnOnce(&mut OwnedChild)) {
        let mut state = crate::invariants::lock(&self.state);
        // One look decides. It may end right after it: its number is still its own until it is reaped below, so the signal
        // reaches what it leaves behind.
        #[cfg(unix)]
        let running = !state.closed && still_runs(child.id());
        #[cfg(not(unix))]
        let running = false;
        #[cfg(unix)]
        if !running {
            Self::end_left_behind(&mut state, child.id());
        }
        #[cfg(all(test, unix))]
        if let Some(hook) = AFTER_THE_LOOK.with(|slot| slot.borrow_mut().take()) {
            hook();
        }
        // Drop can also be the only reaper. Signal only while the PID still belongs to this child.
        if running || (!state.closed && !Self::no_longer_owned(&child.try_wait())) {
            signal(child);
            // An agent that has just ended no longer leads to what it started in a group of its own: Stop wrote those down.
            #[cfg(unix)]
            Self::end_outside(&mut state);
        }
        self.close(&mut state);
        // No watchdog or foreground signal can now race a potentially blocking wait.
        drop(state);
        #[cfg(not(windows))]
        let _ = child.wait();
        #[cfg(windows)]
        let _=confirm_owned_exit(child,Duration::from_secs(1));
    }
    pub fn watch(self: &Arc<Self>, child:&OwnedChild) {
        let target=signal(child);
        self.watch_with(child.id(),move |_|target.force());
    }
    pub(super) fn watch_with(
        self: &Arc<Self>, pid: u32, signal: impl FnOnce(u32) + Send + 'static,
    ) -> std::thread::JoinHandle<()> {
        let watchdog = self.clone();
        std::thread::spawn(move || {
            let mut state = crate::invariants::lock(&watchdog.state);
            loop {
                if state.closed {
                    break;
                }
                let due = state.deadline.is_some_and(|d| Instant::now() >= d);
                if state.failure.is_some() || due {
                    state.forced |= due;
                    signal(pid);
                    break;
                }
                let wait = state
                    .deadline
                    .map(|d| d.saturating_duration_since(Instant::now()))
                    .unwrap_or(Duration::from_secs(60));
                state = watchdog
                    .wake
                    .wait_timeout(state, wait)
                    .expect("internal state mutation must not panic")
                    .0;
            }
        })
    }
}
/// Bound allocation even when a child never writes a newline. Protocol parsing stays with the driver.
pub fn read_line(reader: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<usize> {
    reader.take(8 * 1024 * 1024 + 1).read_until(b'\n', line)
}
/// Read the same 16 KiB display tail used by ACP and OpenCode, with bounded chunks.
pub fn stderr_tail(pipe: impl Read + Send + 'static) -> Arc<Mutex<String>> {
    drain(pipe, |held| super::events::text(held, 16384)).0
}

/// How much of a Codex app server's stderr is kept (app-server-process.ts STDERR_TAIL_CHARS): its last lines, never the
/// stream.
pub const STDERR_TAIL_CHARS: usize = 4_096;

/// app-server-process.ts: the server's stderr is ALWAYS drained (a full pipe nobody drains stalls a chatty CLI), and only
/// its last `STDERR_TAIL_CHARS` UTF-16 units are kept, as `slice(-STDERR_TAIL_CHARS)` keeps them. The thread's handle
/// says when the pipe is done, so a dying server's last words can be waited for.
pub fn stderr_end(pipe: impl Read + Send + 'static) -> (Arc<Mutex<String>>, std::thread::JoinHandle<()>) {
    drain(pipe, |held| last_units(held, STDERR_TAIL_CHARS))
}

/// The end of `text`, at most `limit` UTF-16 units, never half a character.
fn last_units(text: &str, limit: usize) -> String {
    let mut used = 0;
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| {
            used += c.len_utf16();
            used <= limit
        })
        .last()
        .map_or(text.len(), |(i, _)| i);
    text[start..].to_owned()
}

fn drain(
    mut pipe: impl Read + Send + 'static,
    keep: fn(&str) -> String,
) -> (Arc<Mutex<String>>, std::thread::JoinHandle<()>) {
    let tail = Arc::new(Mutex::new(String::new()));
    let output = tail.clone();
    let reader = std::thread::spawn(move || {
        let mut bytes = [0u8; 8192];
        // A character split across two reads is held until its rest arrives, not decoded as two halves.
        let mut pending: Vec<u8> = Vec::new();
        while let Ok(n) = pipe.read(&mut bytes) {
            if n == 0 {
                break;
            }
            pending.extend_from_slice(&bytes[..n]);
            let mut held = crate::invariants::lock(&output);
            held.push_str(&take_whole_characters(&mut pending));
            *held = keep(&held);
        }
        if !pending.is_empty() {
            let mut held = crate::invariants::lock(&output);
            held.push_str(&String::from_utf8_lossy(&pending));
            *held = keep(&held);
        }
    });
    (tail, reader)
}

/// The text of `pending` up to a character its last read split, leaving that character's first bytes behind. Bytes
/// that can never be a character are decoded as replacement characters, as before.
pub(crate) fn take_whole_characters(pending: &mut Vec<u8>) -> String {
    let keep = match std::str::from_utf8(pending) {
        Ok(_) => 0,
        Err(e) if e.error_len().is_none() => pending.len() - e.valid_up_to(),
        Err(_) => 0,
    };
    let rest = pending.split_off(pending.len() - keep);
    let text = String::from_utf8_lossy(pending).into_owned();
    *pending = rest;
    text
}

/// How long `spawn_when_free` waits out a busy program: 50 tries, 20 ms apart, one second in all.
const BUSY_TRIES: u32 = 50;
const BUSY_PAUSE: Duration = Duration::from_millis(20);

/// Starts `command`, waiting out "Text file busy". On Linux a program file that a fork in another thread still holds open
/// for writing (it inherits the handle until it runs its own program) cannot start for a moment; nothing has
/// started, so it can be asked again. Any other error, or a program still busy after a second, comes back as it is.
pub(crate) fn spawn_when_free(command: &mut Command) -> io::Result<std::process::Child> {
    let mut tries = 0;
    loop {
        match command.spawn() {
            Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy && tries < BUSY_TRIES => {
                tries += 1;
                std::thread::sleep(BUSY_PAUSE);
            }
            started => return started,
        }
    }
}

/// `Command::output`, waiting out a busy program the same way: both outputs are read whole. The caller sets stdin.
pub(crate) fn output_when_free(command: &mut Command) -> io::Result<std::process::Output> {
    spawn_when_free(command.stdout(Stdio::piped()).stderr(Stdio::piped()))?.wait_with_output()
}

/// Configure each runtime's pipe policy, then isolate the child from the host process group.
pub fn spawn(command: &mut Command, stdin: Stdio, stderr: Stdio) -> io::Result<OwnedChild> {
    own_group(command);
    command.stdin(stdin).stdout(Stdio::piped()).stderr(stderr);
    #[cfg(windows)]
    {OwnedChild::new(command)}
    #[cfg(not(windows))]
    {spawn_when_free(command)}
}
/// Actual runtime launch boundary, separate from probes and ordinary
/// child utilities. Preserve the known/unknown startup distinction.
pub(super) fn spawn_runtime(command:&mut Command,stdin:Stdio,stderr:Stdio)->io::Result<OwnedChild>{
    spawn(command,stdin,stderr).map_err(super::records::owned_launch_error)
}

/// Kill an owned child (and its Windows job) and use the existing bounded
/// confirmation on Windows; never wait forever after a failed signal.
pub(crate) fn kill_owned_reap(child:&mut OwnedChild)->bool{
    let _=child.kill();
    #[cfg(windows)]
    {confirm_owned_exit(child,Duration::from_secs(1))}
    #[cfg(not(windows))]
    {child.wait().is_ok()}
}
#[derive(Debug)]
struct StartupExitUnconfirmed(io::Error);
impl std::fmt::Display for StartupExitUnconfirmed{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
        write!(f,"{}; the runtime did not confirm it ended.",self.0)
    }
}
impl std::error::Error for StartupExitUnconfirmed{}
pub(crate) fn startup_error(error:io::Error,confirmed:bool)->io::Error{
    if confirmed{error}else{io::Error::other(StartupExitUnconfirmed(error))}
}
pub(crate) fn startup_exit_unconfirmed(error:&io::Error)->bool{
    error.get_ref().is_some_and(|e|e.is::<StartupExitUnconfirmed>())
}

/// Proof of the last observed root exit, kept separately from whole-tree
/// confirmation. A root reaped while another member remains must never be
/// signalled again.
pub(super) struct TreeExit {
    pub root:Option<ExitStatus>,
    pub confirmed:bool,
}
pub(super) const TERMINAL_CONFIRM_BUDGET:Duration=Duration::from_millis(100);

#[cfg(test)]
thread_local! {
    static TREE_QUERY_REFUSED: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
}
#[cfg(test)]
pub(super) fn refuse_tree_query_for_test(refuse:bool) {
    TREE_QUERY_REFUSED.with(|v|v.set(refuse));
}

fn group_empty(pid:u32)->io::Result<bool>{
    #[cfg(test)]
    if TREE_QUERY_REFUSED.with(std::cell::Cell::get){return Err(io::Error::other("fixture tree query refused"));}
    #[cfg(windows)]
    {
        // OwnedChild::try_wait has already queried its actual held Job
        // Object and will not return Some while the job has members.
        let _=pid;
        Ok(true)
    }
    #[cfg(unix)]
    {
        // Query, never signal. ESRCH is the only absence proof. A group that
        // contains only zombies still exists; report unknown rather than
        // treating an unobserved process exit as confirmed.
        let group=i32::try_from(pid).ok().filter(|p|*p>0)
            .ok_or_else(||io::Error::other("Invalid owned process group"))?;
        if unsafe{libc::kill(-group,0)}==0{return Ok(false);}
        group_query_error(io::Error::last_os_error())
    }
    #[cfg(not(any(unix,windows)))]
    {let _=pid;Err(io::Error::other("Owned process tree cannot be queried on this platform"))}
}

#[cfg(unix)]
fn group_query_error(error:io::Error)->io::Result<bool>{
    if error.raw_os_error()==Some(libc::ESRCH){Ok(true)}else{Err(error)}
}

#[cfg(all(test,unix))]
#[test]
fn job250_process_group_query_distinguishes_absence_and_permission_failure(){
    assert!(group_query_error(io::Error::from_raw_os_error(libc::ESRCH)).unwrap());
    assert!(group_query_error(io::Error::from_raw_os_error(libc::EPERM)).is_err());
}

#[cfg(all(test,unix))]
pub(super) fn actual_group_empty_for_test(pid:u32)->io::Result<bool>{group_empty(pid)}

/// Check at least once, even at a spent deadline. A refusal is an immediate
/// unknown answer, not an empty group. Sleeps consume the original budget.
fn await_tree(
    budget:Duration,
    mut root:impl FnMut()->io::Result<Option<ExitStatus>>,
    mut empty:impl FnMut()->io::Result<bool>,
)->TreeExit{
    let until=Instant::now()+budget;
    let mut result=TreeExit{root:None,confirmed:false};
    loop{
        match root(){
            Ok(Some(status))=> {
                result.root=Some(status);
                match empty(){
                    Ok(true)=>{result.confirmed=true;return result;}
                    Ok(false)=>{}
                    Err(_)=>return result,
                }
            }
            Ok(None)=>{}
            Err(_)=>return result,
        }
        let remaining=until.saturating_duration_since(Instant::now());
        if remaining.is_zero(){return result;}
        std::thread::sleep(remaining.min(Duration::from_millis(5)));
    }
}

#[cfg(all(test,any(unix,windows)))]
#[test]
fn job250_tree_confirmation_requires_root_and_a_known_empty_tree(){
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    #[cfg(windows)]
    use std::os::windows::process::ExitStatusExt;
    let root=||Ok(Some(ExitStatus::from_raw(0)));
    assert!(await_tree(Duration::ZERO,root,||Ok(true)).confirmed);
    let members=await_tree(Duration::ZERO,root,||Ok(false));
    assert!(members.root.is_some()&&!members.confirmed);
    let refused=await_tree(Duration::ZERO,root,||Err(io::Error::other("query refused")));
    assert!(refused.root.is_some()&&!refused.confirmed);
    assert!(!await_tree(Duration::ZERO,||Ok(None),||Ok(true)).confirmed);
    assert!(!await_tree(Duration::ZERO,||Err(io::Error::other("root unknown")),||Ok(true)).confirmed);
}

/// ACP owns a different lifecycle lock; it calls this only after closing
/// that lock's watchdog. Do not close or transfer the child capability.
pub(super) fn await_owned_tree(child:&mut OwnedChild,budget:Duration)->TreeExit{
    let pid=child.id();
    await_tree(budget,||child.try_wait(),||group_empty(pid))
}

#[cfg(windows)]
pub(crate) fn confirm_owned_exit(child:&mut OwnedChild,timeout:Duration)->bool{
    {let until=Instant::now()+timeout;
        loop{
            match child.try_wait(){
                Ok(Some(_))=>return true,
                Err(_)=>return false,
                Ok(None)=>{}
            }
            if Instant::now()>=until{return false;}
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
/// Call while holding the driver's lifecycle lock, before the child can be reaped/reused.
pub fn kill_reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}
/// Returns false when exit has not been confirmed within the caller's existing budget.
/// Callers report this as terminationUnconfirmed rather than inventing a successful exit.
pub fn confirm_exit(child: &mut Child, timeout: Duration) -> bool {
    let until = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Err(_) => return false,
            Ok(None) => {}
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Copilot reports refusals from the beginning of stderr, unlike the other drivers.
/// Keep its line-boundary prefix policy, but bound an unterminated line like stdout.
/// The first 64 KiB of a child's stderr, as it is read, and a receiver that disconnects once the pipe has been read to
/// its end (so a reader of the text after the child exits can wait for its last line instead of racing it).
pub fn stderr_prefix(pipe: impl Read + Send + 'static) -> (Arc<Mutex<String>>, std::sync::mpsc::Receiver<()>) {
    let output = Arc::new(Mutex::new(String::new()));
    let buffer = output.clone();
    let (read_to_end, done) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let _read_to_end = read_to_end;
        let mut reader = BufReader::new(pipe);
        loop {
            let mut line = Vec::new();
            match read_line(&mut reader, &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    // Preserve read_line(String)'s refusal to capture invalid UTF-8, of that line only: a pipe nobody
                    // reads any more is closed on a program that is still writing to it.
                    let Ok(line) = String::from_utf8(line) else {
                        continue;
                    };
                    let mut held = crate::invariants::lock(&buffer);
                    if held.len() < 64 * 1024 {
                        held.push_str(&line);
                    }
                }
            }
        }
    });
    (output, done)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// One line that is not text ends nothing: what comes after it is still read, and the pipe stays open to be written.
    #[test]
    fn a_line_of_odd_bytes_does_not_end_the_reading_of_what_an_agent_says_went_wrong() {
        let (said, done) = stderr_prefix(io::Cursor::new(b"\xff\xfe\nrefused\n".to_vec()));
        // Disconnected once the pipe has been read to its end.
        assert_eq!(done.recv_timeout(Duration::from_secs(10)), Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
        assert_eq!(*crate::invariants::lock(&said), "refused\n");
    }

    /// Kills the processes a test started when the test ends, panicking or not. A test that fails part-way (a break of
    /// `interrupt_process`, say) otherwise leaves its shell looping and its children running after the whole test run
    /// (Big Brother, 29 Nov: two such shells found alive hours later). Plain pids only: the shells share the test
    /// runner's process group, so a group kill would end the runner too.
    #[cfg(not(windows))]
    struct EndOnDrop(Vec<u32>);

    #[cfg(not(windows))]
    impl Drop for EndOnDrop {
        fn drop(&mut self) {
            #[cfg(unix)]
            for &pid in &self.0 {
                if pid > 1 {
                    unsafe {
                        libc::kill(pid as i32, libc::SIGKILL);
                    }
                }
            }
        }
    }

    #[test]
    fn unterminated_output_cannot_force_unbounded_allocation() {
        let mut reader = BufReader::new(io::repeat(b'x').take(32 * 1024 * 1024));
        let mut line = Vec::new();
        let read = read_line(&mut reader, &mut line).unwrap();
        assert_eq!(read, 8 * 1024 * 1024 + 1);
        assert_eq!(line.len(), read);
    }
    #[test]
    fn overflow_kills_owned_child_without_event_polling() {
        #[cfg(not(windows))]
        let mut command={
            let mut command=Command::new("/bin/sh");
            command.args(["-c","while :; do echo record; done"]);
            command
        };
        #[cfg(windows)]
        let mut command=windows_peer("flood",None);
        let mut child = Process::spawn(&mut command).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while !child.overflow.load(Ordering::Relaxed) {
            assert!(
                Instant::now() < until,
                "reader did not detect bounded queue overflow"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        #[cfg(not(windows))]
        assert!(confirm_exit(&mut child.child, Duration::from_secs(1)));
        #[cfg(windows)]
        assert!(confirm_owned_exit(&mut child.child,Duration::from_secs(1)));
        child.reaped = true;
    }
    #[test]
    fn descendants_of_matches_electron_order_and_skips_unrelated() {
        // Same fixture as a-terminal-belongs-to-the-person-and-ends-with-the-app.test.ts
        let snapshot = "10 1\n20 10\n30 20\n40 10\n99 1\ninvalid\n1 0";
        assert_eq!(descendants_of(snapshot, 10), vec![30, 40, 20]);
        assert!(descendants_of(snapshot, 1).is_empty());
        assert!(descendants_of("", 10).is_empty());
    }

    #[cfg(not(windows))]
    #[test]
    fn end_terminal_tree_kills_descendants_and_reaps_root() {
        use crate::load_waits::{note_time, wait_for};
        let start = Instant::now();
        let mut command = Command::new("/bin/sh");
        // `set -m`: each sleep in a process group of its own, as a terminal's jobs are, so killing the shell's group
        // cannot end them and only the walk down its descendants can. Without it, the group kill hid a broken walk.
        command.args(["-c", "set -m; sleep 120 & sleep 120"]);
        let mut child = spawn(&mut command, Stdio::null(), Stdio::null()).unwrap();
        let pid = child.id();
        let mut ends = EndOnDrop(vec![pid]);
        // Both sleeps started: the shell forks them when it is scheduled, which a busy machine can put off well past
        // the 80 ms this once slept for.
        let mut kids = Vec::new();
        wait_for("both sleeps under the shell", || {
            let snapshot = Command::new("/bin/ps").args(["-axo", "pid=,ppid="]).output();
            kids = snapshot.map(|s| descendants_of(&String::from_utf8_lossy(&s.stdout), pid)).unwrap_or_default();
            kids.len() >= 2
        });
        ends.0.extend(&kids);
        end_terminal_tree(pid);
        kill_reap(&mut child);
        let listed = |id: u32| {
            Command::new("/bin/ps")
                .args(["-p", &id.to_string(), "-o", "pid="])
                .output()
                .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
                .unwrap_or(true)
        };
        // The shell is our child and is reaped above, so it is gone now.
        assert!(!listed(pid), "shell {pid} still alive");
        // A killed sleep is an orphan once its shell is gone, and launchd reaps it in its own time: until then `ps`
        // still lists it. So wait for each to go, rather than checking the instant after the kill.
        for kid in kids {
            wait_for(&format!("descendant {kid} to be gone"), || !listed(kid));
        }
        note_time("end_terminal_tree_kills_descendants_and_reaps_root", start.elapsed());
    }

    #[cfg(not(windows))]
    #[test]
    fn stop_kills_a_grandchild_the_run_started_not_just_the_process_it_launched() {
        // case: kills a grandchild the run started, not just the process it launched
        use crate::load_waits::wait_for;
        let dir = std::env::temp_dir().join(format!("locust-stop-tree-{}-{}", std::process::id(),crate::invariants::unique_nanos()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pid_file = dir.join("grandchild.pid");
        let marker = dir.join("grandchild-finished.txt");

        let listed = |id: u32| {
            Command::new("/bin/ps")
                .args(["-p", &id.to_string(), "-o", "pid="])
                .output()
                .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
                .unwrap_or(true)
        };

        // 1. Polite CLI (exits immediately on SIGINT) that started a detached grandchild (own process group via `set -m`).
        // It loops at most 90 s, past the 60 s any wait here allows, so even a test runner killed outright leaves no shell
        // behind for long. Bash, not /bin/sh: Linux's dash turns `set -m` off without a terminal ("can't access tty; job
        // control turned off"), and then its grandchild stays in the CLI's group and ignores SIGINT, as POSIX has a
        // background command do where there is no job control, so it would be neither detached nor interruptible.
        let mut command = Command::new("/bin/bash");
        command.args([
            "-c",
            "set -m; trap 'exit 0' INT; (sleep 3; echo done > \"$2\") </dev/null >/dev/null 2>&1 & echo $! > \"$1\"; i=0; while [ $i -lt 900 ]; do sleep 0.1; i=$((i+1)); done",
            "sh",
            pid_file.to_str().unwrap(),
            marker.to_str().unwrap(),
        ]);
        let mut child = spawn(&mut command, Stdio::null(), Stdio::null()).unwrap();
        let pid = child.id();
        let mut ends = EndOnDrop(vec![pid]);
        let mut gpid = 0u32;
        wait_for("detached grandchild pid to be written", || {
            gpid = std::fs::read_to_string(&pid_file)
                .ok()
                .and_then(|s| s.trim().parse::<u32>().ok())
                .unwrap_or(0);
            gpid > 1 && listed(gpid)
        });
        ends.0.push(gpid);

        interrupt_process(pid);
        assert!(confirm_exit(&mut child, Duration::from_secs(2)), "parent did not exit on SIGINT");

        let deadline = Instant::now() + Duration::from_secs(2);
        while listed(gpid) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let still_alive = listed(gpid);
        if still_alive {
            #[cfg(unix)]
            unsafe {
                libc::kill(gpid as i32, libc::SIGKILL);
            }
        }
        assert!(!still_alive, "detached grandchild {gpid} survived interrupt_process");
        assert!(!marker.exists(), "the stopped run's grandchild finished anyway");

        // 2. Process::stop also kills a detached grandchild via kill_process.
        let pid_file2 = dir.join("grandchild2.pid");
        let mut command2 = Command::new("/bin/sh");
        command2.args([
            "-c",
            "set -m; sleep 30 </dev/null >/dev/null 2>&1 & echo $! > \"$1\"; sleep 30",
            "sh",
            pid_file2.to_str().unwrap(),
        ]);
        let mut proc = Process::spawn(&mut command2).unwrap();
        let mut gpid2 = 0u32;
        wait_for("second detached grandchild pid", || {
            gpid2 = std::fs::read_to_string(&pid_file2)
                .ok()
                .and_then(|s| s.trim().parse::<u32>().ok())
                .unwrap_or(0);
            gpid2 > 1 && listed(gpid2)
        });
        assert!(proc.stop());
        let deadline = Instant::now() + Duration::from_secs(2);
        while listed(gpid2) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let still_alive2 = listed(gpid2);
        if still_alive2 {
            #[cfg(unix)]
            unsafe {
                libc::kill(gpid2 as i32, libc::SIGKILL);
            }
        }
        assert!(!still_alive2, "detached grandchild {gpid2} survived Process::stop");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Windows has no Unix job-control shell or raw-pid terminal operation.
    // Its production road holds the actual job. These equivalent fixtures
    // use nested test executables which ignore their parent's lifetime.
    #[cfg(windows)]
    fn windows_peer(stage:&str,marker:Option<&std::path::Path>)->Command{
        let mut command=Command::new(std::env::current_exe().unwrap());
        command.args(["--exact","runtime::process::tests::job251_windows_process_tree_peer","--nocapture"])
            .env("LOCUST_JOB251_TREE_PEER",stage);
        if let Some(path)=marker{command.env("LOCUST_JOB251_TREE_MARKER",path);}
        command
    }
    #[cfg(windows)]
    #[test]
    fn job251_windows_process_tree_peer(){
        use std::io::Write;
        let Ok(stage)=std::env::var("LOCUST_JOB251_TREE_PEER")else{return;};
        if stage=="flood"{
            // More than the bounded stdout queue, without input or event polling.
            for _ in 0..100_000{println!("record");}
            std::thread::sleep(Duration::from_secs(30));
            return;
        }
        let marker=std::path::PathBuf::from(std::env::var_os("LOCUST_JOB251_TREE_MARKER").unwrap());
        let mut kids=vec![];
        if stage=="root"{
            kids.push(windows_peer("middle",Some(&marker)).spawn().unwrap());
        }else if stage=="middle"{
            kids.push(windows_peer("leaf",Some(&marker)).spawn().unwrap());
            kids.push(windows_peer("leaf",Some(&marker)).spawn().unwrap());
        }
        if stage!="root"{
            println!("{} job251-tree-ready",std::process::id());
            std::io::stdout().flush().unwrap();
        }
        // Do not read stdin: a root-only termination must not make its
        // descendant exit politely when an inherited pipe closes.
        std::thread::sleep(Duration::from_secs(30));
        std::fs::write(marker,"survived").unwrap();
        for mut kid in kids{let _=kid.wait();}
    }
    #[cfg(windows)]
    pub(in crate::runtime) struct WindowsTreeFixture(std::path::PathBuf);
    #[cfg(windows)]
    impl WindowsTreeFixture{
        pub(in crate::runtime) fn new()->Self{
            let folder=std::env::temp_dir().join(format!("job251-tree-{}-{}",std::process::id(),crate::invariants::unique_nanos()));
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
        pub(in crate::runtime) fn marker(&self)->std::path::PathBuf{self.0.join("survived")}
        fn command(&self)->Command{windows_peer("root",Some(&self.marker()))}
    }
    #[cfg(windows)]
    impl Drop for WindowsTreeFixture{
        fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}
    }
    #[cfg(windows)]
    fn members(lines:&Receiver<String>)->Vec<(u32,u64)>{
        let until=Instant::now()+crate::load_waits::UNDER_LOAD;
        let mut members=vec![];
        while members.len()<3{
            let line=lines.recv_timeout(until.saturating_duration_since(Instant::now())).expect("nested peer must report ready");
            if !line.trim_end().ends_with("job251-tree-ready"){continue;}
            let pid=line.split_whitespace().next().unwrap().parse::<u32>().unwrap();
            if members.iter().any(|(other,_)|*other==pid){continue;}
            let birth=crate::process_identity::observe(pid).birth().expect("actual held member is alive");
            members.push((pid,birth));
        }
        members
    }
    #[cfg(windows)]
    pub(in crate::runtime) fn raw_tree(f:&WindowsTreeFixture)->(OwnedChild,Vec<(u32,u64)>){
        let mut root=spawn(&mut f.command(),Stdio::null(),Stdio::null()).unwrap();
        let (tx,rx)=mpsc::channel();
        let pipe=root.stdout.take().unwrap();
        std::thread::spawn(move||{
            for line in BufReader::new(pipe).lines(){
                let Ok(line)=line else{break;};
                if tx.send(line).is_err(){break;}
            }
        });
        let kids=members(&rx);
        (root,kids)
    }
    #[cfg(windows)]
    pub(in crate::runtime) fn assert_members_gone(members:Vec<(u32,u64)>){
        for (pid,birth) in members{
            let observed=crate::process_identity::observe(pid);
            assert!(observed.gone(Some(birth)),"owned descendant survived or could not be observed: {observed:?}");
        }
    }
    #[cfg(windows)]
    #[test]
    fn end_terminal_tree_kills_descendants_and_reaps_root(){
        let fixture=WindowsTreeFixture::new();
        let (mut root,kids)=raw_tree(&fixture);
        signal(&root).terminal(); // actual owned capability, not the Unix raw PID road
        assert!(confirm_owned_exit(&mut root,Duration::from_secs(2)),"root and descendants did not end");
        assert_members_gone(kids);
        assert!(!fixture.marker().exists(),"descendants wrote after their terminal ended");
    }
    #[cfg(windows)]
    #[test]
    fn stop_kills_a_grandchild_the_run_started_not_just_the_process_it_launched(){
        let fixture=WindowsTreeFixture::new();
        let (mut root,kids)=raw_tree(&fixture);
        Control::default().interrupt(&root);
        assert!(confirm_owned_exit(&mut root,Duration::from_secs(2)),"parent and grandchildren did not exit on Stop");
        assert_members_gone(kids);
        assert!(!fixture.marker().exists(),"stopped grandchild finished anyway");
        let fixture=WindowsTreeFixture::new();
        let mut proc=Process::spawn(&mut fixture.command()).unwrap();
        let kids=members(&proc.lines);
        assert!(proc.stop(),"Process::stop confirms the actual whole job");
        assert_members_gone(kids);
        assert!(!fixture.marker().exists(),"second stopped grandchild finished anyway");
    }
}

/// ACP's grace period is three seconds, and it signals only the process group.
/// Its reap lock prevents the delayed signal from reaching a reused PID.
pub(crate) fn watch_group(
    target: Signal,
    closed: Arc<AtomicBool>,
    reap_lock: Arc<Mutex<()>>,
    delay: Duration,
) {
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        let _guard = crate::invariants::gate(&reap_lock);
        if !closed.load(Ordering::Relaxed) {
            target.group();
        }
    });
}

/// Descendants of `root` from a `ps -axo pid=,ppid=` snapshot, deepest first.
/// Matches Electron `descendantsOf` in `terminal-host.ts` (BFS, then reverse).
pub fn descendants_of(snapshot: &str, root: u32) -> Vec<u32> {
    if root <= 1 {
        return Vec::new();
    }
    let mut children: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    for line in snapshot.lines() {
        let mut words = line.split_whitespace();
        let (Ok(pid), Ok(parent)) = (
            words.next().unwrap_or("").parse::<u32>(),
            words.next().unwrap_or("").parse::<u32>(),
        ) else {
            continue;
        };
        if pid <= 1 || parent < 1 {
            continue;
        }
        children.entry(parent).or_default().push(pid);
    }
    let mut owned = vec![root];
    let mut seen = std::collections::HashSet::from([root]);
    let mut i = 0;
    while i < owned.len() {
        if let Some(kids) = children.get(&owned[i]) {
            for &child in kids {
                if seen.insert(child) {
                    owned.push(child);
                }
            }
        }
        i += 1;
    }
    owned.into_iter().skip(1).rev().collect()
}

/// Descendants of `root` that are not in `root`'s process group, deepest first, from a `ps -axo pid=,ppid=,pgid=`
/// snapshot. Matches Electron `descendantsOutsideGroup` in `process-runner.ts`.
fn descendants_outside_group(snapshot: &str, root: u32) -> Vec<u32> {
    if root <= 1 {
        return Vec::new();
    }
    let mut children: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    let mut groups: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    for line in snapshot.lines() {
        let mut words = line.split_whitespace();
        let (Ok(pid), Ok(parent), Ok(pgid)) = (
            words.next().unwrap_or("").parse::<u32>(),
            words.next().unwrap_or("").parse::<u32>(),
            words.next().unwrap_or("").parse::<u32>(),
        ) else {
            continue;
        };
        if pid <= 1 || parent < 1 {
            continue;
        }
        children.entry(parent).or_default().push(pid);
        groups.insert(pid, pgid);
    }
    let mut owned = vec![root];
    let mut seen = std::collections::HashSet::from([root]);
    let mut i = 0;
    while i < owned.len() {
        if let Some(kids) = children.get(&owned[i]) {
            for &child in kids {
                if seen.insert(child) {
                    owned.push(child);
                }
            }
        }
        i += 1;
    }
    owned
        .into_iter()
        .skip(1)
        .filter(|pid| groups.get(pid).copied() != Some(root))
        .rev()
        .collect()
}

#[cfg(unix)]
fn read_descendants_outside_group(root: u32) -> Vec<u32> {
    if root <= 1 {
        return Vec::new();
    }
    Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid=,pgid="])
        .output()
        .map(|o| descendants_outside_group(&String::from_utf8_lossy(&o.stdout), root))
        .unwrap_or_default()
}

/// Whether an owned child has ended and is still waiting to be reaped. WNOWAIT leaves it waiting, so its number cannot
/// be given to another process before the caller has signaled its group.
#[cfg(unix)]
fn ended_unreaped(pid: u32) -> bool {
    ended_yet(pid) == Some(true)
}

/// Whether an owned child is certainly running. One somebody else reaped is no child of ours any more: the caller's own
/// wait has to say so.
#[cfg(unix)]
fn still_runs(pid: u32) -> bool {
    ended_yet(pid) == Some(false)
}

#[cfg(all(test, unix))]
thread_local! {
    static AFTER_THE_LOOK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(unix)]
fn ended_yet(pid: u32) -> Option<bool> {
    // SAFETY: siginfo is a C output struct, zeroed as waitid asks for when nothing has ended.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let asked = unsafe {
        libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT)
    };
    (asked == 0).then(|| unsafe { info.si_pid() } != 0)
}

/// Each of these processes that is still there, with the moment it began in `ps`'s own words.
#[cfg(unix)]
fn started_at(pids: &[u32]) -> Vec<(u32, String)> {
    if pids.is_empty() {
        return Vec::new();
    }
    let list = pids.iter().map(|pid| pid.to_string()).collect::<Vec<_>>().join(",");
    let Ok(said) = Command::new("/bin/ps").args(["-o", "pid=,lstart=", "-p", &list]).output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&said.stdout)
        .lines()
        .filter_map(|line| {
            let (pid, began) = line.trim().split_once(' ')?;
            Some((pid.parse().ok()?, began.trim().to_owned()))
        })
        .collect()
}

/// Terminal jobs may leave the shell's group. Snapshot parentage while the root is owned.
/// Descendants are signaled by exact PID only (never `kill(-child)`); the root gets the group.
pub fn end_terminal_tree(pid: u32) {
    if pid <= 1 {
        return;
    }
    if !release_terminal_tree(pid) {
        // Root: process group, then the process itself if the group is already gone (Electron fallback).
        kill_process(pid);
    }
}

/// The open PTY still owns the child handle. Snapshot its descendants before
/// ending the group, and use that handle if SIGKILL finds no process group.
#[cfg(unix)]
pub(crate) fn end_unix_terminal_with_fallback(pid: u32, fallback: impl FnOnce()) {
    let snapshot = Command::new("/bin/ps").args(["-axo", "pid=,ppid="]).output().ok();
    let snapshot = snapshot.filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned()).unwrap_or_default();
    signal_terminal_tree(pid, &snapshot, |target| {
        // Only descendant PIDs and the owned root group can reach this function.
        unsafe { libc::kill(target, libc::SIGKILL) == 0 }
    }, fallback);
}

#[cfg(unix)]
pub(crate) fn signal_terminal_tree(
    pid: u32, snapshot: &str, mut kill: impl FnMut(i32) -> bool, fallback: impl FnOnce(),
) {
    if pid <= 1 || pid > i32::MAX as u32 { return; }
    for child in descendants_of(snapshot, pid) {
        if let Ok(child) = i32::try_from(child) { kill(child); }
    }
    if !kill(-(pid as i32)) {
        fallback();
    }
}

/// [`end_terminal_tree`] that says whether the tree was released (runtime-adapters `releaseProcessTree`): false when
/// its parentage could not be read, so nothing was signaled and the caller ends the root itself.
pub fn release_terminal_tree(pid: u32) -> bool {
    if pid <= 1 {
        return false;
    }
    let Ok(snapshot) = Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid="])
        .output()
    else {
        return false;
    };
    for child in descendants_of(&String::from_utf8_lossy(&snapshot.stdout), pid) {
        #[cfg(unix)]
        unsafe {
            libc::kill(child as i32, libc::SIGKILL);
        }
    }
    // Root: process group, then the process itself if the group is already gone (Electron fallback).
    kill_process(pid);
    true
}

#[cfg(test)]
#[path = "split_characters_tests.rs"]
mod split_characters_tests;

#[cfg(all(test, unix))]
#[path = "process_reap_case_tests.rs"]
mod reap_case_tests;

#[cfg(test)]
mod ownership_rules_tests{
    use super::*;
    #[test]
    fn job250_assignment_precedes_resume_and_refusal_never_releases_a_child(){
        let order=std::cell::RefCell::new(vec![]);
        assign_then_resume(||{order.borrow_mut().push("assign");Ok(())},
            ||{order.borrow_mut().push("resume");Ok(())}).unwrap();
        assert_eq!(*order.borrow(),vec!["assign","resume"]);
        order.borrow_mut().clear();
        assert!(assign_then_resume(||{order.borrow_mut().push("assign");Err(io::Error::other("refused"))},
            ||{order.borrow_mut().push("resume");Ok(())}).is_err());
        assert_eq!(*order.borrow(),vec!["assign"]);
    }
    #[test]
    fn job250_root_exit_without_a_known_empty_job_is_not_confirmation(){
        assert_eq!(ended_only_when_job_empty(Some("root ended"),||Ok(true)).unwrap(),Some("root ended"));
        assert_eq!(ended_only_when_job_empty(Some("root ended"),||Ok(false)).unwrap(),None);
        assert!(ended_only_when_job_empty(Some("root ended"),||Err(io::Error::other("job unknown"))).is_err());
        assert_eq!(ended_only_when_job_empty::<u8>(None,||panic!("root still live")).unwrap(),None);
    }
    #[test]
    fn job250_startup_exit_unknown_is_not_an_ordinary_refusal(){
        let error=startup_error(io::Error::other("listener refused"),true);
        assert!(!startup_exit_unconfirmed(&error));
        assert_eq!(error.to_string(),"listener refused");
        let unknown=startup_error(io::Error::other("listener refused"),false);
        assert!(startup_exit_unconfirmed(&unknown));
        assert!(unknown.to_string().contains("did not confirm"));
    }
}

// The starts beside a conversation's own (a version, a list, GitHub's tool, Claude Code's own commands) ask a program that
// is still held open for writing again too: Linux answers "Text file busy", and the list or the answer was then missing.
#[cfg(all(test, unix))]
#[test]
fn the_starts_beside_a_conversation_wait_for_a_busy_program_too() {
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!("locust-busy-starts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("agent");
    std::fs::write(&program, "#!/bin/sh\necho here\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let while_busy = |start: &dyn Fn() -> String| {
        let held = std::fs::OpenOptions::new().append(true).open(&program).unwrap();
        let let_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(held);
        });
        let said = start();
        let_go.join().unwrap();
        said.trim().to_owned()
    };

    let own_command = while_busy(&|| super::claude::run_background_cli(Command::new(&program), &dir, &[]).stdout);
    let github = while_busy(&|| {
        crate::github_account::run_bounded(&mut Command::new(&program), Duration::from_secs(10)).stdout
    });
    let context = while_busy(&|| {
        let command = crate::claude_context::ContextCommand {
            program: program.to_string_lossy().into_owned(),
            args: Vec::new(),
            cwd: dir.clone(),
            env: Vec::new(),
        };
        crate::claude_context::run_claude_context(&command, &Default::default()).unwrap_or_else(|e| e)
    });
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!([own_command, github, context], ["here", "here", "here"]);
}
