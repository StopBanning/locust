//! What the buddy says aloud, and when it may say or show anything at all.

use super::settings::{quiet_now, BuddySettings};
use super::words::Bubble;
use std::process::Command;

const WORDS_OF_THE_BODY: usize = 7;

/// The title, then only the first seven words of the body (the plan's example ends at "&&", the seventh), so a command is never read out in full.
pub fn spoken_line(bubble: &Bubble) -> String {
    let body: Vec<&str> = bubble.body.split_whitespace().take(WORDS_OF_THE_BODY).collect();
    if body.is_empty() {
        bubble.title.clone()
    } else {
        format!("{}. {}", bubble.title, body.join(" "))
    }
}

/// The command that speaks `line` on this platform, or `None` where the buddy does not speak. The line is one
/// argument after `--` (so a line starting with "-" is never read as an option) and never goes through a shell. The caller decides when to run it; this only builds it.
pub fn speak_command(platform: &str, line: &str) -> Option<Command> {
    if platform != "macos" {
        return None;
    }
    let mut command = Command::new("/usr/bin/say");
    command.arg("--").arg(line);
    Some(command)
}

/// A bubble may pop up outside quiet hours.
pub fn may_pop(settings: &BuddySettings, minute_of_day: u16) -> bool {
    !quiet_now(settings.quiet, minute_of_day)
}

/// The buddy speaks only when it is switched on and it is not quiet.
pub fn may_speak(settings: &BuddySettings, minute_of_day: u16) -> bool {
    settings.speak && may_pop(settings, minute_of_day)
}
