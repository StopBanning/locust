//! Runtime escape hatch on macOS, and read-only transcript parsing.
use serde_json::Value;
use std::path::Path;
/// The words that resume `id` in `runtime`'s own interface, or `None` where there are none (Electron `resumeArgsFor`).
pub fn resume_args(runtime: &str, id: &str) -> Option<Vec<String>> {
    if !is_resumable_session_id(id) {
        return None;
    }
    Some(match runtime {
        "codex" | "muse" => vec!["resume".into(), id.into()],
        "claude" => vec!["--resume".into(), id.into()],
        "copilot" | "cursor" => vec![format!("--resume={id}")],
        "opencode" => vec!["--session".into(), id.into()],
        "antigravity" => vec!["--conversation".into(), id.into()],
        _ => return None,
    })
}
/// The same saved setting when the window reopens the conversation in the runtime's own terminal.
pub fn conversation_resume_args(
    runtime: &str, session: &str, program: &Path, store: &crate::store::Store, tip: &str,
) -> Option<Vec<String>> {
    use crate::auto_compact::{self, Level};
    let mut args = resume_args(runtime, session)?;
    if auto_compact::supported(runtime) && let Some(level) = auto_compact::saved(store, tip) {
        match (runtime, level) {
            ("claude", level) if auto_compact::claude_supports(program) => args.extend(auto_compact::claude_flags(level)),
            ("codex", Level::Tokens(n)) => {
                args.splice(..0, ["-c".to_owned(), format!("model_auto_compact_token_limit={n}")]);
            }
            _ => {}
        }
    }
    Some(args)
}

/// A session id as the runtimes write them: UUIDs, `ses_...`, names. Never an option, never a shell word (Electron
/// `isResumableSessionId`).
pub fn is_resumable_session_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 200
        && bytes[0].is_ascii_alphanumeric()
        && bytes.iter().all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(b))
}

/// The program discovery found for a runtime, as Electron's locator hands it over (`ExecutableLaunch`): the file it
/// starts, the words before the runtime's own (a Node script, or `cmd.exe`'s `/d /s /c <launcher>`), and the
/// environment a CLI run under Locust's own Node needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalLaunch {
    pub command_name: String,
    pub executable_path: String,
    pub prefix_args: Vec<String>,
    pub env: Option<Vec<(String, String)>>,
}

/// The program a terminal starts, and its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalProgram {
    pub file: String,
    pub args: Vec<String>,
}

/// The program a terminal should start (Electron `terminalProgram`): a `.cmd` launcher the locator runs as
/// `cmd.exe /d /s /c <launcher>` is started as the launcher itself, since a terminal runs a batch file through cmd on
/// its own, and wrapping it again only adds a layer of quoting to get wrong.
pub fn terminal_program(launch: &TerminalLaunch, args: &[String]) -> TerminalProgram {
    let lower = launch.executable_path.to_ascii_lowercase();
    let is_cmd = lower == "cmd.exe" || lower.ends_with("\\cmd.exe") || lower.ends_with("/cmd.exe");
    let prefix = &launch.prefix_args;
    match prefix.get(3) {
        Some(launcher) if is_cmd && prefix[0] == "/d" && prefix[1] == "/s" && prefix[2] == "/c" => TerminalProgram {
            file: launcher.clone(),
            args: prefix[4..].iter().chain(args).cloned().collect(),
        },
        _ => TerminalProgram { file: launch.executable_path.clone(), args: prefix.iter().chain(args).cloned().collect() },
    }
}

/// Windows Terminal's command line, or `None` when it cannot carry this one (Electron `windowsTerminalArgs`): the one
/// thing wt reads for itself is `;`, which separates its own commands, so a line with one goes to the console window.
pub fn windows_terminal_args(program: &TerminalProgram, cwd: &str, title: &str) -> Option<Vec<String>> {
    if std::iter::once(&program.file).chain(&program.args).any(|part| part.contains(';')) || cwd.contains(';') || title.contains(';') {
        return None;
    }
    let mut args: Vec<String> = ["-w", "new", "new-tab", "--title", title, "-d", cwd].map(str::to_owned).to_vec();
    args.push(program.file.clone());
    args.extend(program.args.iter().cloned());
    Some(args)
}

/// The sign-in window's cmd.exe line (Electron `consoleCommandLine`): `/d /k ""<path>" <args>"`.
pub fn console_command_line(path: &str, args: &[String]) -> String {
    let tail = if args.is_empty() { String::new() } else { format!(" {}", args.join(" ")) };
    format!("/d /k \"\"{path}\"{tail}\"")
}

/// The console window's cmd.exe line (Electron `consoleLine`): every word quoted but the checked session words.
pub fn console_line(program: &TerminalProgram, resume_args: &[String]) -> String {
    let leading = program.args.len().saturating_sub(resume_args.len());
    let words: Vec<String> =
        program.args[..leading].iter().map(|part| format!("\"{part}\"")).chain(resume_args.iter().cloned()).collect();
    console_command_line(&program.file, &words)
}

/// One conversation, ready for a terminal (Electron `TerminalRequest`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalRequest {
    pub runtime: String,
    pub session_id: String,
    pub cwd: String,
    pub launch: TerminalLaunch,
    /// The window's title: whose conversation, on what.
    pub title: String,
}

/// What a terminal is asked to start with (the options Electron hands `spawn`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalSpawn {
    pub file: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub detached: bool,
    pub windows_hide: bool,
    pub windows_verbatim_arguments: bool,
    /// The launch's own environment, over Locust's, when it carries one.
    pub env: Option<Vec<(String, String)>>,
}

/// Opens `request` in a terminal on Windows (Electron `openInTerminal`): Windows Terminal when it starts, else a console
/// window of its own; a launch carrying Locust's own environment goes straight to the console window, since a running
/// wt would start the tab in its environment, not this one. `spawn` starts a program and says whether it started.
/// Answers where it opened, or why it did not. macOS opens through [`open_with_env`].
pub fn open_in_terminal_with(
    request: &TerminalRequest,
    platform: &str,
    local_app_data: Option<&str>,
    spawn: &mut dyn FnMut(&TerminalSpawn) -> Result<(), String>,
) -> Result<&'static str, String> {
    if platform != "win32" {
        return Err("Opening a conversation in a terminal works on Windows, macOS and Linux.".into());
    }
    let Some(resume) = resume_args(&request.runtime, &request.session_id) else {
        return Err("This conversation has no session its runtime can resume in a terminal.".into());
    };
    let program = terminal_program(&request.launch, &resume);
    if let (None, Some(args)) = (&request.launch.env, windows_terminal_args(&program, &request.cwd, &request.title)) {
        let wt = match local_app_data {
            Some(local) => format!("{}\\Microsoft\\WindowsApps\\wt.exe", local.trim_end_matches(['\\', '/'])),
            None => "wt.exe".to_owned(),
        };
        let ask = TerminalSpawn { file: wt, args, detached: true, windows_hide: false, ..TerminalSpawn::default() };
        if spawn(&ask).is_ok() {
            return Ok("Windows Terminal");
        }
    }
    let ask = TerminalSpawn {
        file: "cmd.exe".into(),
        args: vec![console_line(&program, &resume)],
        cwd: Some(request.cwd.clone()),
        detached: true,
        windows_hide: false,
        windows_verbatim_arguments: true,
        env: request.launch.env.clone(),
    };
    spawn(&ask)
        .map(|()| "a console window")
        .map_err(|e| format!("The terminal could not be opened ({e}). The conversation is here, as it was."))
}

/// A conversation's run, as the ledger holds it (Electron `TerminalFacts.getMission`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalMission {
    pub runtime: String,
    pub model: String,
    pub session: Option<String>,
}

/// What the host knows, handed in so the decision can be tested without a ledger (Electron `TerminalFacts`).
pub struct TerminalFacts<'a> {
    pub live: &'a dyn Fn(&str) -> bool,
    pub mission: &'a dyn Fn(&str) -> Option<TerminalMission>,
    /// The teammate whose conversation this is, if anyone's: its id and name.
    pub owner_of: &'a dyn Fn(&str) -> Option<(String, String)>,
    /// Where that teammate's runs happen, or `None` for the folder.
    pub cwd_for: &'a dyn Fn(&str) -> Option<String>,
    pub workspace_path: String,
    pub launch_for: &'a dyn Fn(&str) -> Option<TerminalLaunch>,
}

/// The request for one conversation, or why there is none (Electron `terminalRequestFor`). Never while its run is
/// going: Locust's run and a terminal would both write to one session, each unaware of the other.
/// The command a runtime's own interface is started with, as discovery names it (agents.rs: Cursor's `cursor-agent`,
/// Antigravity's `agy`); every other runtime's command is its id.
pub fn terminal_command(runtime: &str) -> &str {
    match runtime {
        "cursor" => "cursor-agent",
        "antigravity" => "agy",
        other => other,
    }
}

/// The folder a conversation opens in: none chosen is said, and nothing is run.
pub fn folder_to_open(place: Option<String>) -> Result<String, String> {
    place.ok_or_else(|| "Choose a folder first. Nothing was run.".to_owned())
}

pub fn terminal_request_for(mission_id: &str, facts: &TerminalFacts) -> Result<TerminalRequest, String> {
    if (facts.live)(mission_id) {
        return Err("This conversation is still running. Open it in a terminal once the run finishes: two programs on one session at once would talk over each other.".into());
    }
    let mission = (facts.mission)(mission_id).ok_or("That conversation is not in the ledger.")?;
    let name = crate::inspector::runtime_display_name(&mission.runtime).to_owned();
    // A model of the person's own runs on settings Locust hands OpenCode per run.
    let own = mission.model.strip_prefix("own-").and_then(|rest| rest.split_once('/')).is_some_and(|(id, _)| {
        id.len() == 8 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    });
    if own {
        return Err("A model of your own runs on settings only Locust gives OpenCode, so a terminal could not run it. Keep this conversation here.".into());
    }
    let Some(session) = mission.session else {
        return Err(format!("This conversation left no {name} session to open. Send a message here first."));
    };
    if resume_args(&mission.runtime, &session).is_none() {
        return Err(format!("{name} cannot resume this conversation in a terminal."));
    }
    let owner = (facts.owner_of)(mission_id);
    let cwd = owner.as_ref().and_then(|(id, _)| (facts.cwd_for)(id)).unwrap_or_else(|| facts.workspace_path.clone());
    let launch = (facts.launch_for)(&mission.runtime);
    // Antigravity resumes only through its CLI; its app's conversations live in its own window.
    if mission.runtime == "antigravity" && launch.as_ref().map(|l| l.command_name.as_str()) != Some("agy") {
        return Err("An Antigravity conversation lives in Antigravity's own window. Open it there, or install Antigravity CLI to open it in a terminal.".into());
    }
    let launch = launch.ok_or_else(|| format!("Locust could not find {name} on this machine."))?;
    let title = format!("{} · {name}", owner.map_or_else(|| "Locust".to_owned(), |(_, n)| n));
    Ok(TerminalRequest { runtime: mission.runtime, session_id: session, cwd, launch, title })
}
fn quote(v: &str) -> String {
    format!("'{}'", v.replace('\'', "'\"'\"'"))
}
fn valid_env_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}
pub fn mac_script(file: &Path, args: &[String], folder: &Path) -> String {
    mac_script_with_env(file, args, folder, &[])
}
pub fn mac_script_with_env(
    file: &Path,
    args: &[String],
    folder: &Path,
    env: &[(&str, &str)],
) -> String {
    let mut exports = String::new();
    for (name, value) in env {
        if valid_env_name(name) {
            exports.push_str(&format!("export {}={}\n", name, quote(value)));
        }
    }
    format!(
        "#!/bin/zsh -l\nrm -f -- \"$0\"\ncd {} || exit 1\n{}exec {}\n",
        quote(&folder.to_string_lossy()),
        exports,
        std::iter::once(file.to_string_lossy().into_owned())
            .chain(args.iter().cloned())
            .map(|s| quote(&s))
            .collect::<Vec<_>>()
            .join(" ")
    )
}
/// A Linux terminal emulator candidate and its launch arguments (Electron `main/linux-terminal.ts:19-26`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinuxTerminal {
    pub command: String,
    pub name: String,
    pub args: Vec<String>,
}

fn linux_known_terminal(base: &str, script: &str, cwd: &str) -> Option<(&'static str, Vec<String>)> {
    let w = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    Some(match base {
        "ptyxis" => ("Ptyxis", vec!["--new-window".into(), format!("--working-directory={cwd}"), "--".into(), script.into()]),
        "gnome-terminal" => ("GNOME Terminal", vec![format!("--working-directory={cwd}"), "--".into(), script.into()]),
        "kgx" => ("Console", vec![format!("--working-directory={cwd}"), "--".into(), script.into()]),
        "konsole" => ("Konsole", w(&["--workdir", cwd, "-e", script])),
        "xfce4-terminal" => ("Xfce Terminal", vec![format!("--working-directory={cwd}"), "-x".into(), script.into()]),
        "mate-terminal" => ("MATE Terminal", vec![format!("--working-directory={cwd}"), "-x".into(), script.into()]),
        "tilix" => ("Tilix", w(&["-w", cwd, "-e", script])),
        "terminator" => ("Terminator", vec![format!("--working-directory={cwd}"), "-x".into(), script.into()]),
        "kitty" => ("kitty", w(&["--directory", cwd, script])),
        "alacritty" => ("Alacritty", w(&["--working-directory", cwd, "-e", script])),
        "wezterm" => ("WezTerm", w(&["start", "--cwd", cwd, "--", script])),
        "foot" => ("foot", vec![format!("--working-directory={cwd}"), script.into()]),
        "x-terminal-emulator" => ("the terminal", w(&["-e", script])),
        "xterm" => ("xterm", w(&["-e", script])),
        _ => return None,
    })
}

fn posix_basename(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

fn posix_join(dir: &str, name: &str) -> String {
    if dir == "/" {
        format!("/{name}")
    } else {
        format!("{}/{name}", dir.trim_end_matches('/'))
    }
}

/// The first executable called `name` on POSIX `PATH`, or `None` (Electron `linux-terminal.ts:58-66`).
pub fn on_path_linux(name: &str, path: Option<&str>, is_executable: &dyn Fn(&str) -> bool) -> Option<String> {
    if name.contains('/') {
        return is_executable(name).then(|| name.to_owned());
    }
    for dir in path.unwrap_or("").split(':') {
        if dir.is_empty() {
            continue;
        }
        let file = posix_join(dir, name);
        if is_executable(&file) {
            return Some(file);
        }
    }
    None
}

/// Linux terminals to try, in Electron's order: `$TERMINAL`, desktop's own, `x-terminal-emulator`, any other
/// (`linux-terminal.ts:78-110`).
pub fn linux_terminals(
    script: &str,
    cwd: &str,
    env: &dyn Fn(&str) -> Option<String>,
    is_executable: &dyn Fn(&str) -> bool,
) -> Vec<LinuxTerminal> {
    const ANY_OTHER: &[&str] = &[
        "gnome-terminal", "ptyxis", "kgx", "konsole", "xfce4-terminal", "mate-terminal",
        "tilix", "terminator", "kitty", "alacritty", "wezterm", "foot", "xterm",
    ];
    let mut names: Vec<&str> = Vec::new();
    let desktop_raw = env("XDG_CURRENT_DESKTOP").unwrap_or_default();
    for desktop in desktop_raw.split(':').map(str::trim).filter(|s| !s.is_empty()) {
        match desktop.to_ascii_lowercase().as_str() {
            "gnome" | "ubuntu" | "unity" | "pop" | "budgie" => names.extend(["ptyxis", "gnome-terminal", "kgx"]),
            "kde" => names.push("konsole"),
            "xfce" => names.push("xfce4-terminal"),
            "mate" => names.push("mate-terminal"),
            "x-cinnamon" | "cinnamon" => names.push("gnome-terminal"),
            _ => {}
        }
    }
    names.push("x-terminal-emulator");
    names.extend(ANY_OTHER);

    let path = env("PATH");
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Some(chosen) = env("TERMINAL").map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
        && let Some(command) = on_path_linux(&chosen, path.as_deref(), is_executable)
    {
        let base = posix_basename(&chosen);
        let (name, args) = linux_known_terminal(base, script, cwd)
            .map(|(n, a)| (n.to_owned(), a))
            .unwrap_or_else(|| (base.to_owned(), vec!["-e".into(), script.into()]));
        seen.insert(command.clone());
        out.push(LinuxTerminal { command, name, args });
    }
    for name in names {
        let Some(command) = on_path_linux(name, path.as_deref(), is_executable) else {
            continue;
        };
        if !seen.insert(command.clone()) {
            continue;
        }
        if let Some((display, args)) = linux_known_terminal(name, script, cwd) {
            out.push(LinuxTerminal { command, name: display.to_owned(), args });
        }
    }
    out
}

/// The script a Linux terminal runs: folder, environment, program, and hold on error (Electron `linux-terminal.ts:113-129`).
pub fn linux_terminal_script(
    file: &Path,
    args: &[String],
    folder: &Path,
    env: &[(&str, &str)],
) -> String {
    let mut exports = String::new();
    for (name, value) in env {
        if valid_env_name(name) {
            exports.push_str(&format!("export {}={}\n", name, quote(value)));
        }
    }
    let command = std::iter::once(file.to_string_lossy().into_owned())
        .chain(args.iter().cloned())
        .map(|s| quote(&s))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "#!/bin/sh\nrm -f -- \"$0\"\ncd {} || exit 1\n{}{}\nstatus=$?\nif [ \"$status\" -ne 0 ]; then\n  printf '\\n%s' 'It ended with an error. Press Enter to close this window.'\n  read -r _\nfi\nexit \"$status\"\n",
        quote(&folder.to_string_lossy()),
        exports,
        command,
    )
}

/// Outcome of trying one Linux terminal emulator (`linux-terminal.ts:166-191`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinuxSpawnOutcome {
    Stays,
    Exited(Option<i32>),
    Error(String),
}

fn linux_carried_env(process_path: Option<&str>, env: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut carried = Vec::new();
    if let Some(path) = process_path
        && !env.iter().any(|(k, _)| *k == "PATH")
    {
        carried.push(("PATH".to_owned(), path.to_owned()));
    }
    for (k, v) in env {
        carried.push(((*k).to_owned(), (*v).to_owned()));
    }
    carried
}

/// Opens a program in the first working Linux terminal (Electron `linux-terminal.ts:142-194`).
pub fn open_in_linux_with(
    file: &Path,
    args: &[String],
    folder: &Path,
    script: &str,
    env: &[(&str, &str)],
    host_env: &dyn Fn(&str) -> Option<String>,
    is_executable: &dyn Fn(&str) -> bool,
    write_script: &mut dyn FnMut(&str) -> Result<(), String>,
    remove_script: &mut dyn FnMut(),
    spawn: &mut dyn FnMut(&LinuxTerminal) -> LinuxSpawnOutcome,
) -> Result<String, String> {
    let cwd = folder.to_string_lossy();
    let terminals = linux_terminals(script, &cwd, host_env, is_executable);
    if terminals.is_empty() {
        return Err("No terminal app was found on this computer. Install one, such as GNOME Terminal, Konsole or xterm, and try again.".into());
    }
    let carried = linux_carried_env(host_env("PATH").as_deref(), env);
    let pairs: Vec<(&str, &str)> = carried.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let body = linux_terminal_script(file, args, folder, &pairs);
    if let Err(err) = write_script(&body) {
        return Err(format!("The terminal could not be opened ({err}). The conversation is here, as it was."));
    }
    let mut last = String::new();
    for terminal in &terminals {
        match spawn(terminal) {
            LinuxSpawnOutcome::Stays | LinuxSpawnOutcome::Exited(None | Some(0)) => {
                return Ok(terminal.name.clone());
            }
            LinuxSpawnOutcome::Exited(Some(code)) => {
                last = format!("{} exited with {code}", terminal.name);
            }
            LinuxSpawnOutcome::Error(err) => {
                last = err;
            }
        }
    }
    remove_script();
    Err(format!("The terminal could not be opened ({last}). The conversation is here, as it was."))
}

fn is_plain_cmd_token(word: &str) -> bool {
    !word.is_empty()
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-=/\\".contains(&b))
}

/// Quotes one argument for Win32 `CommandLineToArgvW` so it stays a single separate argument.
fn win32_argv_quote(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut slashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => slashes += 1,
            '"' => {
                for _ in 0..slashes * 2 + 1 {
                    out.push('\\');
                }
                out.push('"');
                slashes = 0;
            }
            other => {
                for _ in 0..slashes {
                    out.push('\\');
                }
                slashes = 0;
                out.push(other);
            }
        }
    }
    for _ in 0..slashes * 2 {
        out.push('\\');
    }
    out.push('"');
    out
}

/// Escapes an already Win32-argv-quoted command line so `cmd.exe` inside a `.cmd` script with
/// `setlocal DisableDelayedExpansion` delivers the exact bytes to the child without expanding `%` or splitting on `&`/`^`.
fn cmd_batch_escape(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 8);
    let mut in_quotes = false;
    for ch in line.chars() {
        match ch {
            '%' => out.push_str("%%"),
            '"' => {
                in_quotes = !in_quotes;
                out.push('"');
            }
            '&' | '|' | '<' | '>' | '(' | ')' | '^' if !in_quotes => {
                out.push('^');
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    out
}

fn needs_windows_cmd_script(file: &str, args: &[String]) -> bool {
    std::iter::once(file)
        .chain(args.iter().map(String::as_str))
        .any(|part| part.contains(['"', '%']))
}

/// Console `cmd.exe` line for general arguments without `"` or `%`: every non-plain word is wrapped in quotes.
pub fn windows_console_line(file: &str, args: &[String]) -> String {
    let words: Vec<String> = args
        .iter()
        .map(|arg| if is_plain_cmd_token(arg) { arg.clone() } else { format!("\"{arg}\"") })
        .collect();
    console_command_line(file, &words)
}

/// A `.cmd` batch script for Windows console fallback when `file` or `args` contain `"` or `%`.
pub fn windows_cmd_script(file: &str, args: &[String], folder: &str) -> String {
    let cd_target = cmd_batch_escape(&win32_argv_quote(folder));
    let raw_cmd = std::iter::once(file)
        .chain(args.iter().map(String::as_str))
        .map(win32_argv_quote)
        .collect::<Vec<_>>()
        .join(" ");
    let escaped_cmd = cmd_batch_escape(&raw_cmd);
    format!("@echo off\r\nsetlocal DisableDelayedExpansion\r\ncd /d {cd_target} || exit /b 1\r\n{escaped_cmd}\r\n")
}

/// Opens a program in a Windows terminal (Electron `open-in-terminal.ts:207-249`): Windows Terminal when `env` is empty
/// and `;` does not appear, else a console window (`cmd.exe`), using a `.cmd` script when `file` or `args` carry `"` or `%`.
pub fn open_in_windows_with(
    file: &Path,
    args: &[String],
    folder: &Path,
    title: &str,
    env: &[(&str, &str)],
    local_app_data: Option<&str>,
    write_cmd_script: &mut dyn FnMut(&str) -> Result<String, String>,
    spawn: &mut dyn FnMut(&TerminalSpawn) -> Result<(), String>,
) -> Result<&'static str, String> {
    let file_str = file.to_string_lossy().into_owned();
    let cwd = folder.to_string_lossy().into_owned();
    if std::iter::once(file_str.as_str())
        .chain(args.iter().map(String::as_str))
        .any(|part| part.contains(['\r', '\n', '\0']))
    {
        return Err("The terminal could not be opened (control character in arguments). The conversation is here, as it was.".into());
    }
    let program = TerminalProgram { file: file_str.clone(), args: args.to_vec() };
    if env.is_empty()
        && let Some(wt_args) = windows_terminal_args(&program, &cwd, title)
    {
        let wt = match local_app_data {
            Some(local) => format!("{}\\Microsoft\\WindowsApps\\wt.exe", local.trim_end_matches(['\\', '/'])),
            None => "wt.exe".to_owned(),
        };
        let ask = TerminalSpawn { file: wt, args: wt_args, detached: true, windows_hide: false, ..TerminalSpawn::default() };
        if spawn(&ask).is_ok() {
            return Ok("Windows Terminal");
        }
    }
    let cmd_line = if needs_windows_cmd_script(&file_str, args) {
        let body = windows_cmd_script(&file_str, args, &cwd);
        let script_path = write_cmd_script(&body)
            .map_err(|e| format!("The terminal could not be opened ({e}). The conversation is here, as it was."))?;
        console_command_line(&script_path, &[])
    } else {
        windows_console_line(&file_str, args)
    };
    let owned_env: Option<Vec<(String, String)>> = (!env.is_empty()).then(|| {
        env.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    });
    let ask = TerminalSpawn {
        file: "cmd.exe".into(),
        args: vec![cmd_line],
        cwd: Some(cwd),
        detached: true,
        windows_hide: false,
        windows_verbatim_arguments: true,
        env: owned_env,
    };
    spawn(&ask)
        .map(|()| "a console window")
        .map_err(|e| format!("The terminal could not be opened ({e}). The conversation is here, as it was."))
}

pub fn open(
    file: &Path,
    args: &[String],
    folder: &Path,
    script: &Path,
    store: &crate::store::Store,
) -> Result<(), String> {
    open_with_env(file, args, folder, script, store, &[])
}
pub fn open_with_env(
    file: &Path,
    args: &[String],
    folder: &Path,
    script: &Path,
    store: &crate::store::Store,
    env: &[(&str, &str)],
) -> Result<(), String> {
    crate::terminal::check_policy()?;
    #[cfg(target_os = "macos")]
    {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let mut f = store
            .create_new_file_in(
                script.parent().ok_or("Terminal script has no folder")?,
                script
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or("Invalid terminal script name")?,
            )
            .map_err(|e| e.to_string())?;
        f.set_permissions(std::fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
        f.write_all(mac_script_with_env(file, args, folder, env).as_bytes())
            .map_err(|e| e.to_string())?;
        drop(f);
        let mut cmd = std::process::Command::new("/usr/bin/open");
        cmd.args(["-a", "Terminal"]).arg(script);
        crate::runtime::process::own_group(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| e.to_string())?;
        // Reap only the opener: the external terminal belongs to the person.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let script_str = script.to_string_lossy().into_owned();
        let is_executable = |p: &str| {
            let Ok(cstr) = std::ffi::CString::new(p) else {
                return false;
            };
            std::fs::metadata(p).is_ok_and(|m| m.is_file())
                && unsafe { libc::access(cstr.as_ptr(), libc::X_OK) == 0 }
        };
        open_in_linux_with(
            file,
            args,
            folder,
            &script_str,
            env,
            &|key| std::env::var(key).ok(),
            &is_executable,
            &mut |body| {
                let mut f = store
                    .create_new_file_in(
                        script.parent().ok_or("Terminal script has no folder")?,
                        script
                            .file_name()
                            .and_then(|s| s.to_str())
                            .ok_or("Invalid terminal script name")?,
                    )
                    .map_err(|e| e.to_string())?;
                f.set_permissions(std::fs::Permissions::from_mode(0o700))
                    .map_err(|e| e.to_string())?;
                f.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
                // Close the writable fd before spawning so execve does not return ETXTBSY.
                drop(f);
                Ok(())
            },
            &mut || {
                let _ = std::fs::remove_file(script);
            },
            &mut |terminal| {
                let mut cmd = std::process::Command::new(&terminal.command);
                cmd.args(&terminal.args)
                    .current_dir(folder)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                crate::runtime::process::own_group(&mut cmd);
                let mut child = match cmd.spawn() {
                    Ok(c) => c,
                    Err(e) => return LinuxSpawnOutcome::Error(e.to_string()),
                };
                // Wait briefly for a launcher that rejects its flags (linux-terminal.ts:134 SETTLE_MS).
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1_500);
                loop {
                    match child.try_wait() {
                        Ok(Some(status)) => return LinuxSpawnOutcome::Exited(status.code()),
                        Ok(None) if std::time::Instant::now() >= deadline => {
                            std::thread::spawn(move || {
                                let _ = child.wait();
                            });
                            return LinuxSpawnOutcome::Stays;
                        }
                        Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
                        Err(e) => return LinuxSpawnOutcome::Error(e.to_string()),
                    }
                }
            },
        )
        .map(|_| ())
    }
    #[cfg(windows)]
    {
        use std::io::Write;
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        let local_app_data = std::env::var("LOCALAPPDATA").ok();
        let cmd_script = script.with_extension("cmd");
        open_in_windows_with(
            file,
            args,
            folder,
            "Locust",
            env,
            local_app_data.as_deref(),
            &mut |body| {
                let mut f = store
                    .create_new_file_in(
                        cmd_script.parent().ok_or("Terminal script has no folder")?,
                        cmd_script
                            .file_name()
                            .and_then(|s| s.to_str())
                            .ok_or("Invalid terminal script name")?,
                    )
                    .map_err(|e| e.to_string())?;
                f.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
                drop(f);
                Ok(cmd_script.to_string_lossy().into_owned())
            },
            &mut |ask| {
                let mut cmd = std::process::Command::new(&ask.file);
                cmd.stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                if let Some(cwd) = &ask.cwd {
                    cmd.current_dir(cwd);
                }
                if let Some(vars) = &ask.env {
                    for (k, v) in vars {
                        cmd.env(k, v);
                    }
                }
                if ask.windows_verbatim_arguments {
                    cmd.creation_flags(CREATE_NEW_CONSOLE);
                    if let Some(line) = ask.args.first() {
                        cmd.raw_arg(line);
                    }
                } else {
                    cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
                    cmd.args(&ask.args);
                }
                let mut child = cmd.spawn().map_err(|e| e.to_string())?;
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                Ok(())
            },
        )
        .map(|_| ())
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (file, args, folder, script, store, env);
        Err("Opening a conversation in a terminal works on Windows, macOS and Linux.".into())
    }
}
#[derive(Debug, Default, PartialEq)]
pub struct Exchange {
    pub prompt: String,
    pub answer: Option<String>,
    pub started: String,
    pub finished: String,
    pub model: Option<String>,
    pub lines: usize,
    over: bool,
    command: bool,
}
fn words(v: &Value) -> String {
    v.as_str().map(str::to_owned).unwrap_or_else(|| {
        v.as_array()
            .into_iter()
            .flatten()
            .filter(|b| {
                b["type"] == "text" || b["type"] == "input_text" || b["type"] == "output_text"
            })
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
    })
}
fn typed(s: &str) -> bool {
    !s.trim().is_empty()
        && ![
            "<",
            "[Request interrupted by user",
            "# AGENTS.md instructions",
        ]
        .iter()
        .any(|p| s.trim().starts_with(p))
}
fn close(open: &mut Option<Exchange>, out: &mut Vec<Exchange>) {
    if let Some(e) = open.take()
        && e.over
        && (!e.command || e.answer.is_some())
    {
        out.push(e);
    }
}
pub fn exchanges(runtime: &str, text: &str, after: &str) -> Vec<Exchange> {
    let mut out = vec![];
    let mut open: Option<Exchange> = None;
    let mut model = None;
    for line in text.lines() {
        let Ok(e) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(at) = e["timestamp"].as_str() else {
            continue;
        };
        if runtime == "claude" {
            if e["isSidechain"] == true {
                continue;
            }
            let m = &e["message"];
            if e["type"] == "user" {
                let content = &m["content"];
                if content
                    .as_array()
                    .is_some_and(|a| a.iter().any(|b| b["type"] == "tool_result"))
                {
                    if let Some(o) = &mut open {
                        o.lines += 1;
                    }
                    continue;
                }
                let said = words(content);
                if said.trim().starts_with("[Request interrupted by user") {
                    if let Some(o) = &mut open {
                        o.over = true;
                    }
                    continue;
                }
                if ["isMeta", "isCompactSummary", "isVisibleInTranscriptOnly"]
                    .iter()
                    .any(|k| e[k] == true)
                    || e["promptSource"] == "system"
                {
                    continue;
                }
                let tag = |name: &str| -> Option<String> {
                    let a = format!("<{name}>");
                    let b = format!("</{name}>");
                    Some(said.split_once(&a)?.1.split_once(&b)?.0.trim().to_owned())
                };
                let command = tag("command-name").filter(|s| !s.is_empty());
                let prompt = if let Some(c) = &command {
                    format!("{c} {}", tag("command-args").unwrap_or_default())
                        .trim()
                        .to_owned()
                } else {
                    said.trim().into()
                };
                if command.is_none() && !typed(&prompt) {
                    continue;
                }
                if let Some(o) = &mut open {
                    o.over = true;
                }
                close(&mut open, &mut out);
                if e["entrypoint"] == "cli" && at > after {
                    open = Some(Exchange {
                        prompt,
                        started: at.into(),
                        finished: at.into(),
                        lines: 1,
                        command: command.is_some(),
                        ..Exchange::default()
                    });
                }
                continue;
            }
            if let Some(o) = &mut open {
                if e["type"] == "system" && e["subtype"] == "turn_duration" {
                    o.over = true;
                }
                if e["type"] == "assistant" {
                    o.lines += 1;
                    o.finished = at.into();
                    let said = words(&m["content"]);
                    if !said.trim().is_empty() {
                        o.answer = Some(said.trim().into());
                    }
                    if let Some(s) = m["model"].as_str() {
                        o.model = Some(s.into());
                    }
                    if let Some(s) = m["stop_reason"].as_str() {
                        o.over = s != "tool_use";
                    }
                }
            }
        } else if runtime == "codex" {
            if at <= after {
                continue;
            }
            let p = &e["payload"];
            if e["type"] == "turn_context"
                && let Some(m) = p["model"].as_str()
            {
                model = Some(m.to_owned());
            }
            if e["type"] == "event_msg"
                && ["task_complete", "turn_aborted"]
                    .iter()
                    .any(|s| p["type"] == *s)
                && let Some(o) = &mut open
            {
                o.over = true;
            }
            if e["type"] != "response_item" || p["type"] != "message" {
                if let Some(o) = &mut open {
                    o.lines += 1;
                }
                continue;
            }
            let said = words(&p["content"]);
            if p["role"] == "user" && typed(&said) {
                if let Some(o) = &mut open {
                    o.over = true;
                }
                close(&mut open, &mut out);
                open = Some(Exchange {
                    prompt: said.trim().into(),
                    started: at.into(),
                    finished: at.into(),
                    model: model.clone(),
                    lines: 1,
                    ..Exchange::default()
                });
            }
            if p["role"] == "assistant"
                && let Some(o) = &mut open
            {
                o.lines += 1;
                o.finished = at.into();
                if !said.trim().is_empty() {
                    o.answer = Some(said.trim().into());
                }
            }
        }
    }
    close(&mut open, &mut out);
    out
}
#[cfg(test)]
#[path = "a_conversation_opens_in_its_own_terminal_tests.rs"]
mod a_conversation_opens_in_its_own_terminal_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn resume_tokens_and_mac_shell_quoting() {
        assert_eq!(
            resume_args("codex", "ses_1").unwrap(),
            vec!["resume", "ses_1"]
        );
        for s in ["-bad", "x;touch x", "a\nb", "", "$(id)"] {
            assert!(resume_args("claude", s).is_none());
        }
        let script = mac_script(
            Path::new("/a'b/tool"),
            &["resume".into(), "abc".into()],
            Path::new("/a b"),
        );
        assert!(script.contains("cd '/a b' || exit 1"));
        assert!(script.contains("'/a'\"'\"'b/tool'"));
        assert!(script.contains("rm -f -- \"$0\""));
        // Metacharacters and substitutions stay inside single quotes — not shell words.
        let hostile = mac_script(
            Path::new("/bin/echo"),
            &["$(touch /tmp/p9-inject)".into(), "; reboot".into()],
            Path::new("/tmp/a; rm -rf /"),
        );
        assert!(hostile.contains("cd '/tmp/a; rm -rf /' || exit 1"));
        assert!(hostile.contains("'$(touch /tmp/p9-inject)'"));
        assert!(hostile.contains("'; reboot'"));
        assert!(hostile.starts_with("#!/bin/zsh -l\n"));
        assert!(!hostile.contains("exec /bin/echo $(touch"));
    }
    #[test]
    fn codex_holds_partial_turn_and_ignores_injection() {
        let rows = [
            json!({"timestamp":"2","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<context>"}]}}),
            json!({"timestamp":"3","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"hello"}]}}),
            json!({"timestamp":"4","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"world"}]}}),
        ];
        let mut text = rows
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(exchanges("codex", &text, "1").is_empty());
        text.push_str("\n{\"timestamp\":\"5\",\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\"}}");
        let got = exchanges("codex", &text, "1");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].prompt, "hello");
        assert_eq!(got[0].answer.as_deref(), Some("world"));
        assert!(exchanges("codex", &text, "5").is_empty());
    }
    #[test]
    fn claude_cli_only_and_complete_answers() {
        let user = |at: &str, source: &str| json!({"timestamp":at,"type":"user","entrypoint":source,"message":{"content":"hello"}});
        let answer = |at: &str, stop: &str| json!({"timestamp":at,"type":"assistant","message":{"content":[{"type":"text","text":"world"}],"stop_reason":stop}});
        let rows = [
            user("2", "cli"),
            answer("3", "tool_use"),
            answer("4", "end_turn"),
            user("5", "sdk-cli"),
            answer("6", "end_turn"),
        ];
        let text = rows
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        let got = exchanges("claude", &text, "1");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].finished, "4");
        assert_eq!(got[0].answer.as_deref(), Some("world"));
    }
}

pub fn mission(id: &str) -> Result<(Value, Vec<Value>), String> {
    let path = crate::native::find_ledger(id).ok_or("That conversation is not in the ledger.")?;
    // Whole: its first line says what it is, and its last ones how it ended.
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let rows: Vec<Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let metadata = rows
        .first()
        .ok_or("That conversation is not in the ledger.")?["metadata"]
        .clone();
    Ok((metadata, rows))
}
pub fn session(rows: &[Value]) -> Option<String> {
    rows.iter().rev().find_map(|r| {
        r["event"]["runtimeThreadId"]
            .as_str()
            .or_else(|| r["event"]["payload"]["runtimeThreadId"].as_str())
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    })
}
/// What a turn's record says of the turn itself, from its first line alone.
fn header(id: &str) -> Result<Value, String> {
    use std::io::BufRead;
    let path = crate::native::find_ledger(id).ok_or("That conversation is not in the ledger.")?;
    let mut line = String::new();
    std::io::BufReader::new(std::fs::File::open(path).map_err(|e| e.to_string())?).read_line(&mut line).map_err(|e| e.to_string())?;
    let first: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    Ok(first["metadata"].clone())
}
/// The added account's own home a turn ran in, where its terminal opened and its agent keeps the session. None is this
/// computer's own sign-in.
fn account_home(store: &crate::store::Store, meta: &Value) -> Option<std::path::PathBuf> {
    let account = crate::agent_accounts::account_from_route(meta["resolvedRouteId"].as_str()?)?;
    Some(crate::native::accounts_for(store).home_for(account))
}
/// The most of a transcript that is read at once.
const MOST_OF_A_TRANSCRIPT: u64 = 64 * 1024 * 1024;
/// The end of a transcript, from the start of a line: its newest exchanges are the ones not brought back yet, so past
/// the limit it is the oldest that are left out.
fn end_of(path: &Path, length: u64, most: u64) -> Option<String> {
    use std::io::{Read, Seek};
    let mut file = std::fs::File::open(path).ok()?;
    let start = length.saturating_sub(most);
    // From the byte before, so a line that begins right at the limit is seen to be whole.
    let from = start.saturating_sub(1);
    file.seek(std::io::SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(length - from).read_to_end(&mut bytes).ok()?;
    let whole = if start == 0 { 0 } else { bytes.iter().position(|b| *b == b'\n').map_or(bytes.len(), |at| at + 1) };
    Some(String::from_utf8_lossy(&bytes[whole..]).into_owned())
}
/// Where the terminals keep their records (terminal-catch-up.ts `createTranscriptReader`): Claude Code's home
/// (`~/.claude`) and Codex's (`CODEX_HOME`, else `~/.codex`). A session's file is found by the session's own name, and
/// read again only once it changed since it was last read: an unchanged file has nothing new to bring back.
pub struct TranscriptReader {
    claude_home: Option<std::path::PathBuf>,
    codex_home: Option<std::path::PathBuf>,
    seen: std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, (u64, Option<std::time::SystemTime>)>>,
}

impl TranscriptReader {
    pub fn new(claude_home: Option<std::path::PathBuf>, codex_home: Option<std::path::PathBuf>) -> Self {
        Self { claude_home, codex_home, seen: std::sync::Mutex::new(std::collections::HashMap::new()) }
    }

    /// The person's own homes, as the terminal that ran the session used them.
    pub fn from_env() -> Self {
        let places = crate::session_import::SessionPlaces::from_env();
        Self::new(places.as_ref().map(|p| p.claude_home.clone()), places.map(|p| p.codex_home))
    }

    fn path(&self, runtime: &str, id: &str) -> Option<std::path::PathBuf> {
        if !(8..=80).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return None;
        }
        fn find(root: &Path, suffix: &str, depth: usize) -> Option<std::path::PathBuf> {
            if depth == 0 {
                return None;
            }
            let mut entries = std::fs::read_dir(root).ok()?.filter_map(Result::ok).collect::<Vec<_>>();
            entries.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
            for e in entries {
                // `file_type` does not follow links, so a link is neither a file nor a folder here and is passed over.
                let ty = e.file_type().ok()?;
                if ty.is_file() && e.file_name().to_string_lossy().ends_with(suffix) {
                    return Some(e.path());
                }
                if ty.is_dir()
                    && let Some(p) = find(&e.path(), suffix, depth - 1)
                {
                    return Some(p);
                }
            }
            None
        }
        match runtime {
            "claude" => find(&self.claude_home.as_ref()?.join("projects"), &format!("{id}.jsonl"), 2),
            "codex" => find(&self.codex_home.as_ref()?.join("sessions"), &format!("-{id}.jsonl"), 4),
            _ => None,
        }
    }

    /// The session's transcript, or None when there is none or it has not changed since it was last read.
    pub fn read(&self, runtime: &str, id: &str) -> Option<String> {
        let path = self.path(runtime, id)?;
        let stamp = std::fs::metadata(&path).ok().map(|m| (m.len(), m.modified().ok()))?;
        if crate::invariants::lock(&self.seen).get(&path) == Some(&stamp) {
            return None;
        }
        let text = end_of(&path, stamp.0, MOST_OF_A_TRANSCRIPT)?;
        crate::invariants::lock(&self.seen).insert(path, stamp);
        Some(text)
    }

    /// Read it again next time: what was read could not be recorded.
    fn forget(&self, runtime: &str, id: &str) {
        if let Some(path) = self.path(runtime, id) {
            crate::invariants::lock(&self.seen).remove(&path);
        }
    }
}

/// What a catch-up brought back (terminal-catch-up.ts `CatchUpResult`): how many turns, the turn a follow-up now
/// continues from, and whose each new turn is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaughtUp {
    pub imported: usize,
    pub latest: String,
    pub owners: std::collections::BTreeMap<String, String>,
}

/// What a catch-up is told (terminal-catch-up.ts `CatchUpFacts`): the store its turns are written to, the turns
/// running now, and where the terminals' transcripts are read.
pub struct CatchUpFacts<'a> {
    pub store: &'a crate::store::Store,
    pub live: Vec<String>,
    pub reader: &'a TranscriptReader,
}

// Test-only seam in the actual worker, between its durable import and
// its independent owner write. Limit it to the test's own temporary store.
#[cfg(any(test, feature = "test-hooks"))]
type AfterTerminalLedger = (std::path::PathBuf, Box<dyn FnOnce(&str) + Send>);
#[cfg(any(test, feature = "test-hooks"))]
static AFTER_TERMINAL_LEDGER: std::sync::Mutex<Option<AfterTerminalLedger>> = std::sync::Mutex::new(None);
#[cfg(any(test, feature = "test-hooks"))]
pub fn after_terminal_ledger_for_test(store: &crate::store::Store, f: impl FnOnce(&str) + Send + 'static) {
    *crate::invariants::lock(&AFTER_TERMINAL_LEDGER) = Some((store.root().to_path_buf(), Box::new(f)));
}

/// One catch-up at a time (`createTerminalCatchUp`): two asked at once must not both bring the same exchanges back.
static CATCHING_UP: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The app's catch-up (a conversation shown, the window back in focus, the clock, a background run brought in): its
/// own store, the turns it runs, the person's homes, or the added account's own for a conversation on one.
pub fn catch_up(anchor: &str) -> Result<usize, String> {
    type Readers = std::collections::HashMap<Option<std::path::PathBuf>, std::sync::Arc<TranscriptReader>>;
    static READERS: std::sync::OnceLock<std::sync::Mutex<Readers>> = std::sync::OnceLock::new();
    let store = crate::native::store().ok_or("Native data folder is unavailable.")?;
    let home = account_home(&store, &header(&crate::native::real_tip(anchor)?)?);
    let reader = crate::invariants::lock(READERS.get_or_init(Default::default))
        .entry(home.clone())
        .or_insert_with(|| {
            std::sync::Arc::new(match home {
                Some(home) => TranscriptReader::new(Some(home.clone()), Some(home)),
                None => TranscriptReader::from_env(),
            })
        })
        .clone();
    let facts = CatchUpFacts { store: &store, live: crate::native::running_ids(), reader: &reader };
    catch_up_with(anchor, &facts).map(|caught| caught.imported)
}

/// terminal-catch-up.ts `catchUpTerminal`: what was typed in the terminal on the conversation's session since its
/// newest turn, recorded as the next turns of the conversation, owned by its teammate. The newest tip and the durable
/// watermark keep anything from coming back twice.
pub fn catch_up_with(anchor: &str, facts: &CatchUpFacts) -> Result<CaughtUp, String> {
    catch_up_session(anchor, facts, None, None)
}

/// The same for a background run: its own `session`, which Claude Code may have made as a copy of the conversation's,
/// and the `route` it ran on when that was another account's. None is the conversation's own.
pub fn catch_up_session(anchor: &str, facts: &CatchUpFacts, own: Option<&str>, route: Option<&str>) -> Result<CaughtUp, String> {
    let _one = crate::invariants::gate(&CATCHING_UP);
    let unchanged = CaughtUp { imported: 0, latest: anchor.to_owned(), owners: Default::default() };
    let newest = crate::native::real_tip(anchor)?;
    // A running turn is its conversation's newest: nothing continues one.
    if facts.live.iter().any(|id| *id == newest) {
        return Ok(unchanged);
    }
    let (mut meta, rows) = mission(&newest)?;
    let account = |route: &str| crate::agent_accounts::account_from_route(route).map(str::to_owned);
    if let Some(route) = route
        && account(route) != meta["resolvedRouteId"].as_str().and_then(account)
    {
        meta["resolvedRouteId"] = route.into();
    }
    if !rows.iter().any(|r| {
        matches!(
            r["event"]["type"].as_str(),
            Some("run.completed" | "run.failed" | "run.cancelled")
        )
    }) {
        return Ok(unchanged);
    }
    let Some(runtime) = meta["runtime"]
        .as_str()
        .filter(|s| ["claude", "codex"].contains(s))
    else {
        return Ok(unchanged);
    };
    let Some(id) = own.map(str::to_owned).or_else(|| session(&rows)) else {
        return Ok(unchanged);
    };
    // With nothing new, a follow-up continues from the terminal's last turn if the conversation ends in one, and
    // otherwise from the turn it named.
    let settled = CaughtUp {
        latest: if meta["startedBy"]["kind"] == "terminal" { newest.clone() } else { anchor.to_owned() },
        ..unchanged
    };
    let Some(text) = facts.reader.read(runtime, &id) else {
        return Ok(settled);
    };
    // Initial imports also change this watermark. Hold the shared gate only
    // once the external source has been read, and do not branch from a tip
    // another process advanced while the read was in progress.
    let _shared = crate::shared_write::lock(facts.store, "terminal-imports.json")
        .inspect_err(|_| facts.reader.forget(runtime, &id))?;
    if crate::native::real_tip(anchor)? != newest {
        facts.reader.forget(runtime, &id);
        return Ok(settled);
    }
    let imports = match facts.store.seeded_json_locked("terminal-imports.json", serde_json::json!({})) {
        Ok(imports) if imports.is_object() => imports,
        _ => {
            facts.reader.forget(runtime, &id);
            return Err("Terminal import history could not be read. Nothing was imported.".into());
        }
    };
    if imports[&id].get("pending").is_some() {
        facts.reader.forget(runtime, &id);
        return Err("An interrupted import has not finished. Open the import list before bringing in terminal activity.".into());
    }
    let end = rows
        .last()
        .and_then(|r| r["occurredAt"].as_str())
        .or_else(|| meta["createdAt"].as_str())
        .unwrap_or("");
    let after = imports[&id]["through"].as_str().unwrap_or("").max(end).to_owned();
    let exchanges = exchanges(runtime, &text, &after);
    if exchanges.is_empty() {
        return Ok(settled);
    }
    let owner = crate::people::owner_of(facts.store, anchor);
    persist(facts.store, &meta, &id, newest, imports, exchanges, owner.as_deref()).inspect_err(|_| facts.reader.forget(runtime, &id))
}
fn persist(
    store: &crate::store::Store,
    meta: &Value,
    id: &str,
    newest: String,
    mut imports: Value,
    exchanges: Vec<Exchange>,
    owner: Option<&str>,
) -> Result<CaughtUp, String> {
    let mut owners = std::collections::BTreeMap::new();
    let runtime = meta["runtime"].as_str().ok_or("Invalid runtime")?;
    let count = exchanges.len();
    let mut previous = newest;
    for (index, e) in exchanges.into_iter().enumerate() {
        let mission = format!(
            "mission_{}",
            crate::native::uuid_v4().map_err(|e| e.to_string())?
        );
        let run = format!("run_{mission}");
        let mut m = meta.clone();
        m.as_object_mut()
            .ok_or("Invalid mission metadata")?
            .remove("command");
        m.as_object_mut()
            .ok_or("Invalid mission metadata")?
            .remove("mode");
        let bound = |s: &str, max: usize| {
            if s.chars().count() > max {
                format!("{}…", s.chars().take(max - 1).collect::<String>())
            } else {
                s.to_owned()
            }
        };
        // This is a new ledger pointing at the latest turn. Inherit its choice event, not the header
        // snapshot from before that choice, which may no longer be what the conversation wants.
        m.as_object_mut()
            .ok_or("Invalid mission metadata")?
            .remove(crate::auto_compact::SETTING);
        m["missionId"] = mission.clone().into();
        m["runId"] = run.clone().into();
        m["prompt"] = bound(&e.prompt, 8000).into();
        m["createdAt"] = e.started.clone().into();
        m["continuesFrom"] = serde_json::json!({"missionId":previous,"checkpointEpoch":1,"reason":"follow-up","runtimeThreadId":id});
        m["startedBy"] = serde_json::json!({"kind":"terminal","exchange":index+1});
        let mut records = vec![
            serde_json::json!({"schemaVersion":27,"recordType":"mission.created","ledgerSequence":1,"occurredAt":e.started,"metadata":m}),
        ];
        let mut events = vec![(
            "run.started",
            e.started.clone(),
            serde_json::json!({"runtimeThreadId":id,"evidence":{"redacted":true,"runtimeEventType":"terminal.transcript"}}),
        )];
        if let Some(answer) = e.answer {
            events.push(("message.delta",e.finished.clone(),serde_json::json!({"itemId":"terminal_answer","operation":"replace","text":bound(&answer,16000),"final":true,"evidence":{"redacted":true,"runtimeEventType":"terminal.transcript"}})));
        }
        events.push(("run.completed",e.finished.clone(),serde_json::json!({"runtimeThreadId":id,"resolvedModel":e.model,"process":{"exitCode":null,"signal":null,"stderr":"","stderrTruncated":false,"recordCount":e.lines,"inputDeliveryFailed":false,"outputLimitExceeded":false,"oversizedRecordsDropped":0,"forcedTerminationAttempted":false,"terminationUnconfirmed":false,"startedAt":e.started,"finishedAt":e.finished}})));
        for (i, (kind, at, payload)) in events.into_iter().enumerate() {
            records.push(serde_json::json!({"schemaVersion":27,"recordType":"mission.event","ledgerSequence":i+2,"occurredAt":at,"event":{"id":format!("{run}:{}",i+1),"runId":run,"missionId":mission,"sequence":i+1,"occurredAt":at,"sourceAdapter":runtime,"requestedRouteId":meta["requestedRouteId"],"resolvedRouteId":meta["resolvedRouteId"],"runtimeThreadId":id,"type":kind,"payload":payload}}));
        }
        write_terminal_ledger(store, &mission, &records)?;
        imports[id] = serde_json::json!({"through":e.finished});
        store.save_json("terminal-imports.json", &imports)?;
        #[cfg(any(test, feature = "test-hooks"))]
        {
            let hook = {
                let mut held = crate::invariants::lock(&AFTER_TERMINAL_LEDGER);
                if held.as_ref().is_some_and(|(root, _)| root == store.root()) { held.take() } else { None }
            };
            if let Some((_, after)) = hook { after(&mission); }
        }
        // Whose it is (`ownerOf` / `assign`): the conversation's teammate, so the turn is drawn as theirs.
        if let Some(owner) = owner
            && crate::people::assign_mission(store, owner, &mission).is_ok()
        {
            owners.insert(mission.clone(), owner.to_owned());
        }
        previous = mission;
    }
    Ok(CaughtUp { imported: count, latest: previous, owners })
}

fn write_terminal_ledger(store: &crate::store::Store, mission: &str, records: &[Value]) -> Result<(), String> {
    use std::io::Write;
    let dir = store.ledger_dir().map_err(|e| e.to_string())?;
    let pending = format!(".{mission}.tmp");
    // terminal-catch-up.ts:393–434: only a recorded terminal
    // exchange advances its import receipt. The Windows Store must
    // publish the complete, synced new ledger through its held
    // directory and source; the old File-only writer cannot do that.
    #[cfg(windows)]
    store.write_checked_replacement(&dir, &format!("{mission}.jsonl"), &pending, false, |f| {
        for record in records { writeln!(f, "{record}")?; }
        f.sync_all()
    }).map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    {
        let mut f = store
            .create_new_file_in(&dir, &pending)
            .map_err(|e| e.to_string())?;
        for record in records {
            writeln!(f, "{record}").map_err(|e| e.to_string())?;
        }
        f.sync_all().map_err(|e| e.to_string())?;
        std::fs::rename(
            dir.join(&pending),
            store.write_path(mission).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod import_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn imported_turn_is_atomic_native_only_and_reader_understands_it() {
        let root =
            std::env::temp_dir().join(format!("runtime-import-{}", crate::native::uuid_v4().unwrap()));
        let electron = root.join("electron");
        std::fs::create_dir_all(&electron).unwrap();
        std::fs::write(electron.join("sentinel"), "unchanged").unwrap();
        let store = crate::store::Store::new(root.join("native"), electron.clone()).unwrap();
        let meta = json!({"runtime":"codex","model":"synthetic","requestedRouteId":"codex:synthetic","resolvedRouteId":"codex:synthetic","sandbox":"read-only","workspaceId":"native","cliVersion":null,"executionPolicyVersion":1});
        let e = Exchange {
            prompt: "hello".into(),
            answer: Some("world".into()),
            started: "2026-11-10T00:00:00.000Z".into(),
            finished: "2026-11-10T00:00:01.000Z".into(),
            lines: 3,
            ..Exchange::default()
        };
        assert_eq!(
            persist(
                &store,
                &meta,
                "12345678",
                "mission_previous".into(),
                json!({}),
                vec![e],
                None
            )
            .unwrap()
            .imported,
            1
        );
        let paths = std::fs::read_dir(store.ledger_dir().unwrap())
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect::<Vec<_>>();
        assert_eq!(paths.len(), 1);
        let parsed = crate::ledger::read_transcript(&paths[0]);
        assert!(
            parsed
                .items
                .iter()
                .any(|i| matches!(i,crate::ledger::Item::Assistant{text,..} if text=="world"))
        );
        let body = std::fs::read_to_string(&paths[0]).unwrap();
        let first: Value = serde_json::from_str(body.lines().next().unwrap()).unwrap();
        assert_eq!(first["metadata"]["startedBy"]["kind"], "terminal");
        assert!(first["metadata"].get("command").is_none());
        assert!(first["metadata"].get("mode").is_none());
        assert_eq!(
            std::fs::read_to_string(electron.join("sentinel")).unwrap(),
            "unchanged"
        );
        assert_eq!(std::fs::read_dir(&electron).unwrap().count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    // A destination appearing after the complete staging write belongs
    // to someone else. The actual Windows publisher must not replace it,
    // and the session's import receipt cannot advance when it refuses.
    #[cfg(windows)]
    #[test]
    fn job251_terminal_import_publishes_only_a_complete_new_ledger_before_the_watermark() {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!("job251-terminal-import-{}-{}", std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
        let _cleanup=Cleanup(root.clone());
        let electron=root.join("electron");
        std::fs::create_dir_all(&electron).unwrap();
        std::fs::write(electron.join("sentinel"),b"unchanged").unwrap();
        let store=crate::store::Store::new(root.join("native"),electron.clone()).unwrap();
        let until=json!({"12345678":{"through":"2026-11-09T00:00:00.000Z"}});
        store.save_json("terminal-imports.json",&until).unwrap();
        let dir=store.ledger_dir().unwrap();
        let saw=std::rc::Rc::new(std::cell::RefCell::new(None));
        let seen=saw.clone();
        let hook_dir=dir.clone();
        crate::store_windows::before_publish_for_test(move || {
            let pending=std::fs::read_dir(&hook_dir).unwrap().map(|e|e.unwrap().path())
                .find(|p|p.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.starts_with(".mission_")&&n.ends_with(".tmp")))
                .expect("actual staged terminal ledger");
            let name=pending.file_name().unwrap().to_str().unwrap();
            let id=name.strip_prefix('.').unwrap().strip_suffix(".tmp").unwrap();
            let path=hook_dir.join(format!("{id}.jsonl"));
            assert!(!path.exists(),"not published before the complete staging receipt");
            let text=std::fs::read_to_string(&pending).unwrap();
            let lines:Vec<Value>=text.lines().map(|line|serde_json::from_str(line).unwrap()).collect();
            assert_eq!(lines.len(),4);
            assert_eq!(lines[0]["metadata"]["prompt"],"hello");
            assert_eq!(lines[2]["event"]["payload"]["text"],"world");
            assert_eq!(lines[3]["event"]["type"],"run.completed");
            // Create a conflicting ordinary target after staging, not a
            // protected path and not a fake result from the publisher.
            std::fs::write(&path,b"the other writer's bytes").unwrap();
            *seen.borrow_mut()=Some((path, id.to_owned(), lines));
        });
        let meta=json!({"runtime":"codex","model":"synthetic","requestedRouteId":"codex:synthetic","resolvedRouteId":"codex:synthetic","sandbox":"read-only","workspaceId":"native","cliVersion":null,"executionPolicyVersion":1});
        let exchange=||Exchange{prompt:"hello".into(),answer:Some("world".into()),started:"2026-11-10T00:00:00.000Z".into(),
            finished:"2026-11-10T00:00:01.000Z".into(),lines:3,..Exchange::default()};
        assert!(persist(&store,&meta,"12345678","mission_previous".into(),until.clone(),vec![exchange()],None).is_err());
        let (target,id,records)=saw.borrow_mut().take().unwrap();
        assert_eq!(std::fs::read(&target).unwrap(),b"the other writer's bytes");
        // This time the name already exists before the call. The same
        // actual helper must be an exclusive new-ledger publisher,
        // not even an identity-checked replacement of another turn.
        assert!(write_terminal_ledger(&store,&id,&records).is_err());
        assert_eq!(std::fs::read(&target).unwrap(),b"the other writer's bytes");
        assert_eq!(store.seeded_json("terminal-imports.json",json!({})).unwrap(),until);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(),1,"refused staging is removed, not left as another turn");
        std::fs::remove_file(target).unwrap();
        let result=persist(&store,&meta,"12345678","mission_previous".into(),until,vec![exchange()],None).unwrap();
        assert_eq!(result.imported,1);
        let file=store.write_path(&result.latest).unwrap();
        let read=crate::ledger::read_ledger(&file).unwrap();
        assert!(read.issues.is_empty());
        assert_eq!(store.seeded_json("terminal-imports.json",json!({})).unwrap()["12345678"]["through"],
            "2026-11-10T00:00:01.000Z");
        assert_eq!(std::fs::read(electron.join("sentinel")).unwrap(),b"unchanged");
    }

    #[test]
    fn opens_an_existing_conversation_in_a_terminal_with_the_recorded_account_home() {
        let root = std::env::temp_dir()
            .join(format!("runtime-terminal-acc-{}", crate::native::uuid_v4().unwrap()));
        let accounts = crate::agent_accounts::Accounts::new(
            &root,
            std::sync::Arc::new(|_, _, _, _| Ok(Box::new(|| {}))),
            Box::new(|| None),
            Box::new(|_, _| false),
        );
        let work = accounts.add("codex", "Work").unwrap();
        let resolved = format!("codex:gpt-5-account:{}", work.id);
        let acc = crate::agent_accounts::account_from_route(&resolved);
        let env = accounts.launch_env("codex", acc).unwrap();
        let mut pairs: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        pairs.push(("BAD-NAME", "ignored"));
        let script = mac_script_with_env(
            Path::new("codex"),
            &["resume".into(), "thr_work".into()],
            &root,
            &pairs,
        );
        let expected_home = format!("export CODEX_HOME='{}'", accounts.home_for(&work.id).display());
        assert!(script.contains(&expected_home), "{script}");
        assert!(script.contains("export OPENAI_API_KEY=''"), "{script}");
        assert!(!script.contains("BAD-NAME"), "{script}");
        assert!(script.contains("exec 'codex' 'resume' 'thr_work'"), "{script}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
#[path = "mac_terminal_script_case_tests.rs"]
mod mac_terminal_script_case_tests;

#[cfg(test)]
#[path = "what_happens_in_the_terminal_tests.rs"]
mod what_happens_in_the_terminal_tests;

#[cfg(test)]
#[path = "terminal_command_tests.rs"]
mod terminal_command_tests;
