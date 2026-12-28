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
    if !cfg!(target_os = "macos") {
        return Err(
            "Opening a conversation in a terminal works on Windows, macOS and Linux.".into(),
        );
    }
    use std::io::Write;
    let mut f = store
        .create_new_file_in(
            script.parent().ok_or("Terminal script has no folder")?,
            script
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("Invalid terminal script name")?,
        )
        .map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
    }
    f.write_all(mac_script_with_env(file, args, folder, env).as_bytes())
        .map_err(|e| e.to_string())?;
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
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(64 * 1024 * 1024)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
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
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let codex = std::env::var_os("CODEX_HOME").map(std::path::PathBuf::from).or_else(|| home.as_ref().map(|h| h.join(".codex")));
        Self::new(home.map(|h| h.join(".claude")), codex)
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
        use std::io::Read;
        let path = self.path(runtime, id)?;
        let stamp = std::fs::metadata(&path).ok().map(|m| (m.len(), m.modified().ok()))?;
        if crate::invariants::lock(&self.seen).get(&path) == Some(&stamp) {
            return None;
        }
        let mut text = String::new();
        std::fs::File::open(&path).ok()?.take(64 * 1024 * 1024).read_to_string(&mut text).ok()?;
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
/// own store, the turns it runs, the person's homes.
pub fn catch_up(anchor: &str) -> Result<usize, String> {
    static READER: std::sync::OnceLock<TranscriptReader> = std::sync::OnceLock::new();
    let store = crate::native::store().ok_or("Native data folder is unavailable.")?;
    let facts = CatchUpFacts { store: &store, live: crate::native::running_ids(), reader: READER.get_or_init(TranscriptReader::from_env) };
    catch_up_with(anchor, &facts).map(|caught| caught.imported)
}

/// terminal-catch-up.ts `catchUpTerminal`: what was typed in the terminal on the conversation's session since its
/// newest turn, recorded as the next turns of the conversation, owned by its teammate. The newest tip and the durable
/// watermark keep anything from coming back twice.
pub fn catch_up_with(anchor: &str, facts: &CatchUpFacts) -> Result<CaughtUp, String> {
    let _one = crate::invariants::gate(&CATCHING_UP);
    let unchanged = CaughtUp { imported: 0, latest: anchor.to_owned(), owners: Default::default() };
    let newest = crate::native::real_tip(anchor)?;
    // A running turn is its conversation's newest: nothing continues one.
    if facts.live.iter().any(|id| *id == newest) {
        return Ok(unchanged);
    }
    let (meta, rows) = mission(&newest)?;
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
    let Some(id) = session(&rows) else {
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
    use std::io::Write;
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
        let dir = store.ledger_dir().map_err(|e| e.to_string())?;
        let pending = format!(".{mission}.tmp");
        let mut f = store
            .create_new_file_in(&dir, &pending)
            .map_err(|e| e.to_string())?;
        for record in records {
            writeln!(f, "{record}").map_err(|e| e.to_string())?;
        }
        f.sync_all().map_err(|e| e.to_string())?;
        std::fs::rename(
            dir.join(&pending),
            store.write_path(&mission).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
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
