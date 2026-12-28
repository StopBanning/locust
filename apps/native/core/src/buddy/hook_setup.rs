//! The lines the buddy adds to Claude Code's settings JSON, only when the person presses the button, and the
//! removal of exactly those lines. Pure JSON functions plus careful file writes; nothing here reads the real
//! `~/.claude/settings.json` unless a caller passes that path in.
//!
//! The token never goes into the settings file: the handler tells curl to read its `Authorization` header line
//! from a separate file (`-H @file`), whose text is [`header_file_text`].

use super::listener::socket_beside;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// The header every one of our hooks sends; it is also how we recognise our own lines.
pub const MARK: &str = "X-Locust-Buddy: 1";
/// The header a hook sends when it waits for the buddy's answer (a permission ask, Claude's question): the listener
/// holds its reply only for these, so a press on the bubble can answer.
pub const HOLD_MARK: &str = "X-Locust-Buddy-Hold: 1";
/// How long a waiting hook's curl lets the buddy hold its reply, in seconds; the hook's own timeout is a little longer,
/// and the listener lets go a little sooner (`listener::HOLD_FOR`), so the reply always gets back.
pub const HOLD_CURL_S: u64 = 600;

/// The Claude Code events the buddy listens to.
pub const EVENTS: [&str; 16] = [
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PermissionDenied",
    "PostToolUse",
    "PostToolUseFailure",
    "Notification",
    "Stop",
    "StopFailure",
    "Interrupt",
    "SubagentStart",
    "SubagentStop",
    "PreCompact",
    "PostCompact",
];
/// The first this many of [`EVENTS`] are what every buddy has added; an install with only those is an older one.
const FIRST_EVENTS: usize = 11;

const NOT_JSON: &str = "Claude Code's settings file is not valid JSON. Nothing was changed.";
const ODD_SHAPE: &str = "Claude Code's settings file keeps its hooks in a form the buddy does not know. Nothing was changed.";
/// How an older buddy's hooks reached it: a port that any program can take while no buddy runs.
const OLD_URL_START: &str = "http://127.0.0.1:";
/// The longest path a Unix socket can have, on a Mac.
const SOCKET_PATH_MAX: usize = 103;

/// Where Claude Code's settings live: `CLAUDE_CONFIG_DIR` wins (pass its value), else `<home>/.claude`.
pub fn settings_path(home: &Path, config_dir: Option<&str>) -> PathBuf {
    match config_dir {
        Some(dir) if !dir.is_empty() => Path::new(dir).join("settings.json"),
        _ => home.join(".claude").join("settings.json"),
    }
}

/// The text of the header file curl reads with `-H @file`.
pub fn header_file_text(token: &str) -> String {
    format!("Authorization: Bearer {token}\n")
}

/// A header file path is placed inside single quotes in a shell command, so it may hold spaces but no single quote;
/// it must be absolute, because the hook runs from whatever folder Claude Code is in.
pub fn header_file_is_usable(header_file: &Path) -> Result<(), String> {
    match header_file.to_str() {
        Some(text) if !text.contains('\'') && header_file.is_absolute() => {
            let long = socket_beside(header_file).as_os_str().len() > SOCKET_PATH_MAX;
            if long { Err("The folder the buddy keeps its files in has too long a path. Nothing was changed.".to_string()) } else { Ok(()) }
        }
        _ => Err("The buddy's header file path has a quote mark or an odd character in it, or is not a full path. Nothing was changed.".to_string()),
    }
}

/// The curl every hook runs, up to its headers: only over the buddy's private line, whatever proxy or curl settings the
/// person has.
fn curl(seconds: u64, header_file: &Path) -> String {
    format!("/usr/bin/curl -q -s --noproxy '*' --unix-socket '{}' -m {seconds} -X POST -H @'{}'", socket_beside(header_file).display(), header_file.display())
}

const POSTS: &str = "-H \"X-Claude-Pid: $PPID\" -H 'Content-Type: application/json' --data-binary @- http://localhost/claude/hook 2>/dev/null || true";

/// One `command` handler. The caller must have checked the path with [`header_file_is_usable`] (this cannot fail,
/// so a path with a single quote would break out of the quotes); [`install`] does check.
pub fn handler(header_file: &Path) -> Value {
    let command = format!("{} -H '{MARK}' {POSTS}", curl(5, header_file));
    json!({"type": "command", "command": "/bin/sh", "timeout": 10, "args": ["-c", command]})
}

/// The handler for a hook that waits for the buddy's answer: the same post, marked [`HOLD_MARK`], with curl allowed to
/// wait [`HOLD_CURL_S`]. What the buddy answers is the hook's output; an empty answer changes nothing in Claude Code.
/// With no buddy listening it returns at once, as every handler does.
pub fn held_handler(header_file: &Path) -> Value {
    let command = format!("{} -H '{MARK}' -H '{HOLD_MARK}' {POSTS}", curl(HOLD_CURL_S, header_file));
    json!({"type": "command", "command": "/bin/sh", "timeout": HOLD_CURL_S + 10, "args": ["-c", command]})
}

/// Our groups on one event: one handler each, except that a permission ask waits for the bubble, and `PreToolUse`
/// has a second, waiting group for Claude's multiple-choice question only.
pub fn groups_for(event: &str, header_file: &Path) -> Vec<Value> {
    match event {
        "PermissionRequest" => vec![json!({"hooks": [held_handler(header_file)]})],
        "PreToolUse" => vec![json!({"hooks": [handler(header_file)]}), json!({"matcher": "AskUserQuestion", "hooks": [held_handler(header_file)]})],
        _ => vec![json!({"hooks": [handler(header_file)]})],
    }
}

fn is_ours(handler: &Value) -> bool {
    handler["args"].as_array().is_some_and(|args| args.iter().any(|a| a.as_str().is_some_and(|s| s.contains(MARK))))
}

fn ours_in(group: &Value) -> usize {
    group["hooks"].as_array().map_or(0, |hooks| hooks.iter().filter(|h| is_ours(h)).count())
}

/// The settings with one of our groups on each event. Anything of ours already there is replaced, so a second call
/// changes nothing. The caller must have checked the header file path (see [`handler`]).
pub fn with_ours(settings: &Value, header_file: &Path) -> Value {
    let mut out = without_ours(settings);
    if !out.is_object() {
        out = Value::Object(Map::new());
    }
    let root = out.as_object_mut().expect("made an object above");
    if !root.get("hooks").is_some_and(Value::is_object) {
        root.insert("hooks".to_string(), Value::Object(Map::new()));
    }
    let hooks = root.get_mut("hooks").and_then(Value::as_object_mut).expect("made an object above");
    for event in EVENTS {
        let groups = hooks.entry(event.to_string()).or_insert_with(|| json!([]));
        if !groups.is_array() {
            *groups = json!([]);
        }
        groups.as_array_mut().expect("made an array above").extend(groups_for(event, header_file));
    }
    out
}

/// The settings with none of our handlers. A group or an event that our removal leaves empty goes too, and so does
/// `hooks` when nothing is left in it; everything else, `permissions` included, is untouched.
pub fn without_ours(settings: &Value) -> Value {
    let mut out = settings.clone();
    let Some(root) = out.as_object_mut() else { return out };
    let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) else { return out };
    let mut emptied_events = Vec::new();
    for (event, groups) in hooks.iter_mut() {
        let Some(list) = groups.as_array_mut() else { continue };
        let mut changed = false;
        let mut kept = Vec::with_capacity(list.len());
        for mut group in list.drain(..) {
            if ours_in(&group) == 0 {
                kept.push(group);
                continue;
            }
            changed = true;
            let handlers = group["hooks"].as_array_mut().expect("ours_in found handlers here");
            handlers.retain(|h| !is_ours(h));
            if !handlers.is_empty() {
                kept.push(group);
            }
        }
        if changed && kept.is_empty() {
            emptied_events.push(event.clone());
        }
        *list = kept;
    }
    for event in emptied_events {
        hooks.remove(&event);
    }
    if hooks.is_empty() {
        root.remove("hooks");
    }
    out
}

/// Exactly what [`install`] adds, in words and JSON, for the person to read before they press the button.
pub fn shown_to_the_person(header_file: &Path) -> String {
    let handler = handler(header_file);
    let held = held_handler(header_file);
    let command = handler["args"][1].as_str().unwrap_or_default();
    let waits = held["args"][1].as_str().unwrap_or_default();
    let events = EVENTS.join(", ");
    let json = serde_json::to_string_pretty(&handler).unwrap_or_default();
    let minutes = HOLD_CURL_S / 60;
    format!(
        "Locust Buddy will add one hook to each of these Claude Code events in your settings file:\n{events}\n\nEach hook runs this command, which sends the event to Locust Buddy through a folder only your account can open, and does nothing if the buddy is not running:\n{command}\n\nThe hook, as it is written to the file:\n{json}\n\nTwo of them wait for your answer on the bubble, for up to {minutes} minutes: the PermissionRequest hook, and a second PreToolUse hook for Claude's multiple-choice questions only. You can still answer a permission in Claude Code at any time, and whichever comes first counts. A question appears in Claude Code once its bubble is closed or you press Open. They run this command:\n{waits}\n\nYour own settings and hooks are not changed, and the buddy can take these lines out again. Your login token is not written to the settings file; it stays in {}.\n",
        header_file.display()
    )
}

/// What the settings hold of ours.
#[derive(Debug, PartialEq)]
pub enum Status {
    Absent,
    /// Exactly what this buddy adds.
    Present,
    /// Ours on every event an older buddy added, all over one line, but not the lines this buddy adds now: adding again
    /// updates them.
    Outdated,
    /// Some of ours, but not on every event (or over different lines).
    Partly,
}

/// How one of our hooks reaches the buddy.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Line {
    Private,
    Port(u16),
}

fn line_of(handler: &Value) -> Option<Line> {
    let command = handler["args"].as_array()?.iter().filter_map(Value::as_str).find(|s| s.contains(MARK))?;
    let Some(at) = command.find(OLD_URL_START) else { return command.contains("--unix-socket").then_some(Line::Private) };
    let digits: String = command[at + OLD_URL_START.len()..].chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().map(Line::Port)
}

/// The port an older buddy's hooks in these settings still post to, if any do.
pub fn old_port(settings: &Value) -> Option<u16> {
    let groups = settings["hooks"].as_object()?.values().flat_map(|groups| groups.as_array().into_iter().flatten());
    groups.flat_map(|group| group["hooks"].as_array().into_iter().flatten()).filter(|h| is_ours(h)).find_map(|h| match line_of(h) {
        Some(Line::Port(port)) => Some(port),
        _ => None,
    })
}

pub fn status(settings: &Value) -> Status {
    let mut total = 0;
    let (mut every_event_has_ours, mut every_first_one) = (true, true);
    let mut lines = Vec::new();
    for (at, event) in EVENTS.into_iter().enumerate() {
        let mut here = 0;
        for group in settings["hooks"][event].as_array().into_iter().flatten() {
            for h in group["hooks"].as_array().into_iter().flatten().filter(|h| is_ours(h)) {
                here += 1;
                lines.push(line_of(h));
            }
        }
        total += here;
        every_event_has_ours &= here > 0;
        every_first_one &= here > 0 || at >= FIRST_EVENTS;
    }
    // Ours on a hooks key that is not one of EVENTS would still be ours.
    let elsewhere = settings["hooks"].as_object().is_some_and(|hooks| {
        hooks.iter().any(|(event, groups)| !EVENTS.contains(&event.as_str()) && groups.as_array().into_iter().flatten().any(|g| ours_in(g) > 0))
    });
    if total == 0 && !elsewhere {
        return Status::Absent;
    }
    let one_line = lines.first().copied().flatten().is_some_and(|line| lines.iter().all(|l| *l == Some(line)));
    match one_line && every_first_one && !elsewhere {
        true => {
            // Exactly the groups this buddy adds: anything else of ours is an older install.
            let ours_now = |event: &str| -> Vec<Value> {
                settings["hooks"][event].as_array().into_iter().flatten().filter(|g| ours_in(g) > 0).cloned().collect()
            };
            let header = header_of(settings).unwrap_or_default();
            if every_event_has_ours && EVENTS.iter().all(|event| ours_now(event) == groups_for(event, Path::new(&header))) {
                Status::Present
            } else {
                Status::Outdated
            }
        }
        false => Status::Partly,
    }
}

/// The header file our installed lines read, so the lines can be compared with what this buddy would add.
fn header_of(settings: &Value) -> Option<String> {
    let hooks = settings["hooks"].as_object()?;
    let command = hooks.values().flat_map(|g| g.as_array().into_iter().flatten()).flat_map(|g| g["hooks"].as_array().into_iter().flatten()).filter(|h| is_ours(h)).find_map(|h| h["args"][1].as_str())?;
    let rest = &command[command.find("-H @'")? + 5..];
    Some(rest[..rest.find('\'')?].to_owned())
}

/// Reads the settings file: missing means `{}`; anything that is not a JSON object, or keeps `hooks` in a form we
/// would have to overwrite, is refused. Returns the parsed value and the original bytes when the file existed.
fn read_settings(path: &Path) -> Result<(Value, Option<Vec<u8>>), String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("Claude Code's settings file could not be read ({e}). Nothing was changed.")),
    };
    let value = match &bytes {
        None => json!({}),
        Some(b) => serde_json::from_slice::<Value>(b).map_err(|_| NOT_JSON.to_string())?,
    };
    if !value.is_object() {
        return Err(NOT_JSON.to_string());
    }
    match value.get("hooks") {
        None => {}
        Some(Value::Object(hooks)) if hooks.values().all(Value::is_array) => {}
        Some(_) => return Err(ODD_SHAPE.to_string()),
    }
    Ok((value, bytes))
}

/// Creates a new file that nobody else can read before it is complete: `create_new` refuses an existing file or a
/// planted symlink at the name, and on unix the file is made with `mode` from the start.
fn create_private(path: &Path, mode: u32) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    options.open(path)
}

/// Copies the original bytes to `<backups>/claude-settings-<now>.json` (owner-only); when that name is taken, a
/// numeric suffix is added so an earlier original is never overwritten. Returns the path made.
fn write_backup(backups: &Path, now: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    std::fs::create_dir_all(backups)?;
    let safe: String = now.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '-' }).collect();
    for n in 0u32.. {
        let name = if n == 0 { format!("claude-settings-{safe}.json") } else { format!("claude-settings-{safe}-{n}.json") };
        let path = backups.join(name);
        match create_private(&path, 0o600) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(bytes) {
                    let _ = std::fs::remove_file(&path);
                    return Err(e);
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!("the suffix loop only ends by returning")
}

/// The file to replace: a symlinked settings file (a dotfile manager's) is written through to its target, so the link
/// survives.
fn real_target(path: &Path) -> std::io::Result<PathBuf> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => std::fs::canonicalize(path),
        _ => Ok(path.to_path_buf()),
    }
}

/// Copies the original bytes aside (when there is an original), then replaces the file through a private temp file in
/// the same folder and a rename, keeping the original's permissions. Returns the backup path, or `None` without one.
fn write_safely(path: &Path, original: Option<&[u8]>, new: &Value, backups: &Path, now: &str) -> Result<Option<PathBuf>, String> {
    use std::io::Write;
    static NEXT_TEMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let fail = |what: &str, e: std::io::Error| format!("Claude Code's settings file could not be written ({what}: {e}). Nothing was changed.");
    let target = real_target(path).map_err(|e| fail("symlink", e))?;
    let backup = match original {
        Some(bytes) => Some(write_backup(backups, now, bytes).map_err(|e| fail("backup", e))?),
        None => None,
    };
    let dir = target.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| fail("settings folder", e))?;
    let mut text = serde_json::to_string_pretty(new).map_err(|e| format!("The settings could not be written: {e}"))?;
    text.push('\n');
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let unique = NEXT_TEMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = dir.join(format!(".{name}.locust-buddy-{}-{unique}-{nanos}.tmp", std::process::id()));
    let original_permissions = std::fs::metadata(&target).ok().map(|m| m.permissions());
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        original_permissions.as_ref().map_or(0o600, |p| p.mode() & 0o777)
    };
    #[cfg(not(unix))]
    let mode = 0o600;
    let result = (|| {
        create_private(&temp, mode)?.write_all(text.as_bytes())?;
        if let Some(permissions) = original_permissions {
            std::fs::set_permissions(&temp, permissions)?;
        }
        std::fs::rename(&temp, &target)
    })();
    match result {
        Ok(()) => Ok(backup),
        Err(e) => {
            let _ = std::fs::remove_file(&temp);
            Err(fail("write", e))
        }
    }
}

/// Adds our lines to the settings file at `path`. The original is copied (owner-only) to
/// `<backups>/claude-settings-<now>.json`, with a numeric suffix if that name is taken, and the path made is returned.
/// When the file did not exist there is nothing to copy, so no backup is made (the returned path then names a file
/// that does not exist) and the file is created, owner-only, holding only our lines. A symlinked settings file is
/// written through to its target.
pub fn install(path: &Path, header_file: &Path, backups: &Path, now: &str) -> Result<PathBuf, String> {
    header_file_is_usable(header_file)?;
    let (settings, original) = read_settings(path)?;
    let made = write_safely(path, original.as_deref(), &with_ours(&settings, header_file), backups, now)?;
    Ok(made.unwrap_or_else(|| backups.join(format!("claude-settings-{now}.json"))))
}

/// Takes exactly our lines out of the settings file at `path`, after copying the original to the backups folder as
/// [`install`] does. Nothing is written, and no backup made, unless at least one of our lines is there.
pub fn remove(path: &Path, backups: &Path, now: &str) -> Result<(), String> {
    let (settings, original) = read_settings(path)?;
    if original.is_none() || status(&settings) == Status::Absent {
        return Ok(());
    }
    write_safely(path, original.as_deref(), &without_ours(&settings), backups, now).map(|_| ())
}

#[cfg(test)]
#[path = "only_the_person_adds_the_buddy_to_claude_code_tests.rs"]
mod only_the_person_adds_the_buddy_to_claude_code_tests;
