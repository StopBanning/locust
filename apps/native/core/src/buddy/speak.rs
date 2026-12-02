//! What the buddy says aloud, and when it may say or show anything at all.

use super::board::BuddyState;
use super::settings::{quiet_now, BuddySettings};
use super::words::Bubble;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The person's own recorded lines, in the buddy's store: `buddy-voice/<state>/<line>.wav`. Nothing ships there; it is
/// theirs to fill (a voice they made themselves), and without it the buddy says its line in the system voice.
pub const VOICE_DIR: &str = "buddy-voice";

const SOUND_FILES: [&str; 5] = ["wav", "aiff", "m4a", "mp3", "caf"];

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

/// The folder a state's recorded lines live in. Only what the person is told about speaks: an ask, a stuck turn and a finish.
fn voice_folder(state: &BuddyState) -> Option<&'static str> {
    match state {
        BuddyState::NeedsYou => Some("needs-you"),
        BuddyState::Blocked => Some("blocked"),
        BuddyState::Ready => Some("done"),
        BuddyState::Working | BuddyState::Idle => None,
    }
}

/// The `turn`-th recorded line for `state` (wrapping, in name order, so the same line never plays twice running while
/// there are two), or `None` when the folder holds no sound file.
pub fn voice_clip(dir: &Path, state: &BuddyState, turn: usize) -> Option<PathBuf> {
    let folder = dir.join(voice_folder(state)?);
    let mut clips: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            let hidden = path.file_name().and_then(|n| n.to_str()).is_none_or(|n| n.starts_with('.'));
            let sound = path.extension().and_then(|e| e.to_str()).is_some_and(|e| SOUND_FILES.contains(&e.to_ascii_lowercase().as_str()));
            !hidden && sound && path.is_file()
        })
        .collect();
    clips.sort();
    (!clips.is_empty()).then(|| clips.swap_remove(turn % clips.len()))
}

/// The command that plays a recorded line on this platform, or `None` where the buddy does not speak. The path is one
/// argument and never goes through a shell.
pub fn play_command(platform: &str, clip: &Path, gain: f32) -> Option<Command> {
    if platform != "macos" {
        return None;
    }
    let mut command = Command::new("/usr/bin/afplay");
    command.arg("-v").arg(format!("{gain}")).arg(clip);
    Some(command)
}

#[cfg(test)]
#[path = "a_voice_folder_speaks_for_the_buddy_tests.rs"]
mod a_voice_folder_speaks_for_the_buddy_tests;
