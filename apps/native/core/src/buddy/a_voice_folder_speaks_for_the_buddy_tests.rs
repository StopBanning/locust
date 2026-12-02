use super::*;
use std::path::PathBuf;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn voice_dir(files: &[&str]) -> Temp {
    let root = std::env::temp_dir().join(format!("locust-buddy-voice-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    for file in files {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"RIFF").unwrap();
    }
    Temp(root)
}

#[test]
fn a_state_plays_its_own_lines_in_turn_and_wraps() {
    let dir = voice_dir(&["needs-you/b.wav", "needs-you/a.wav", "done/x.m4a"]);
    let pick = |turn| voice_clip(&dir.0, &BuddyState::NeedsYou, turn).map(|p| p.file_name().unwrap().to_owned());
    assert_eq!((pick(0), pick(1), pick(2)), (Some("a.wav".into()), Some("b.wav".into()), Some("a.wav".into())));
    // Control: a finish plays the finish folder, never an ask's line.
    let done = voice_clip(&dir.0, &BuddyState::Ready, 0).unwrap();
    assert!(done.ends_with("done/x.m4a"), "{done:?}");
}

#[test]
fn only_sound_files_count_and_a_missing_folder_falls_back_to_the_spoken_line() {
    let dir = voice_dir(&["blocked/notes.txt", "blocked/.DS_Store", "needs-you/a.aiff"]);
    assert_eq!(voice_clip(&dir.0, &BuddyState::Blocked, 0), None);
    assert_eq!(voice_clip(&dir.0.join("nowhere"), &BuddyState::NeedsYou, 0), None);
    // Working and idle never speak, even with lines on disk.
    let busy = voice_dir(&["working/a.wav", "idle/a.wav"]);
    assert_eq!((voice_clip(&busy.0, &BuddyState::Working, 0), voice_clip(&busy.0, &BuddyState::Idle, 0)), (None, None));
    // Control: a sound file in its state's folder is found.
    assert!(voice_clip(&dir.0, &BuddyState::NeedsYou, 0).is_some());
}

#[test]
fn a_clip_plays_through_afplay_as_one_argument_at_its_volume_and_only_on_a_mac() {
    let clip = Path::new("/tmp/voice/needs-you/a line.wav");
    let command = play_command("macos", clip, 0.6).unwrap();
    assert_eq!(command.get_program(), "/usr/bin/afplay");
    assert_eq!(command.get_args().collect::<Vec<_>>(), [std::ffi::OsStr::new("-v"), std::ffi::OsStr::new("0.6"), clip.as_os_str()]);
    // Control: full, the file as recorded, is a gain of 1.
    let command = play_command("macos", clip, 1.0).unwrap();
    assert_eq!(command.get_args().nth(1), Some(std::ffi::OsStr::new("1")));
    assert!(play_command("linux", clip, 1.0).is_none());
}
