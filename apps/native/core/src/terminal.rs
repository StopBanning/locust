//! A real PTY with bounded ANSI state. The owner keeps the child unreaped until poll/drop.
#[cfg(not(windows))]
use crate::runtime::process;
use portable_pty::{CommandBuilder, MasterPty, PtySize};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

#[path = "terminal_frames.rs"]
mod terminal_frames;
#[path = "terminal_protocol.rs"]
mod terminal_protocol;
pub use terminal_protocol::{LiveParser, TerminalColors};
#[path = "terminal_mouse.rs"]
mod terminal_mouse;
pub use terminal_mouse::{MouseAction,MouseEncoding,MouseEvent,MouseMode,MouseModifiers,MouseProtocol};
use terminal_protocol::{InputPipe, Responses, Spoken};
#[cfg(test)]
use terminal_protocol::{test_protocol, MAX_PENDING_INPUT};
#[cfg(test)]
#[path = "terminal_protocol_tests.rs"]
mod terminal_protocol_tests;

/// A shell the terminal panel or `!` command can start (Electron `terminal-host.ts:9`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalShell {
    pub id: String,
    pub name: String,
    pub file: PathBuf,
    pub args: Vec<String>,
}

/// Distribution names from `reg.exe query ...\Lxss /s` output (Electron `terminal-host.ts:14-21`).
pub fn parse_wsl_distributions(output: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in output.lines() {
        let Some(rest) = line.trim_start().strip_prefix("DistributionName") else {
            continue;
        };
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let Some(rest) = rest.trim_start().strip_prefix("REG_SZ") else {
            continue;
        };
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let name = rest.trim();
        if !name.is_empty() && !names.iter().any(|seen| seen == name) {
            names.push(name.to_owned());
        }
    }
    names
}

/// One shell per installed WSL distribution, by name (Electron `terminal-host.ts:24-26`).
pub fn wsl_shells(names: &[String], file: &str) -> Vec<TerminalShell> {
    names
        .iter()
        .map(|name| TerminalShell {
            id: format!("wsl:{name}"),
            name: format!("{name} (WSL)"),
            file: PathBuf::from(file),
            args: vec!["-d".into(), name.clone()],
        })
        .collect()
}

fn windows_is_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || path.starts_with('\\')
        || path.starts_with('/')
}

fn windows_join(base: &str, parts: &[&str]) -> String {
    let mut joined = base.to_owned();
    for part in parts {
        if !joined.is_empty() && !joined.ends_with(['\\', '/']) {
            joined.push('\\');
        }
        joined.push_str(part);
    }
    let normalized = joined.replace('/', "\\");
    let (prefix, rest) = if let Some(after) = normalized.strip_prefix("\\\\") {
        let mut split = after.splitn(3, '\\');
        match (split.next(), split.next(), split.next()) {
            (Some(host), Some(share), tail) if !host.is_empty() && !share.is_empty() => {
                (format!("\\\\{host}\\{share}\\"), tail.unwrap_or(""))
            }
            _ => ("\\\\".to_owned(), after),
        }
    } else if normalized.len() >= 3
        && normalized.as_bytes()[0].is_ascii_alphabetic()
        && normalized.as_bytes()[1] == b':'
        && normalized.as_bytes()[2] == b'\\'
    {
        (normalized[..3].to_owned(), &normalized[3..])
    } else if let Some(after) = normalized.strip_prefix('\\') {
        ("\\".to_owned(), after)
    } else {
        (String::new(), normalized.as_str())
    };
    let mut stack: Vec<&str> = Vec::new();
    for seg in rest.split('\\') {
        match seg {
            "" | "." => {}
            ".." => {
                if !stack.is_empty() && stack.last() != Some(&"..") {
                    stack.pop();
                } else if prefix.is_empty() {
                    stack.push("..");
                }
            }
            other => stack.push(other),
        }
    }
    format!("{prefix}{}", stack.join("\\"))
}

fn on_path_windows(
    name: &str,
    env: &dyn Fn(&str) -> Option<String>,
    exists: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let path = env("PATH").or_else(|| env("Path")).unwrap_or_default();
    path.split(';')
        .map(|folder| windows_join(folder, &[name]))
        .find(|file| windows_is_absolute(file) && exists(file))
}

/// Fixed executables discovered by the host, in Electron's order (`terminal-host.ts:29-52`).
pub fn terminal_shells_with(
    platform: &str,
    env: &dyn Fn(&str) -> Option<String>,
    exists: &dyn Fn(&str) -> bool,
    read_wsl_registry: &dyn Fn(&str) -> Result<String, String>,
) -> Vec<TerminalShell> {
    if platform != "win32" {
        let file = env("SHELL")
            .filter(|p| p.starts_with('/') && exists(p))
            .unwrap_or_else(|| "/bin/sh".into());
        let name = Path::new(&file)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.clone());
        return vec![TerminalShell {
            id: "login".into(),
            name,
            file: PathBuf::from(file),
            args: vec!["-l".into()],
        }];
    }
    let windows = if exists("C:\\Windows\\System32") {
        "C:\\Windows".to_owned()
    } else {
        env("SystemRoot").unwrap_or_else(|| "C:\\Windows".to_owned())
    };
    let program_files = env("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".to_owned());
    let pwsh = on_path_windows("pwsh.exe", env, exists).or_else(|| {
        let candidate = windows_join(&program_files, &["PowerShell", "7", "pwsh.exe"]);
        exists(&candidate).then_some(candidate)
    });
    let git = on_path_windows("git.exe", env, exists);
    let mut bash_candidates = vec![windows_join(&program_files, &["Git", "bin", "bash.exe"])];
    if let Some(git) = git {
        bash_candidates.push(windows_join(&git, &["..", "..", "bin", "bash.exe"]));
    }
    let bash = bash_candidates.into_iter().find(|p| exists(p));
    // Query the registry through System32's reg.exe so nothing depends on wsl.exe's UTF-16 output.
    let reg_exe = windows_join(&windows, &["System32", "reg.exe"]);
    let distributions = read_wsl_registry(&reg_exe)
        .map(|out| parse_wsl_distributions(&out))
        .unwrap_or_default();
    let mut shells = Vec::new();
    if let Some(file) = pwsh
        && exists(&file)
    {
        shells.push(TerminalShell {
            id: "pwsh".into(),
            name: "PowerShell 7".into(),
            file: PathBuf::from(file),
            args: vec!["-NoLogo".into()],
        });
    }
    let powershell = windows_join(&windows, &["System32", "WindowsPowerShell", "v1.0", "powershell.exe"]);
    if exists(&powershell) {
        shells.push(TerminalShell {
            id: "powershell".into(),
            name: "Windows PowerShell".into(),
            file: PathBuf::from(powershell),
            args: vec!["-NoLogo".into()],
        });
    }
    let cmd = windows_join(&windows, &["System32", "cmd.exe"]);
    if exists(&cmd) {
        shells.push(TerminalShell {
            id: "cmd".into(),
            name: "Command Prompt".into(),
            file: PathBuf::from(cmd),
            args: Vec::new(),
        });
    }
    if let Some(file) = bash
        && exists(&file)
    {
        shells.push(TerminalShell {
            id: "git-bash".into(),
            name: "Git Bash".into(),
            file: PathBuf::from(file),
            args: vec!["--login".into(), "-i".into()],
        });
    }
    // A distribution in the registry is itself the evidence WSL can start it; no separate wsl.exe probe.
    shells.extend(wsl_shells(&distributions, &windows_join(&windows, &["System32", "wsl.exe"])));
    shells
}

#[cfg(windows)]
fn read_wsl_registry(reg_exe: &str) -> Result<String, String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::Duration;
    if cfg!(test) {
        return Err("no registry query in a test".into());
    }
    let mut child = Command::new(reg_exe)
        .args(["query", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss", "/s"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut out = child.stdout.take().ok_or("no stdout")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = (&mut out).take(1_000_000).read_to_end(&mut bytes);
        let _ = tx.send(bytes);
    });
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(bytes) => match child.wait() {
            Ok(status) if status.success() => Ok(String::from_utf8_lossy(&bytes).into_owned()),
            Ok(status) => Err(format!("reg.exe exited {:?}", status.code())),
            Err(e) => Err(e.to_string()),
        },
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            Err("reg.exe timed out".into())
        }
    }
}

#[cfg(not(windows))]
fn read_wsl_registry(_reg_exe: &str) -> Result<String, String> {
    Err("not windows".into())
}

/// The shells available on this computer, in Electron's order (`terminal-host.ts:29-52`).
pub fn terminal_shells() -> Vec<TerminalShell> {
    let platform = if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    terminal_shells_with(
        platform,
        &|k| std::env::var(k).ok(),
        &|p| {
            let path = Path::new(p);
            if cfg!(windows) { path.exists() } else { path.is_file() }
        },
        &read_wsl_registry,
    )
}

pub fn shell() -> PathBuf {
    terminal_shells()
        .into_iter()
        .next()
        .map(|s| s.file)
        .unwrap_or_else(|| {
            if cfg!(windows) {
                PathBuf::from("C:\\Windows\\System32\\cmd.exe")
            } else {
                PathBuf::from("/bin/sh")
            }
        })
}
/// How a terminal or a command tells the window it has something new. Nobody is told until the window says how.
#[derive(Clone, Default)]
pub(crate) struct Wake(Arc<std::sync::OnceLock<Arc<dyn Fn() + Send + Sync>>>);
impl Wake {
    pub(crate) fn tell(&self, wake: Arc<dyn Fn() + Send + Sync>) { let _ = self.0.set(wake); }
    pub(crate) fn now(&self) { if let Some(wake) = self.0.get() { wake(); } }
}

pub struct Terminal {
    pub folder: PathBuf,
    pub screen: Arc<Mutex<LiveParser>>,
    #[cfg(not(windows))]
    master: Box<dyn MasterPty + Send>,
    #[cfg(windows)]
    master: windows_pty::OwnedConsole,
    writer: InputPipe,
    spoken: Arc<Mutex<Spoken>>,
    colors: Arc<Mutex<TerminalColors>>,
    // Windows retains this actual portable-pty child until the tab closes;
    // its own wait/kill do not provide a signalled-handle receipt.
    #[cfg_attr(windows, allow(dead_code))]
    child: Box<dyn portable_pty::Child + Send + Sync>,
    eof: Arc<AtomicBool>,
    wake: Wake,
    watched: Arc<AtomicBool>,
    pub exit: Option<u32>,
    size: (u16, u16),
}
impl Terminal {
    pub fn open(folder: &Path, file: &Path, args: &[&str]) -> Result<Self, String> {
        Self::open_with_colors(folder,file,args,TerminalColors::default())
    }
    pub fn open_with_colors(folder:&Path,file:&Path,args:&[&str],colors:TerminalColors)->Result<Self,String>{
        Self::open_colored_unless(check_policy().err(),folder,file,args,colors)
    }
    /// Opens a shell unless `refused` says why not: the refusal, or a folder that is not one, comes before anything is
    /// spawned (Electron's terminal host refuses a direct request the same way).
    #[cfg(test)]
    pub(crate) fn open_unless(refused: Option<String>, folder: &Path, file: &Path, args: &[&str]) -> Result<Self, String> {
        Self::open_colored_unless(refused,folder,file,args,TerminalColors::default())
    }
    fn open_colored_unless(refused: Option<String>, folder: &Path, file: &Path, args: &[&str], colors: TerminalColors) -> Result<Self, String> {
        if let Some(refused) = refused {
            return Err(refused);
        }
        if !folder.is_absolute() || !folder.is_dir() {
            return Err("Choose a project folder first. Your terminals are unchanged.".into());
        }
        let pair = portable_pty::native_pty_system()
            .openpty(size(80, 24))
            .map_err(|e| e.to_string())?;
        // Acquire handles before starting, so a failed setup cannot orphan a shell.
        let reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let mut cmd = CommandBuilder::new(file);
        cmd.args(args);
        cmd.cwd(folder);
        cmd.env("TERM", "xterm-256color");
        let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let writer=InputPipe::start(writer);
        let responses=Responses::new(writer.clone(),colors);
        let colors=responses.colors();
        let parser = LiveParser::new(responses);
        let spoken = parser.spoken();
        let screen=Arc::new(Mutex::new(parser));
        let drawn = screen.clone();
        let eof = Arc::new(AtomicBool::new(false));
        let ended = eof.clone();
        let ending_writer=writer.clone();
        let wake = Wake::default();
        let watched = Arc::new(AtomicBool::new(false));
        let (new_output, seen, at_end) = (wake.clone(), watched.clone(), wake.clone());
        drive_frames(reader, drawn, |parser, bytes| parser.process(bytes), move || {
            if seen.load(Ordering::Acquire) { new_output.now(); }
        }, move || {
            ending_writer.close();
            ended.store(true, Ordering::Release);
            at_end.now();
        });
        #[cfg(not(windows))]
        let master = pair.master;
        #[cfg(windows)]
        let master = windows_pty::OwnedConsole::start(pair.master, &*child, writer.clone())?;
        Ok(Self {
            folder: folder.into(),
            screen,
            master,
            writer,
            spoken,
            colors,
            child,
            eof,
            wake,
            watched,
            exit: None,
            size: (80, 24),
        })
    }
    pub fn set_colors(&self, colors: TerminalColors) {
        *crate::invariants::lock(&self.colors)=colors;
    }
    pub fn input(&mut self, bytes: &[u8]) -> Result<(), String> {
        if !self.live() { return Ok(()); }
        self.writer.input(bytes)
    }
    /// Keyboard/paste echo is expected, never itself announced. Mouse reports
    /// continue through input(), without changing an announcement.
    pub fn key_input(&mut self, bytes: &[u8], echo: &str) -> Result<(), String> {
        if !self.live() { return Ok(()); }
        terminal_protocol::send_key(&self.spoken, &self.writer, bytes, echo)
    }
    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<(), String> {
        if !self.live() { return Ok(()); }
        let cols = cols.clamp(2, 400);
        let rows = rows.clamp(2, 200);
        if self.size != (cols, rows) {
            #[cfg(not(windows))]
            self.master.resize(size(cols, rows)).map_err(|e| e.to_string())?;
            #[cfg(windows)]
            self.master.resize(size(cols, rows))?;
            crate::invariants::lock(&self.screen).set_size(nz(rows), nz(cols));
            self.size = (cols, rows);
        }
        Ok(())
    }
    /// `wake` is called for output while the terminal is watched, and always when its shell ends.
    pub fn wake_with(&self, wake: Arc<dyn Fn() + Send + Sync>) { self.wake.tell(wake); }
    /// Whether the window shows this terminal now. Read its screen after this: what came before is there, and what comes
    /// later wakes.
    pub fn watch(&self, shown: bool) { self.watched.store(shown, Ordering::Release); }
    /// Its output has ended and its shell has not been seen to end yet: worth another look soon.
    pub fn ending(&self) -> bool { self.exit.is_none() && self.eof.load(Ordering::Acquire) }
    fn live(&self) -> bool {
        self.exit.is_none() && !self.eof.load(Ordering::Acquire)
    }
    pub fn poll(&mut self) -> Result<(), String> {
        if self.exit.is_none() && self.eof.load(Ordering::Acquire) {
            #[cfg(not(windows))]
            { self.exit = self.child.try_wait().map_err(|e| e.to_string())?.map(|status| status.exit_code()); }
            #[cfg(windows)]
            { self.exit = self.master.exit()?; }
        }
        Ok(())
    }
}
fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        self.writer.close();
        #[cfg(windows)]
        self.master.stop();
        #[cfg(not(windows))]
        if self.exit.is_none() {
            if let Some(pid) = self.child.process_id() {
                #[cfg(unix)]
                process::end_unix_terminal_with_fallback(pid, || { let _ = self.child.kill(); });
                #[cfg(not(any(unix,windows)))]
                { process::end_terminal_tree(pid); let _ = self.child.kill(); }
            } else {
                let _ = self.child.kill();
            }
            let _ = self.child.wait();
        }
    }
}
// ConPTY keeps its output handle open as long as the pseudo-console lives.
// A shell exit must close the console, but ClosePseudoConsole can wait for
// final output to be drained. Keep that operation on an owner worker, with
// the independent reader already running. Never infer termination from
// GetExitCodeProcess while the actual process handle is still unsignalled.
#[cfg(windows)]
mod windows_pty {
    use super::*;
    use std::{io, os::windows::io::{AsRawHandle, BorrowedHandle, OwnedHandle, RawHandle}};
    #[link(name="kernel32")]
    unsafe extern "system" {
        fn WaitForSingleObject(handle: RawHandle, millis: u32) -> u32;
        fn GetExitCodeProcess(handle: RawHandle, status: *mut u32) -> i32;
        fn TerminateProcess(handle: RawHandle, status: u32) -> i32;
    }
    type Master = Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>;
    pub(super) struct OwnedConsole {
        master: Master,
        handle: Arc<OwnedHandle>,
    }
    fn ended(handle: RawHandle, millis: u32) -> io::Result<bool> {
        match unsafe { WaitForSingleObject(handle, millis) } {
            0 => Ok(true),
            258 => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }
    fn close(master: &Master) {
        // Do not hold the resize lock while closing the pseudo-console.
        let master = crate::invariants::lock(master).take();
        drop(master);
    }
    impl OwnedConsole {
        pub(super) fn start(master: Box<dyn MasterPty + Send>, child: &dyn portable_pty::Child, writer: InputPipe) -> Result<Self, String> {
            let raw = child.as_raw_handle().ok_or("The terminal process could not be held.")?;
            // The child still owns this process handle; duplication never
            // opens a PID and cannot accidentally own a different process.
            let handle = match unsafe { BorrowedHandle::borrow_raw(raw) }.try_clone_to_owned() {
                Ok(handle) => Arc::new(handle),
                Err(_) => {
                    writer.close();
                    let _ = unsafe { TerminateProcess(raw, 1) };
                    let _ = ended(raw, 3000);
                    return Err("The terminal process could not be held.".into());
                }
            };
            let master = Arc::new(Mutex::new(Some(master)));
            let closing = master.clone();
            let waiting = handle.clone();
            std::thread::spawn(move || {
                // Wait on the exact held process, not on the output pipe.
                // Closing the console lets the independent reader see the
                // final VT data and EOF and release the input writer.
                if matches!(ended(waiting.as_raw_handle(), u32::MAX), Ok(true)) {
                    writer.close();
                    close(&closing);
                }
            });
            Ok(Self { master, handle })
        }
        pub(super) fn resize(&self, size: PtySize) -> Result<(), String> {
            if let Some(master) = crate::invariants::lock(&self.master).as_ref() {
                master.resize(size).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        pub(super) fn exit(&self) -> Result<Option<u32>, String> {
            let raw = self.handle.as_raw_handle();
            if !ended(raw, 0).map_err(|e| e.to_string())? { return Ok(None); }
            let mut status = 0;
            if unsafe { GetExitCodeProcess(raw, &mut status) } == 0 {
                return Err(io::Error::last_os_error().to_string());
            }
            Ok(Some(status))
        }
        pub(super) fn stop(&self) {
            let raw = self.handle.as_raw_handle();
            if !matches!(ended(raw, 0), Ok(true)) {
                let _ = unsafe { TerminateProcess(raw, 1) };
                // The caller (the app's close worker) must not report a
                // root reaped just because an exit code has appeared.
                if !matches!(ended(raw, 3000), Ok(true)) {
                    // Closing the actual console also ends its attached
                    // clients. Never hold up the caller on console I/O.
                    let master = self.master.clone();
                    std::thread::spawn(move || close(&master));
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "a_terminal_belongs_to_the_person_tests.rs"]
mod a_terminal_belongs_to_the_person_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pty_printf_ansi_and_exit() {
        let dir = std::env::temp_dir();
        #[cfg(not(windows))]
        let (program, script) = ("/bin/sh", r"printf '\033[31mhello\033[0m\n'");
        #[cfg(windows)]
        let (program, script) = ("python3", r"import ctypes, sys; from ctypes import wintypes; k=ctypes.windll.kernel32; k.GetStdHandle.restype=wintypes.HANDLE; k.GetConsoleMode.argtypes=(wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)); k.SetConsoleMode.argtypes=(wintypes.HANDLE, wintypes.DWORD); h=k.GetStdHandle(-11); mode=wintypes.DWORD(); assert k.GetConsoleMode(h, ctypes.byref(mode)); assert k.SetConsoleMode(h, mode.value | 4); sys.stdout.buffer.write(b'\x1b[31mhello\x1b[0m\n'); sys.stdout.buffer.flush()");
        let mut terminal = Terminal::open(&dir, Path::new(program), &["-c", script]).unwrap();
        terminal.resize(40, 10).unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while terminal.exit.is_none() {
            terminal.poll().unwrap();
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let parser = crate::invariants::lock(&terminal.screen);
        assert!(parser.screen().contents().contains("hello"));
        assert_eq!(
            parser.screen().cell(0, 0).unwrap().fgcolor(),
            vt100::Color::Idx(1)
        );
        assert_eq!(terminal.exit, Some(0));
    }
    /// The writer waits for keys on a thread of its own, so a program that ended has to let it go: nothing else would
    /// while its tab stays open.
    #[test]
    fn a_program_that_ends_lets_its_writer_go() {
        #[cfg(not(windows))]
        let (program, script) = ("/bin/sh", "exit 0");
        #[cfg(windows)]
        let (program, script) = ("python3", "raise SystemExit(0)");
        let terminal = Terminal::open(&std::env::temp_dir(), Path::new(program), &["-c", script]).unwrap();
        crate::load_waits::wait_for("the program to end", || terminal.eof.load(Ordering::Acquire));
        assert_eq!(terminal.writer.input(b"x").unwrap_err(), "The terminal is closed. Those keys were not sent.");
    }
    #[cfg(windows)]
    #[test]
    fn job252_pty_signalled_exit_259_still_drains_its_last_output() {
        // Use a marker argument rather than changing the test program's
        // environment for its other concurrently running terminals.
        // The test executable accepts --skip, so the child identifies itself
        // from the marker in its own arguments, not a process-global hook.
        // See job252_pty_exit_259_peer below.
        let exe = std::env::current_exe().unwrap();
        let mut terminal = Terminal::open(&std::env::temp_dir(), &exe, &[
            "--exact", "terminal::tests::job252_pty_exit_259_peer",
            "--nocapture", "--skip", "job252-pty-child"
        ]).unwrap();
        crate::load_waits::wait_for("the final pseudo-console output", || terminal.eof.load(Ordering::Acquire));
        assert_eq!(terminal.writer.input(b"x").unwrap_err(), "The terminal is closed. Those keys were not sent.");
        assert!(crate::invariants::lock(&terminal.screen).screen().contents().contains("job252-final-output"));
        terminal.poll().unwrap();
        assert_eq!(terminal.exit, Some(259), "STILL_ACTIVE is a possible real exit code, not a lifetime test");
    }

    #[cfg(windows)]
    #[test]
    fn job252_pty_exit_259_peer() {
        if !std::env::args_os().any(|arg| arg == "job252-pty-child") { return; }
        use std::io::Write;
        println!("job252-final-output");
        std::io::stdout().flush().unwrap();
        std::process::exit(259);
    }

    #[test]
    fn ansi_overwrite_unicode_and_scrollback() {
        let mut p = parser(2, 10);
        p.process(b"old\rnew\r\nnext\r\nlast");
        assert_eq!(p.screen().contents(), "next\nlast");
        p.screen_mut().set_scrollback(1);
        assert_eq!(p.screen().contents(), "new\nnext");
        p.screen_mut().set_scrollback(0);
        p.process("\x1b[2J\x1b[Hé".as_bytes());
        assert_eq!(p.screen().cell(0, 0).unwrap().contents(), "é");
    }
    #[test]
    fn ansi_hostile_sequences_do_not_panic() {
        let mut p = parser(24, 80);
        for seq in [
            &b"\x1b]0;title with \x07 BEL"[..],
            &b"\x1b]0;unterminated osc"[..],
            &b"\x1b[999999H\x1b[999999;999999H"[..],
            &b"\x1b[38;2;255;0;0mrgb\x1b[0m"[..],
            &b"\x1b[48;5;255mx\x1b[0m"[..],
            &b"\x1b["[..],
            &b"\x1b[?1049h\x1b[?1049l"[..],
            &b"\x1b[?2004h\x1b[200~\x1b[201~\x1b[?2004l"[..],
            &b"\0\0\0"[..],
            &[0xff, 0xfe, 0xfd][..],
            &b"\x1b[3J\x1b[H\x1b[2J"[..],
            &b"\x1b(B\x1b)0\x0en\x0f"[..],
            &b"\x1b[6n\x1b[c\x1b[>c"[..],
        ] {
            p.process(seq);
        }
        let mut flood = vec![0x1b, b'['];
        flood.extend(std::iter::repeat_n(b';', 4096));
        flood.extend(b"0m\x1b[0m".iter().copied().cycle().take(10_000));
        p.process(&flood);
        let _ = p.screen().contents();
        let _ = p.screen().cursor_position();
        let _ = p.screen().size();
    }
    #[test]
    fn drop_kills_and_reaps_pty_shell() {
        let dir = std::env::temp_dir();
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let marker = dir.join(format!("pty-drop-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_file(&marker);
        let start = std::time::Instant::now();
        #[cfg(not(windows))]
        let terminal = Terminal::open(&dir, Path::new("/bin/sh"), &["-c", "echo $$ > \"$1\"; exec sleep 120", "marker", marker.to_str().unwrap()]).unwrap();
        #[cfg(windows)]
        let terminal = Terminal::open(&dir, Path::new("python3"), &["-c", "import os, pathlib, sys, time; pathlib.Path(sys.argv[1]).write_text(str(os.getpid())); time.sleep(120)", marker.to_str().unwrap()]).unwrap();
        // The shell writes its pid once it is scheduled: two seconds was not always enough on a loaded machine.
        let mut pid = 0;
        crate::load_waits::wait_for("the pty shell to publish its pid", || {
            pid = std::fs::read_to_string(&marker).ok().and_then(|body| body.trim().parse().ok()).unwrap_or(0);
            pid != 0
        });
        #[cfg(windows)]
        let held = {
            use std::os::windows::io::{FromRawHandle, OwnedHandle};
            #[link(name="kernel32")]
            unsafe extern "system" { fn OpenProcess(access: u32, inherit: i32, pid: u32) -> std::os::windows::io::RawHandle; }
            assert_eq!(terminal.child.process_id(), Some(pid));
            let handle = unsafe { OpenProcess(0x0010_0000, 0, pid) }; // SYNCHRONIZE
            assert!(!handle.is_null(), "hold the actual PTY child before dropping it");
            unsafe { OwnedHandle::from_raw_handle(handle) }
        };
        // Drop kills the shell and waits for it, so it is gone the moment drop returns: no wait here.
        drop(terminal);
        crate::load_waits::note_time("drop_kills_and_reaps_pty_shell", start.elapsed());
        #[cfg(not(windows))]
        let listed = std::process::Command::new("/bin/ps")
            .args(["-p", &pid.to_string(), "-o", "pid="])
            .output()
            .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
            .unwrap_or(true);
        #[cfg(windows)]
        let listed = {
            use std::os::windows::io::AsRawHandle;
            #[link(name="kernel32")]
            unsafe extern "system" { fn WaitForSingleObject(handle: std::os::windows::io::RawHandle, timeout: u32) -> u32; }
            // A retained handle cannot refer to a later process with the same PID.
            unsafe { WaitForSingleObject(held.as_raw_handle(), 0) != 0 }
        };
        let _ = std::fs::remove_file(&marker);
        assert!(!listed, "pty shell {pid} still listed after drop");
    }

    #[test]
    fn a_panicking_parser_costs_only_that_chunk_not_the_terminal() {
        use std::{collections::VecDeque, sync::mpsc};

        struct Feed(mpsc::Receiver<&'static [u8]>, VecDeque<u8>);
        impl std::io::Read for Feed {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.1.is_empty() {
                    let Ok(next) = self.0.recv() else { return Ok(0); };
                    self.1.extend(next);
                }
                let n = self.1.len().min(buf.len());
                for (i, b) in self.1.drain(..n).enumerate() {
                    buf[i] = b;
                }
                Ok(n)
            }
        }

        struct FlakyParser {
            inner: vt100::Parser,
            panicked: bool,
        }

        let screen = Arc::new(Mutex::new(FlakyParser {
            inner: parser(24, 80),
            panicked: false,
        }));
        let (feed_tx, feed_rx) = mpsc::channel();
        let (seen_tx, seen_rx) = mpsc::channel();
        let (eof_tx, eof_rx) = mpsc::channel();
        let wait = std::time::Duration::from_secs(3);

        drive_frames(
            Feed(feed_rx, VecDeque::new()),
            screen.clone(),
            move |p, bytes| {
                if !p.panicked && bytes == b"bad" {
                    p.panicked = true;
                    let _ = seen_tx.send("panicking");
                    panic!("bad terminal escape sequence");
                }
                p.inner.process(bytes);
                let _ = seen_tx.send("applied");
            },
            || {},
            move || {
                let _ = eof_tx.send(());
            },
        );

        feed_tx.send(b"before ").unwrap();
        assert_eq!(seen_rx.recv_timeout(wait).unwrap(), "applied");

        feed_tx.send(b"bad").unwrap();
        assert_eq!(seen_rx.recv_timeout(wait).unwrap(), "panicking");

        feed_tx.send(b"after").unwrap();
        assert_eq!(
            seen_rx.recv_timeout(wait).unwrap(),
            "applied",
            "later frame must apply after one panicking chunk instead of panicking on a poisoned lock"
        );
        drop(feed_tx);
        eof_rx.recv_timeout(wait).unwrap();

        let guard = crate::invariants::lock(&screen);
        let text = guard.inner.screen().contents();
        assert!(text.contains("before "), "text before bad chunk stayed: {text:?}");
        assert!(text.contains("after"), "text after bad chunk rendered: {text:?}");
    }
}

fn drive_frames<P: Send + 'static>(
    reader: impl std::io::Read + Send + 'static,
    screen: Arc<Mutex<P>>,
    mut process: impl FnMut(&mut P, &[u8]) + Send + 'static,
    after: impl Fn() + Send + 'static,
    on_eof: impl FnOnce() + Send + 'static,
) {
    terminal_frames::read(reader, move |bytes| {
        // Catch a parser panic while the guard is still alive so dropping it does not poison `screen`
        // for later frames, resize, or window paint.
        let mut guard = screen.lock().unwrap_or_else(|poisoned| {
            screen.clear_poison();
            poisoned.into_inner()
        });
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            process(&mut *guard, bytes);
        }));
        drop(guard);
        after();
    }, on_eof);
}

pub fn nz(n: u16) -> std::num::NonZeroU16 {
    std::num::NonZeroU16::new(n).unwrap_or(std::num::NonZeroU16::MIN)
}
pub fn parser(rows: u16, cols: u16) -> vt100::Parser {
    vt100::Parser::new(nz(rows), nz(cols), 10_000)
}

/// Whether the organization lets a terminal open, read from the machine's policy file each time it is asked
/// (`policyTerminalRefusal` over Electron's policy reader): refused, in words, when the terminal is off, when the policy
/// limits agents, models, spend or modes a shell cannot enforce, or when the policy cannot be used.
pub fn check_policy() -> Result<(), String> {
    let state = crate::org_policy::read_machine_policy(
        &|key| std::env::var(key).ok(),
        &|p| std::fs::read(p),
        &mut |_| {},
    );
    match crate::org_policy::terminal_refusal(Some(&state)) {
        Some(refused) => Err(refused),
        None => Ok(()),
    }
}

/// [`check_policy`] over an explicit platform, environment, Windows common data lookup, and file reader.
pub fn check_policy_with(
    options: &crate::org_policy::PolicyOptions,
    read: &dyn Fn(&str) -> std::io::Result<Vec<u8>>,
) -> Result<(), String> {
    let state = crate::org_policy::read_organization_policy(options, read, &mut |_| {});
    match crate::org_policy::terminal_refusal(Some(&state)) {
        Some(refused) => Err(refused),
        None => Ok(()),
    }
}

/// [`check_policy`] over the policy file at `path`.
#[cfg(test)]
pub(crate) fn check_policy_at(path: &str) -> Result<(), String> {
    let state = crate::org_policy::read_policy(path, &|p| std::fs::read(p), &mut |_| {});
    match crate::org_policy::terminal_refusal(Some(&state)) {
        Some(refused) => Err(refused),
        None => Ok(()),
    }
}

/// Which conversation or teammate a terminal opens for (Electron `TerminalContext`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalContext {
    pub mission_id: Option<String>,
    pub teammate_id: Option<String>,
}

/// A teammate as the terminal's folder needs it: its id, its own folder if it has one, and whether it works in a
/// worktree of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalTeammate {
    pub teammate_id: String,
    pub folder: Option<String>,
    pub worktree: bool,
}

/// What the host knows, handed in (Electron `terminalFolder`'s options).
pub struct TerminalFolderFacts<'a> {
    pub current: &'a dyn Fn() -> Option<String>,
    /// A conversation's workspace id, or `None` for a conversation Locust does not know.
    pub mission: &'a dyn Fn(&str) -> Option<String>,
    pub folder_of: &'a dyn Fn(&str) -> Option<String>,
    pub owner_of: &'a dyn Fn(&str) -> Option<String>,
    pub teammates: &'a dyn Fn() -> Vec<TerminalTeammate>,
    /// The worktrees under a folder: each one's teammate and path.
    pub trees: &'a dyn Fn(&str) -> Vec<(String, String)>,
}

/// The folder a terminal opens in, resolved from Locust's own state, never guessed (Electron `terminalFolder`): the
/// current project before a first message, a conversation's workspace afterwards, the teammate's own folder when it has
/// one, and its worktree when it works in one; an unknown conversation, teammate or worktree is `None`. A worktree is
/// never made just to open a shell.
pub fn terminal_folder(context: &TerminalContext, facts: &TerminalFolderFacts) -> Option<String> {
    let mut folder = (facts.current)();
    let mut owner = context.teammate_id.clone();
    if let Some(mission_id) = &context.mission_id {
        let workspace = (facts.mission)(mission_id)?;
        folder = (facts.folder_of)(&workspace);
        owner = (facts.owner_of)(mission_id);
    }
    let teammate = match &owner {
        Some(owner) => Some((facts.teammates)().into_iter().find(|one| &one.teammate_id == owner)?),
        None => None,
    };
    let root = teammate.as_ref().and_then(|t| t.folder.clone()).or(folder)?;
    let Some(teammate) = teammate.filter(|t| t.worktree) else {
        return Some(root);
    };
    (facts.trees)(&root).into_iter().find(|(id, _)| *id == teammate.teammate_id).map(|(_, path)| path)
}
