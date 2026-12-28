//! Typed commands belong to the person; never pass through agent command guards.
use crate::runtime::process;
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::Instant,
};
pub const MODE_NOTE: &str = "Command mode. This runs in this folder. Escape leaves it.";
pub fn bang(text: &str) -> Option<&str> {
    text.strip_prefix('!').map(str::trim)
}
/// Escape leaves command mode and keeps what was typed after the mark (Electron `leaveCommandMode`).
pub fn leave_command_mode(text: &str) -> String {
    text.strip_prefix('!').unwrap_or(text).to_owned()
}
pub fn validate(command: &str, folder: Option<&Path>) -> Result<(), String> {
    if command.trim().is_empty() {
        return Err("Type a command after !. Nothing was run.".into());
    }
    if command.encode_utf16().count() > 16_000 {
        return Err("That command is too long. Nothing was run.".into());
    }
    if folder.is_none() {
        return Err("Choose a folder first. Nothing was run.".into());
    }
    Ok(())
}

/// Electron `omittedNote`: one sentence for both line and byte omissions.
pub fn omitted_note(omitted_lines: usize, omitted_bytes: usize) -> Option<String> {
    if omitted_lines == 0 && omitted_bytes == 0 {
        return None;
    }
    let mut parts = Vec::new();
    if omitted_lines > 0 {
        parts.push(format!(
            "{omitted_lines} {}",
            if omitted_lines == 1 { "line" } else { "lines" }
        ));
    }
    if omitted_bytes > 0 {
        parts.push(if omitted_bytes >= 1024 {
            format!(
                "{} KB",
                ((omitted_bytes as f64 / 1024.).round() as usize).max(1)
            )
        } else {
            format!("{omitted_bytes} bytes")
        });
    }
    Some(format!("Left out {} from the start.", parts.join(" and ")))
}
pub struct Running {
    child: crate::runtime::process::OwnedChild,
    raw: Arc<Mutex<Vec<u8>>>,
    dropped: Arc<std::sync::atomic::AtomicUsize>,
    done: Arc<std::sync::atomic::AtomicUsize>,
    wake: crate::terminal::Wake,
    reaped: bool,
    pub stopped: bool,
    began: Instant,
    /// How a stop releases everything the command started (own-command-host.ts:75 `release`).
    #[cfg(not(windows))]
    release: fn(u32) -> bool,
}
pub struct ResultRow {
    pub output: String,
    pub omitted: Option<String>,
    pub exit: Option<i32>,
    pub stopped: bool,
    pub elapsed: u64,
}
/// Arguments and optional standard input for running one `!` command in a shell (Electron `shared/own-commands.ts:251-256`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OneShot {
    pub args: Vec<String>,
    pub input: Option<String>,
}

/// One command in the terminal panel's shell: PowerShell reads it from stdin so quoting stays the person's.
pub fn one_shot(shell: &crate::terminal::TerminalShell, command: &str) -> OneShot {
    if shell.id == "pwsh" || shell.id == "powershell" {
        return OneShot {
            args: ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", "-"]
                .map(str::to_owned)
                .to_vec(),
            input: Some(command.to_owned()),
        };
    }
    if shell.id == "cmd" {
        return OneShot {
            args: ["/d", "/s", "/c", command].map(str::to_owned).to_vec(),
            input: None,
        };
    }
    if shell.id.starts_with("wsl:") {
        let mut args = shell.args.clone();
        args.extend(["--", "bash", "-lc", command].map(str::to_owned));
        return OneShot { args, input: None };
    }
    OneShot {
        args: vec!["-lc".to_owned(), command.to_owned()],
        input: None,
    }
}

impl Running {
    pub fn start(command: &str, folder: &Path) -> Result<Self, String> {
        Self::start_in(command, folder, &crate::terminal::check_policy, process::release_terminal_tree)
    }
    /// [`Running::start`] with its two seams (own-command-host.ts:70 `refusal`, :75 `release`): the organization's word
    /// on the terminal, asked before anything runs (:209), and how a stop releases the command's process tree.
    pub(crate) fn start_in(
        command: &str,
        folder: &Path,
        refusal: &dyn Fn() -> Result<(), String>,
        release: fn(u32) -> bool,
    ) -> Result<Self, String> {
        validate(command, Some(folder))?;
        refusal()?;
        let shell = crate::terminal::terminal_shells()
            .into_iter()
            .next()
            .ok_or_else(|| "There is no shell to run that in.".to_owned())?;
        Self::start_with_shell(&shell, command, folder, release)
    }
    fn start_with_shell(
        shell: &crate::terminal::TerminalShell,
        command: &str,
        folder: &Path,
        release: fn(u32) -> bool,
    ) -> Result<Self, String> {
        #[cfg(windows)]
        let _ = release;
        let shot = one_shot(shell, command);
        let mut cmd = Command::new(&shell.file);
        cmd.args(&shot.args).current_dir(folder);
        let stdin = if shot.input.is_some() { Stdio::piped() } else { Stdio::null() };
        let mut child =
            process::spawn(&mut cmd, stdin, Stdio::piped()).map_err(|e| e.to_string())?;
        if let Some(input) = shot.input
            && let Some(mut pipe) = child.stdin.take()
        {
            // Write on a separate thread so a large command cannot fill the pipe buffer before readers drain output.
            std::thread::spawn(move || {
                use std::io::Write;
                let _ = pipe.write_all(input.as_bytes());
            });
        }
        let raw = Arc::new(Mutex::new(Vec::new()));
        let dropped = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let done = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let wake = crate::terminal::Wake::default();
        for pipe in [
            child
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
            child
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let raw = raw.clone();
            let dropped = dropped.clone();
            let done = done.clone();
            let wake = wake.clone();
            std::thread::spawn(move || {
                let mut pipe = pipe;
                let mut buf = [0; 8192];
                while let Ok(n) = pipe.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let mut held = crate::invariants::lock(&raw);
                    held.extend_from_slice(&buf[..n]);
                    if held.len() > 1_000_000 {
                        let n = held.len() - 500_000;
                        held.drain(..n);
                        dropped.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                done.fetch_add(1, std::sync::atomic::Ordering::Release);
                wake.now();
            });
        }
        Ok(Self {
            child,
            raw,
            dropped,
            done,
            wake,
            reaped: false,
            stopped: false,
            began: Instant::now(),
            #[cfg(not(windows))]
            release,
        })
    }
    pub fn stop(&mut self) {
        if !self.reaped {
            self.stopped = true;
            // Everything the command started, then the shell itself only when that fails (own-command-host.ts:86-87):
            // `!npm run dev` kept its server after Stop when only the shell was killed (0.797).
            #[cfg(not(windows))]
            if !(self.release)(self.child.id()) {
                let _ = self.child.kill();
            }
            #[cfg(windows)]
            {let _=self.child.kill();}
        }
    }
    /// `wake` is called when the command's output ends. Look at it once after this: it may have ended before.
    pub fn wake_with(&self, wake: Arc<dyn Fn() + Send + Sync>) { self.wake.tell(wake); }
    /// Its output has ended and it has not been seen to end yet: worth another look soon.
    pub fn ending(&self) -> bool { !self.reaped && self.done.load(std::sync::atomic::Ordering::Acquire) >= 2 }
    pub fn poll(&mut self) -> Result<Option<ResultRow>, String> {
        if self.reaped || self.done.load(std::sync::atomic::Ordering::Acquire) < 2 {
            return Ok(None);
        }
        let Some(status) = self.child.try_wait().map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        self.reaped = true;
        let raw = crate::invariants::lock(&self.raw);
        let (output, lines, bytes) = cap(&String::from_utf8_lossy(&raw));
        let dropped = self.dropped.load(std::sync::atomic::Ordering::Relaxed);
        Ok(Some(ResultRow {
            output,
            omitted: omitted_note(lines, bytes.saturating_add(dropped)),
            exit: if self.stopped { None } else { status.code() },
            stopped: self.stopped,
            elapsed: self.began.elapsed().as_millis() as u64,
        }))
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        if !self.reaped {
            process::signal(&self.child).terminal();
            process::kill_owned_reap(&mut self.child);
        }
    }
}
pub const COMMAND_OUTPUT_MAX_LINES: usize = 200;
pub const COMMAND_OUTPUT_MAX_BYTES: usize = 32 * 1024;

/// Last 200 lines and last 32 KiB of those (Electron `capCommandOutput`).
/// Returns `(text, omitted_lines, omitted_bytes)` over the UTF-8 view of `raw`.
pub fn cap(raw: &str) -> (String, usize, usize) {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<_> = normalized.split('\n').collect();
    let mut count = lines.len().saturating_sub(COMMAND_OUTPUT_MAX_LINES);
    let mut text = lines[count..].join("\n");
    let mut bytes = normalized.len() - text.len();
    while text.len() > COMMAND_OUTPUT_MAX_BYTES {
        let drop = if let Some(i) = text.find('\n') {
            count += 1;
            i + 1
        } else {
            let mut n = text.len() - COMMAND_OUTPUT_MAX_BYTES;
            while !text.is_char_boundary(n) {
                n += 1;
            }
            n
        };
        bytes += drop;
        text.drain(..drop);
    }
    (text, count, bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bang_is_only_at_start_and_escape_keeps_words() {
        assert_eq!(bang("! echo hi"), Some("echo hi"));
        assert_eq!(bang(" !echo"), None);
        assert_eq!("!echo hi".strip_prefix('!'), Some("echo hi"));
    }
    #[test]
    fn bounds_and_exact_refusals() {
        assert_eq!(
            validate("", None).unwrap_err(),
            "Type a command after !. Nothing was run."
        );
        assert!(validate(&"x".repeat(16001), Some(Path::new("/"))).is_err());
        assert_eq!(
            validate("echo hi", None).unwrap_err(),
            "Choose a folder first. Nothing was run."
        );
    }
    #[test]
    fn output_tail_and_unicode() {
        let (text, lines, bytes) = cap(&(0..250).map(|n| format!("{n}\n")).collect::<String>());
        assert!(text.starts_with("51\n"));
        assert_eq!(lines, 51);
        assert!(bytes > 0);
        let note = omitted_note(lines, bytes).unwrap();
        assert!(note.starts_with("Left out 51 lines and "));
        assert!(note.ends_with(" from the start."));
        assert_eq!(note.matches("Left out").count(), 1);
        let (text, lines, bytes) = cap(&"é".repeat(20000));
        assert!(text.len() <= 32768);
        assert!(omitted_note(lines, bytes).is_some());
    }
    #[test]
    fn flood_bytes_merge_into_one_omitted_note() {
        // Electron: omittedNote(cappedLines, cappedBytes + streamDropped) — one sentence.
        let (text, lines, bytes) = cap(&(0..250).map(|n| format!("{n}\n")).collect::<String>());
        assert!(!text.is_empty());
        let note = omitted_note(lines, bytes + 1500).unwrap();
        assert!(note.starts_with("Left out 51 lines and "));
        assert!(note.ends_with(" from the start."));
        assert_eq!(note.matches("Left out").count(), 1);
        assert_eq!(
            omitted_note(0, 500).as_deref(),
            Some("Left out 500 bytes from the start.")
        );
        assert_eq!(
            omitted_note(0, 1024).as_deref(),
            Some("Left out 1 KB from the start.")
        );
    }
    #[test]
    fn command_runs_in_temp_folder_and_reports_exit() {
        let dir = std::env::temp_dir();
        let mut r = Running::start("printf own-command", &dir).unwrap();
        let until = Instant::now() + std::time::Duration::from_secs(3);
        loop {
            if let Some(result) = r.poll().unwrap() {
                assert_eq!(result.output, "own-command");
                assert_eq!(result.exit, Some(0));
                assert!(!result.stopped);
                break;
            }
            assert!(Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    // case: stops a command that is still running
    #[test]
    fn stop_kills_and_records_stopped_without_exit() {
        let dir = std::env::temp_dir();
        let marker = dir.join(format!("own-stop-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let mut r = Running::start(
            &format!("trap 'touch {}' TERM; sleep 60", marker.display()),
            &dir,
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        r.stop();
        let until = Instant::now() + std::time::Duration::from_secs(3);
        let result = loop {
            if let Some(result) = r.poll().unwrap() {
                break result;
            }
            assert!(Instant::now() < until, "stopped command did not finish");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert!(result.stopped);
        assert_eq!(result.exit, None);
        // SIGKILL from the tree end: the trap never runs and the sleep is gone.
        assert!(!marker.exists());
        let _ = std::fs::remove_file(&marker);
    }
    #[test]
    fn keeps_the_last_200_lines_and_says_how_many_were_left_out() {
        let lines = (1..=250)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (text, omitted_lines, omitted_bytes) = cap(&lines);
        assert_eq!(text.split('\n').count(), 200);
        assert!(text.starts_with("line 51\n"));
        assert!(text.ends_with("\nline 250"));
        assert_eq!(omitted_lines, 50);
        assert!(omitted_bytes > 0);
        let note = omitted_note(omitted_lines, omitted_bytes).expect("omitted note");
        assert!(note.contains("50 lines"));
        assert!(note.contains("from the start"));
    }
    #[test]
    fn keeps_the_last_32_kb_when_one_line_is_longer_than_that() {
        const MAX_BYTES: usize = 32 * 1024;
        let big = "x".repeat(MAX_BYTES + 4096);
        let (text, omitted_lines, omitted_bytes) = cap(&big);
        assert_eq!(text.len(), MAX_BYTES);
        assert_eq!(omitted_bytes, 4096);
        let note = omitted_note(omitted_lines, omitted_bytes).expect("omitted note");
        assert!(note.contains("KB"));
        assert!(note.contains("from the start"));
    }
    #[test]
    fn leaves_a_short_command_untouched() {
        let (text, omitted_lines, omitted_bytes) = cap("hello\n");
        assert_eq!(text, "hello\n");
        assert_eq!(omitted_lines, 0);
        assert_eq!(omitted_bytes, 0);
        assert_eq!(omitted_note(omitted_lines, omitted_bytes), None);
    }
    // Electron: apps/desktop/src/shared/a-command-file-becomes-a-prompt.test.ts:60-66.
    #[test]
    fn one_shot_matches_electron_for_each_shell() {
        let shell = |id: &str, args: &[&str]| crate::terminal::TerminalShell {
            id: id.into(),
            name: id.into(),
            file: std::path::PathBuf::from(id),
            args: args.iter().map(|s| (*s).to_owned()).collect(),
        };
        assert_eq!(
            one_shot(&shell("powershell", &["-NoLogo"]), "echo hello"),
            OneShot {
                args: ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", "-"].map(str::to_owned).to_vec(),
                input: Some("echo hello".into()),
            }
        );
        assert_eq!(
            one_shot(&shell("pwsh", &[]), "echo \"a & b\" '%PATH%'").input.as_deref(),
            Some("echo \"a & b\" '%PATH%'")
        );
        assert_eq!(
            one_shot(&shell("cmd", &[]), "echo hello"),
            OneShot {
                args: ["/d", "/s", "/c", "echo hello"].map(str::to_owned).to_vec(),
                input: None,
            }
        );
        assert_eq!(
            one_shot(&shell("git-bash", &["--login", "-i"]), "echo hello"),
            OneShot {
                args: ["-lc", "echo hello"].map(str::to_owned).to_vec(),
                input: None,
            }
        );
        assert_eq!(
            one_shot(&shell("wsl:Ubuntu", &["-d", "Ubuntu"]), "echo hello"),
            OneShot {
                args: ["-d", "Ubuntu", "--", "bash", "-lc", "echo hello"].map(str::to_owned).to_vec(),
                input: None,
            }
        );
        assert_eq!(
            one_shot(&shell("login", &["-l"]), "echo hello"),
            OneShot {
                args: ["-lc", "echo hello"].map(str::to_owned).to_vec(),
                input: None,
            }
        );
    }
}

#[cfg(test)]
#[path = "bang_folder_sweep_tests.rs"]
mod bang_folder_sweep_tests;

#[cfg(test)]
#[path = "a_bang_runs_in_the_conversations_folder_tests.rs"]
mod a_bang_runs_in_the_conversations_folder_tests;
