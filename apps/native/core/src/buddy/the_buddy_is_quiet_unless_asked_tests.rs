use super::*;
use crate::buddy::speak::{may_pop, may_speak, speak_command, spoken_line};
use crate::buddy::words::Bubble;
use std::ffi::OsStr;
use std::path::PathBuf;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_store() -> (Temp, Store) {
    let root = std::env::temp_dir().join(format!("locust-buddy-settings-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    (Temp(root), store)
}

#[test]
fn a_new_buddy_is_silent_and_has_no_quiet_hours() {
    let s = BuddySettings::default();
    assert_eq!((s.speak, s.quiet, s.look, s.corner), (false, None, Look::Pet, Corner::BottomRight));
    assert_eq!((s.pet, s.port), (None, crate::buddy::DEFAULT_PORT));
}

#[test]
fn quiet_hours_run_across_midnight() {
    let q = Some(QUIET_DEFAULT);
    assert!(quiet_now(q, 23 * 60));
    assert!(quiet_now(q, 7 * 60 + 59));
    assert!(quiet_now(q, 22 * 60));
    assert!(quiet_now(q, 0));
    // Control: eight in the morning is not quiet, and no quiet hours is never quiet.
    assert!(!quiet_now(q, 8 * 60));
    assert!(!quiet_now(q, 21 * 60 + 59));
    assert!(!quiet_now(None, 23 * 60));
}

#[test]
fn quiet_hours_within_one_day_work_too() {
    let q = Some(Quiet { from_min: 13 * 60, to_min: 14 * 60 });
    assert!(quiet_now(q, 13 * 60));
    assert!(quiet_now(q, 13 * 60 + 30));
    // Control: the end minute, the minute before the start and the middle of the night are not quiet.
    assert!(!quiet_now(q, 14 * 60));
    assert!(!quiet_now(q, 12 * 60 + 59));
    assert!(!quiet_now(q, 2 * 60));
    // The same minute for both ends is never quiet.
    let same = Some(Quiet { from_min: 600, to_min: 600 });
    assert!(!quiet_now(same, 600));
    assert!(!quiet_now(same, 0));
}

#[test]
fn it_speaks_only_when_switched_on_and_not_quiet() {
    let mut s = BuddySettings { speak: true, quiet: Some(QUIET_DEFAULT), ..BuddySettings::default() };
    assert!(may_speak(&s, 12 * 60));
    assert!(!may_speak(&s, 23 * 60));
    assert!(!may_pop(&s, 23 * 60));
    // Control: switched off, it stays silent at noon, and quiet hours do not stop a bubble at noon.
    s.speak = false;
    assert!(!may_speak(&s, 12 * 60));
    assert!(may_pop(&s, 12 * 60));
    // Control: with no quiet hours, a bubble and speech are allowed at night.
    let always = BuddySettings { speak: true, ..BuddySettings::default() };
    assert!(may_pop(&always, 23 * 60) && may_speak(&always, 23 * 60));
}

#[test]
fn a_command_is_never_read_out_past_its_first_words() {
    let line = spoken_line(&Bubble { title: "Claude Code · x needs you".into(), body: "Wants to run: rm -rf build && git push --force origin main".into() });
    assert_eq!(line, "Claude Code · x needs you. Wants to run: rm -rf build &&");
    // Control: a short body is read whole, and an empty body leaves just the title.
    let short = spoken_line(&Bubble { title: "T".into(), body: "  two   words ".into() });
    assert_eq!(short, "T. two words");
    assert_eq!(spoken_line(&Bubble { title: "T".into(), body: "   ".into() }), "T");
}

#[test]
fn settings_come_back_as_they_were_saved() {
    let (_temp, store) = temp_store();
    // Control: before anything is saved, the defaults come back.
    assert_eq!(load(&store), BuddySettings::default());
    let saved = BuddySettings {
        look: Look::DotOnly,
        corner: Corner::TopLeft,
        spot: Some(crate::buddy::spot::Spot { x: 2100.5, y: -80.0 }),
        pet: Some(("codex".into(), "dewey".into())),
        ascii: true,
        desk: false,
        speak: true,
        volume: Volume::Quiet,
        quiet: Some(Quiet { from_min: 23 * 60 + 30, to_min: 6 * 60 + 15 }),
        port: 50_123,
    };
    save(&store, &saved).unwrap();
    assert_eq!(load(&store), saved);
    for corner in [Corner::BottomRight, Corner::BottomLeft, Corner::TopRight, Corner::TopLeft] {
        let next = BuddySettings { corner, ..saved.clone() };
        save(&store, &next).unwrap();
        assert_eq!(load(&store), next);
    }
}

#[test]
fn a_damaged_settings_file_falls_back_to_the_defaults() {
    let (_temp, store) = temp_store();
    std::fs::create_dir_all(store.root()).unwrap();
    let write = |text: &str| std::fs::write(store.root().join(FILE), text).unwrap();
    write(r#"{"look": 7}"#);
    assert_eq!(load(&store), BuddySettings::default());
    write("not json at all");
    assert_eq!(load(&store), BuddySettings::default());
    write("[1, 2]");
    assert_eq!(load(&store), BuddySettings::default());
    // A wrong field takes its own default; the others keep what was saved.
    write(r#"{"look": 7, "speak": true, "corner": "top-right", "port": 0, "quiet": {"from": 5000, "to": 60}, "pet": {"source": "a"}}"#);
    let loaded = load(&store);
    assert_eq!((loaded.look, loaded.speak, loaded.corner), (Look::Pet, true, Corner::TopRight));
    assert_eq!((loaded.port, loaded.quiet, loaded.pet), (crate::buddy::DEFAULT_PORT, None, None));
    // Control: a port out of range is refused and a good port is kept.
    write(r#"{"port": 70000}"#);
    assert_eq!(load(&store).port, crate::buddy::DEFAULT_PORT);
    write(r#"{"port": 4242}"#);
    assert_eq!(load(&store).port, 4242);
    // A spot missing a number, or with one that is not a number, keeps the pet in its corner.
    write(r#"{"spot": {"x": 10}}"#);
    assert_eq!(load(&store).spot, None);
    write(r#"{"spot": {"x": "left", "y": 4}}"#);
    assert_eq!(load(&store).spot, None);
    // Control: a whole spot is kept, off the main screen too.
    write(r#"{"spot": {"x": -900.5, "y": 120}}"#);
    assert_eq!(load(&store).spot, Some(crate::buddy::spot::Spot { x: -900.5, y: 120.0 }));
}

#[test]
fn nothing_is_seeded_from_electrons_folder() {
    let (temp, store) = temp_store();
    std::fs::write(temp.0.join("electron").join(FILE), r#"{"speak": true}"#).unwrap();
    // Control: the file is really there in Electron's folder, yet the buddy ignores it.
    assert!(temp.0.join("electron").join(FILE).exists());
    assert!(!load(&store).speak);
}

#[test]
fn only_a_mac_gets_a_say_command() {
    assert!(speak_command("linux", "hello").is_none());
    assert!(speak_command("windows", "hello").is_none());
    // Control: macOS gets /usr/bin/say with the line as one argument, built but never run here.
    let command = speak_command("macos", "a b; rm -rf ~").unwrap();
    assert_eq!(command.get_program(), OsStr::new("/usr/bin/say"));
    assert_eq!(command.get_args().collect::<Vec<_>>(), [OsStr::new("--"), OsStr::new("a b; rm -rf ~")]);
    // A line that starts with a dash still comes after the `--`, so `say` cannot read it as an option.
    let dashed = speak_command("macos", "-v Bad").unwrap();
    assert_eq!(dashed.get_args().collect::<Vec<_>>(), [OsStr::new("--"), OsStr::new("-v Bad")]);
}
