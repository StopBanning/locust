//! The lines the buddy adds to Claude Code's settings JSON, only when the person presses the button, and the
//! removal of exactly those lines. Pure JSON functions plus careful file writes; nothing here reads the real
//! `~/.claude/settings.json` unless a caller passes that path in.
//!
//! The token never goes into the settings file: the handler tells curl to read its `Authorization` header line
//! from a separate file (`-H @file`), whose text is [`header_file_text`].

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// The header every one of our hooks sends; it is also how we recognise our own lines.
pub const MARK: &str = "X-Locust-Buddy: 1";

/// The Claude Code events the buddy listens to.
pub const EVENTS: [&str; 11] = [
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
];

const NOT_JSON: &str = "Claude Code's settings file is not valid JSON. Nothing was changed.";
const ODD_SHAPE: &str = "Claude Code's settings file keeps its hooks in a form the buddy does not know. Nothing was changed.";
const URL_START: &str = "http://127.0.0.1:";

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

/// A header file path is placed inside single quotes in a shell command, so it may hold spaces but no single quote.
pub fn header_file_is_usable(header_file: &Path) -> Result<(), String> {
    match header_file.to_str() {
        Some(text) if !text.contains('\'') => Ok(()),
        _ => Err("The buddy's header file path has a quote mark or an odd character in it. Nothing was changed.".to_string()),
    }
}

/// One `command` handler. The caller must have checked the path with [`header_file_is_usable`] (this cannot fail,
/// so a path with a single quote would break out of the quotes); [`install`] does check.
pub fn handler(port: u16, header_file: &Path) -> Value {
    let command = format!(
        "/usr/bin/curl -s -m 5 -X POST -H @'{}' -H '{MARK}' -H \"X-Claude-Pid: $PPID\" -H 'Content-Type: application/json' --data-binary @- {URL_START}{port}/claude/hook 2>/dev/null || true",
        header_file.display()
    );
    json!({"type": "command", "command": "/bin/sh", "timeout": 10, "args": ["-c", command]})
}

fn is_ours(handler: &Value) -> bool {
    handler["args"].as_array().is_some_and(|args| args.iter().any(|a| a.as_str().is_some_and(|s| s.contains(MARK))))
}

fn ours_in(group: &Value) -> usize {
    group["hooks"].as_array().map_or(0, |hooks| hooks.iter().filter(|h| is_ours(h)).count())
}

/// The settings with one of our groups on each event. Anything of ours already there is replaced, so a second call
/// changes nothing. The caller must have checked the header file path (see [`handler`]).
pub fn with_ours(settings: &Value, port: u16, header_file: &Path) -> Value {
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
        groups.as_array_mut().expect("made an array above").push(json!({"hooks": [handler(port, header_file)]}));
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
pub fn shown_to_the_person(port: u16, header_file: &Path) -> String {
    let handler = handler(port, header_file);
    let command = handler["args"][1].as_str().unwrap_or_default();
    let events = EVENTS.join(", ");
    let json = serde_json::to_string_pretty(&handler).unwrap_or_default();
    format!(
        "Locust Buddy will add one hook to each of these Claude Code events in your settings file:\n{events}\n\nEach hook runs this command, which sends the event to Locust Buddy on this computer and does nothing if the buddy is not running:\n{command}\n\nThe hook, as it is written to the file:\n{json}\n\nYour own settings and hooks are not changed, and the buddy can take these lines out again. Your login token is not written to the settings file; it stays in {}.\n",
        header_file.display()
    )
}

/// What the settings hold of ours.
#[derive(Debug, PartialEq)]
pub enum Status {
    Absent,
    /// Every event has exactly one of our handlers, all pointing at this port.
    Present { port: u16 },
    /// Some of ours, but not one on every event (or a different count, or different ports).
    Partly,
}

fn port_of(handler: &Value) -> Option<u16> {
    let command = handler["args"].as_array()?.iter().filter_map(Value::as_str).find(|s| s.contains(MARK))?;
    let rest = &command[command.find(URL_START)? + URL_START.len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

pub fn status(settings: &Value) -> Status {
    let mut total = 0;
    let mut every_event_has_one = true;
    let mut ports = Vec::new();
    for event in EVENTS {
        let mut here = 0;
        for group in settings["hooks"][event].as_array().into_iter().flatten() {
            for h in group["hooks"].as_array().into_iter().flatten().filter(|h| is_ours(h)) {
                here += 1;
                ports.push(port_of(h));
            }
        }
        total += here;
        every_event_has_one &= here == 1;
    }
    // Ours on a hooks key that is not one of EVENTS would still be ours.
    let elsewhere = settings["hooks"].as_object().is_some_and(|hooks| {
        hooks.iter().any(|(event, groups)| !EVENTS.contains(&event.as_str()) && groups.as_array().into_iter().flatten().any(|g| ours_in(g) > 0))
    });
    match (total, every_event_has_one && !elsewhere) {
        (0, _) if !elsewhere => Status::Absent,
        (_, true) => match ports.first().copied().flatten() {
            Some(port) if ports.iter().all(|p| *p == Some(port)) => Status::Present { port },
            _ => Status::Partly,
        },
        _ => Status::Partly,
    }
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

fn backup_path(backups: &Path, now: &str) -> PathBuf {
    let safe: String = now.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '-' }).collect();
    backups.join(format!("claude-settings-{safe}.json"))
}

/// Copies the original bytes aside, then replaces the file through a temp file in the same folder and a rename,
/// keeping the original's permissions.
fn write_safely(path: &Path, original: Option<&[u8]>, new: &Value, backup: &Path) -> Result<(), String> {
    let fail = |what: &str, e: std::io::Error| format!("Claude Code's settings file could not be written ({what}: {e}). Nothing was changed.");
    if let Some(original) = original {
        if let Some(dir) = backup.parent() {
            std::fs::create_dir_all(dir).map_err(|e| fail("backup folder", e))?;
        }
        std::fs::write(backup, original).map_err(|e| fail("backup", e))?;
    }
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| fail("settings folder", e))?;
    let mut text = serde_json::to_string_pretty(new).map_err(|e| format!("The settings could not be written: {e}"))?;
    text.push('\n');
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temp = dir.join(format!(".{name}.locust-buddy-{}.tmp", std::process::id()));
    let result = (|| {
        std::fs::write(&temp, text)?;
        if let Ok(meta) = std::fs::metadata(path) {
            std::fs::set_permissions(&temp, meta.permissions())?;
        }
        std::fs::rename(&temp, path)
    })();
    result.map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        fail("write", e)
    })
}

/// Adds our lines to the settings file at `path`. The original is copied to `<backups>/claude-settings-<now>.json`
/// first and that path is returned. When the file did not exist there is nothing to copy, so no backup is made
/// (the returned path then names a file that does not exist) and the file is created holding only our lines.
pub fn install(path: &Path, port: u16, header_file: &Path, backups: &Path, now: &str) -> Result<PathBuf, String> {
    header_file_is_usable(header_file)?;
    let (settings, original) = read_settings(path)?;
    let backup = backup_path(backups, now);
    write_safely(path, original.as_deref(), &with_ours(&settings, port, header_file), &backup)?;
    Ok(backup)
}

/// Takes exactly our lines out of the settings file at `path`, after copying the original to
/// `<backups>/claude-settings-<now>.json`. A missing file, or one with none of ours, is left alone.
pub fn remove(path: &Path, backups: &Path, now: &str) -> Result<(), String> {
    let (settings, original) = read_settings(path)?;
    let cleaned = without_ours(&settings);
    if original.is_none() || cleaned == settings {
        return Ok(());
    }
    write_safely(path, original.as_deref(), &cleaned, &backup_path(backups, now))
}

#[cfg(test)]
#[path = "only_the_person_adds_the_buddy_to_claude_code_tests.rs"]
mod only_the_person_adds_the_buddy_to_claude_code_tests;
