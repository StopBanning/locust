use super::*;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A fresh empty folder under the system temp folder; never anywhere near the real `~/.claude`.
fn temp_folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lbh-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn persons_own() -> Value {
    json!({"permissions": {"allow": ["Bash(ls:*)"]}, "model": "opus", "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "say done"}]}]}})
}

#[test]
fn the_buddy_adds_one_line_to_each_event_and_nothing_else() {
    let before = json!({"permissions": {"allow": ["Bash(ls:*)"]}, "model": "opus"});
    let after = with_ours(&before, Path::new("/tmp/h"));
    assert_eq!(after["permissions"], before["permissions"]);
    assert_eq!(after["model"], "opus");
    for event in EVENTS {
        // PreToolUse has a second group, for Claude's multiple-choice questions only.
        let groups = if event == "PreToolUse" { 2 } else { 1 };
        assert_eq!(after["hooks"][event].as_array().unwrap().len(), groups, "{event}");
    }
    assert_eq!(after["hooks"].as_object().unwrap().len(), EVENTS.len());
}

#[test]
fn only_an_ask_and_a_question_wait_for_the_bubble() {
    let after = with_ours(&json!({}), Path::new("/tmp/h"));
    let held = |event: &str, group: usize| after["hooks"][event][group]["hooks"][0]["args"][1].as_str().unwrap().contains(HOLD_MARK);
    assert!(held("PermissionRequest", 0));
    assert!(held("PreToolUse", 1));
    assert_eq!(after["hooks"]["PreToolUse"][1]["matcher"], "AskUserQuestion");
    let waiting = &after["hooks"]["PermissionRequest"][0]["hooks"][0];
    assert!(waiting["args"][1].as_str().unwrap().contains(&format!("-m {HOLD_CURL_S} ")));
    assert!(waiting["timeout"].as_u64().unwrap() > HOLD_CURL_S, "the hook outlasts its curl");
    // Every other event posts and goes, as before.
    for event in EVENTS.iter().filter(|e| **e != "PermissionRequest") {
        assert!(!held(event, 0), "{event}");
        assert_eq!(after["hooks"][event][0]["hooks"][0]["timeout"], 10, "{event}");
    }
}

/// The line every buddy before the private one added, quick or waiting for an answer.
fn port_handler(waits: bool, port: u16, header_file: &Path) -> Value {
    let (seconds, hold) = if waits { (HOLD_CURL_S, format!(" -H '{HOLD_MARK}'")) } else { (5, String::new()) };
    json!({"type": "command", "command": "/bin/sh", "timeout": if waits { seconds + 10 } else { 10 }, "args": ["-c", format!("/usr/bin/curl -s -m {seconds} -X POST -H @'{}' -H '{MARK}'{hold} -H \"X-Claude-Pid: $PPID\" -H 'Content-Type: application/json' --data-binary @- http://127.0.0.1:{port}/claude/hook 2>/dev/null || true", header_file.display())]})
}

#[test]
fn lines_that_post_to_a_port_are_offered_an_update_and_none_is_left_after_it() {
    let header = Path::new("/tmp/h");
    let mut old = persons_own();
    for event in &EVENTS[..FIRST_EVENTS] {
        old["hooks"][event] = match *event {
            "PermissionRequest" => json!([{"hooks": [port_handler(true, 47_615, header)]}]),
            "PreToolUse" => json!([{"hooks": [port_handler(false, 47_615, header)]}, {"matcher": "AskUserQuestion", "hooks": [port_handler(true, 47_615, header)]}]),
            _ => json!([{"hooks": [port_handler(false, 47_615, header)]}]),
        };
    }
    assert_eq!((status(&old), old_port(&old)), (Status::Outdated, Some(47_615)));
    let updated = with_ours(&old, header);
    assert_eq!((status(&updated), old_port(&updated)), (Status::Present, None));
    assert!(!updated.to_string().contains("127.0.0.1"));
    // Control: some of each is a broken install, and the port is still named.
    old["hooks"]["Stop"] = json!([{"hooks": [handler(header)]}]);
    assert_eq!((status(&old), old_port(&old)), (Status::Partly, Some(47_615)));
    assert_eq!(old_port(&persons_own()), None);
}

#[test]
fn a_folder_too_deep_for_the_private_line_is_said_before_anything_is_written() {
    let deep = |n: usize| Path::new("/").join("d".repeat(n)).join("header");
    assert!(header_file_is_usable(&deep(85)).is_ok());
    assert!(header_file_is_usable(&deep(90)).is_err());
}

#[test]
fn an_older_buddys_lines_read_as_outdated_until_added_again() {
    // The lines an older buddy added: one quick handler on every event, the ask included.
    let mut old = json!({"hooks": {}});
    for event in EVENTS {
        old["hooks"][event] = json!([{"hooks": [handler(Path::new("/tmp/h"))]}]);
    }
    assert_eq!(status(&old), Status::Outdated);
    let updated = with_ours(&old, Path::new("/tmp/h"));
    assert_eq!(status(&updated), Status::Present);
    // Control: removing them leaves nothing of ours.
    assert_eq!(status(&without_ours(&updated)), Status::Absent);
}

#[test]
fn an_install_from_before_the_desk_is_offered_an_update_and_not_only_removal() {
    let mut old = with_ours(&json!({}), Path::new("/tmp/h"));
    for newer in ["Interrupt", "SubagentStart", "SubagentStop", "PreCompact", "PostCompact"] {
        assert!(old["hooks"].as_object_mut().unwrap().remove(newer).is_some(), "{newer}");
    }
    assert_eq!(status(&old), Status::Outdated);
    assert_eq!(status(&with_ours(&old, Path::new("/tmp/h"))), Status::Present);
    // Control: one of the first events gone is a broken install.
    old["hooks"].as_object_mut().unwrap().remove("Stop");
    assert_eq!(status(&old), Status::Partly);
}

#[test]
fn the_persons_own_hooks_stay_where_they_are() {
    let before = persons_own();
    let after = with_ours(&before, Path::new("/tmp/h"));
    let stop = after["hooks"]["Stop"].as_array().unwrap();
    assert_eq!(stop.len(), 2);
    assert_eq!(stop[0], before["hooks"]["Stop"][0]);
    assert!(ours_in(&stop[1]) == 1);
    assert_eq!(without_ours(&after), before);
    // Control: a group of theirs on an event we do not use is untouched too.
    let odd = json!({"hooks": {"TeammateIdle": [{"matcher": "x", "hooks": []}]}});
    assert_eq!(with_ours(&odd, Path::new("/tmp/h"))["hooks"]["TeammateIdle"], odd["hooks"]["TeammateIdle"]);
}

#[test]
fn adding_twice_is_the_same_as_adding_once() {
    for before in [json!({}), persons_own()] {
        let once = with_ours(&before, Path::new("/tmp/h"));
        assert_eq!(with_ours(&once, Path::new("/tmp/h")), once);
        // Control: another place replaces ours rather than adding a second line.
        let moved = with_ours(&once, Path::new("/tmp/other/h"));
        assert_eq!(moved["hooks"]["Stop"].as_array().unwrap().len(), once["hooks"]["Stop"].as_array().unwrap().len());
        assert_ne!(moved, once);
        assert_eq!(status(&moved), Status::Present);
    }
}

#[test]
fn taking_it_out_leaves_the_file_as_it_was() {
    let before_all = [json!({}), persons_own(), json!({"permissions": {"allow": ["Bash(ls:*)"]}, "model": "opus"})];
    for before in before_all {
        let added = with_ours(&before, Path::new("/tmp/h"));
        assert_ne!(added, before);
        assert_eq!(without_ours(&added), before, "{before}");
    }
    // Control: an empty `hooks` of the person's cannot be told from the one we created, so it goes with ours.
    assert_eq!(without_ours(&with_ours(&json!({"hooks": {}}), Path::new("/tmp/h"))), json!({}));
}

#[test]
fn a_file_that_is_not_json_is_never_written() {
    let dir = temp_folder();
    let settings = dir.join("settings.json");
    let backups = dir.join("backups");
    let header = dir.join("header");
    std::fs::write(&settings, "{ not json").unwrap();
    let err = install(&settings, &header, &backups, "t1").unwrap_err();
    assert_eq!(err, "Claude Code's settings file is not valid JSON. Nothing was changed.");
    assert_eq!(std::fs::read(&settings).unwrap(), b"{ not json");
    assert!(!backups.exists());
    assert_eq!(remove(&settings, &backups, "t1").unwrap_err(), err);
    assert!(!backups.exists());
    // Control: "{}" installs and a backup exists.
    std::fs::write(&settings, "{}").unwrap();
    let backup = install(&settings, &header, &backups, "t2").unwrap();
    assert_eq!(std::fs::read(&backup).unwrap(), b"{}");
    assert_ne!(std::fs::read(&settings).unwrap(), b"{}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_missing_file_is_created_with_only_the_buddys_lines() {
    let dir = temp_folder();
    let settings = dir.join("nested").join("settings.json");
    let header = dir.join("header");
    install(&settings, &header, &dir.join("backups"), "t1").unwrap();
    let written: Value = serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
    assert_eq!(written, with_ours(&json!({}), &header));
    assert_eq!(status(&written), Status::Present);
    assert!(std::fs::read_to_string(&settings).unwrap().ends_with("}\n"));
    // Control: a file that exists gets a backup and keeps its permissions.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&settings, std::fs::Permissions::from_mode(0o600)).unwrap();
        let backup = install(&settings, &header, &dir.join("backups"), "t2").unwrap();
        assert!(backup.exists());
        assert_eq!(std::fs::metadata(&settings).unwrap().permissions().mode() & 0o777, 0o600);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_hand_edited_install_still_comes_out_cleanly() {
    let dir = temp_folder();
    let settings = dir.join("settings.json");
    let header = dir.join("header");
    let mut edited = with_ours(&persons_own(), &header);
    assert_eq!(status(&edited), Status::Present);
    let hooks = edited["hooks"].as_object_mut().unwrap();
    for event in ["SessionEnd", "PreToolUse", "Notification"] {
        hooks.remove(event);
    }
    assert_eq!(status(&edited), Status::Partly);
    std::fs::write(&settings, serde_json::to_string_pretty(&edited).unwrap()).unwrap();
    remove(&settings, &dir.join("backups"), "t1").unwrap();
    let after: Value = serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
    assert_eq!(after, persons_own());
    assert_eq!(status(&after), Status::Absent);
    // Control: a person's own settings with none of ours read as absent, and are not rewritten by remove.
    let before = std::fs::read(&settings).unwrap();
    remove(&settings, &dir.join("backups"), "t2").unwrap();
    assert_eq!(std::fs::read(&settings).unwrap(), before);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_person_is_shown_exactly_what_is_added() {
    let header = Path::new("/Users/x/Library/Application Support/Locust/buddy header");
    let shown = shown_to_the_person(header);
    let handler = handler(header);
    assert!(shown.contains(handler["args"][1].as_str().unwrap()));
    for event in EVENTS {
        assert!(shown.contains(event), "{event}");
    }
    // Control: nothing is claimed for an event we do not use, and the token is not mentioned.
    assert!(!shown.contains("TeammateIdle"));
    assert!(!shown.contains("Bearer"));
}

#[test]
fn the_token_is_never_in_the_settings_file() {
    let token = "tok-0123456789abcdef";
    let dir = temp_folder();
    let header = dir.join("header");
    let text = with_ours(&json!({}), &header).to_string();
    assert!(!text.contains(token));
    assert!(!text.contains("Bearer"));
    // Control: the token is in the header file's text, which is where curl reads it from.
    assert_eq!(header_file_text(token), format!("Authorization: Bearer {token}\n"));
    // Compare the actual JSON spelling of the argument fragment. A Windows
    // path's backslashes are necessarily escaped in the serialized settings.
    // The parsed command must still contain the exact unescaped path.
    let fragment = format!("@'{}'", header.display());
    let escaped = serde_json::to_string(&fragment).unwrap();
    assert!(text.contains(&escaped[1..escaped.len() - 1]));
    let parsed: Value = serde_json::from_str(&text).unwrap();
    for event in EVENTS {
        for group in parsed["hooks"][event].as_array().unwrap() {
            assert!(group["hooks"][0]["args"][1].as_str().unwrap().contains(&fragment));
        }
    }
    // A header file path with a quote in it is refused, and nothing is written.
    let quoted = dir.join("it's");
    let settings = dir.join("settings.json");
    assert!(install(&settings, &quoted, &dir.join("backups"), "t1").is_err());
    assert!(!settings.exists());
    // A relative header file path is refused too; Control: the absolute one is fine.
    assert!(install(&settings, Path::new("header"), &dir.join("backups"), "t1").is_err());
    assert!(!settings.exists());
    assert!(header_file_is_usable(&header).is_ok());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn the_backup_and_the_new_file_are_private_and_no_earlier_backup_is_lost() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_folder();
    let settings = dir.join("settings.json");
    let backups = dir.join("backups");
    let header = dir.join("header");
    std::fs::write(&settings, "{\"model\": \"first\"}").unwrap();
    std::fs::set_permissions(&settings, std::fs::Permissions::from_mode(0o640)).unwrap();
    let first = install(&settings, &header, &backups, "same").unwrap();
    assert_eq!(std::fs::metadata(&first).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(&settings).unwrap().permissions().mode() & 0o777, 0o640);
    // The same stamp again must not overwrite the first original.
    let second = install(&settings, &header, &backups, "same").unwrap();
    assert_ne!(first, second);
    assert_eq!(std::fs::read_to_string(&first).unwrap(), "{\"model\": \"first\"}");
    // Control: a created file is owner-only.
    let fresh = dir.join("fresh.json");
    install(&fresh, &header, &backups, "t").unwrap();
    assert_eq!(std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777, 0o600);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_symlinked_settings_file_stays_a_link() {
    let dir = temp_folder();
    let target = dir.join("dotfiles").join("settings.json");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, serde_json::to_string(&persons_own()).unwrap()).unwrap();
    let link = dir.join("settings.json");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let header = dir.join("header");
    let backups = dir.join("backups");
    install(&link, &header, &backups, "t1").unwrap();
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    // Control: the target's content is what changed.
    let in_target: Value = serde_json::from_slice(&std::fs::read(&target).unwrap()).unwrap();
    assert_eq!(status(&in_target), Status::Present);
    remove(&link, &backups, "t2").unwrap();
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    let in_target: Value = serde_json::from_slice(&std::fs::read(&target).unwrap()).unwrap();
    assert_eq!(in_target, persons_own());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn taking_out_what_is_not_there_writes_nothing() {
    let dir = temp_folder();
    let settings = dir.join("settings.json");
    let backups = dir.join("backups");
    std::fs::write(&settings, "{\"hooks\": {}}").unwrap();
    remove(&settings, &backups, "t1").unwrap();
    assert_eq!(std::fs::read(&settings).unwrap(), b"{\"hooks\": {}}");
    assert!(!backups.exists());
    // Control: with one of ours present, remove does rewrite and back up.
    let header = dir.join("header");
    std::fs::write(&settings, serde_json::to_string(&with_ours(&json!({"hooks": {}}), &header)).unwrap()).unwrap();
    remove(&settings, &backups, "t2").unwrap();
    assert!(backups.exists());
    assert_eq!(status(&serde_json::from_slice::<Value>(&std::fs::read(&settings).unwrap()).unwrap()), Status::Absent);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_hook_is_silent_when_no_buddy_is_listening() {
    let dir = temp_folder();
    let hook = handler(&dir.join("missing header"));
    let args: Vec<&str> = hook["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    let started = std::time::Instant::now();
    let mut child = Command::new(hook["command"].as_str().unwrap()).args(&args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().unwrap();
        let _ = stdin.write_all(br#"{"a":1}"#);
    }
    let out = child.wait_with_output().unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty(), "{:?}", String::from_utf8_lossy(&out.stdout));
    assert!(out.stderr.is_empty(), "{:?}", String::from_utf8_lossy(&out.stderr));
    // Control: the same command line really does try curl (it is not an empty command).
    assert!(args[1].contains("/usr/bin/curl") && args[1].contains("/claude/hook"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_settings_file_is_found_where_claude_code_keeps_it() {
    let home = Path::new("/made/up/home");
    assert_eq!(settings_path(home, None), Path::new("/made/up/home/.claude/settings.json"));
    assert_eq!(settings_path(home, Some("/made/up/cfg")), Path::new("/made/up/cfg/settings.json"));
    // Control: an empty variable counts as unset.
    assert_eq!(settings_path(home, Some("")), Path::new("/made/up/home/.claude/settings.json"));
}
