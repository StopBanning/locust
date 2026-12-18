use super::*;
use std::io::Write;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn folder(name: &str) -> Folder {
    let dir = std::env::temp_dir().join(format!("locust-other-app-starts-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Folder(dir)
}

// A store that moves (another profile, a test's own store) is read as it is: what the new folder already holds is not
// a conversation started while the window ran.
#[test]
fn a_folder_looked_at_for_the_first_time_announces_nothing_it_already_holds() {
    let one = folder("one");
    let two = folder("two");
    std::fs::write(one.0.join("mission_a.jsonl"), "{}\n").unwrap();
    std::fs::write(two.0.join("mission_b.jsonl"), "{}\n").unwrap();
    let mut seen = Seen::default();
    assert!(!seen.look(Some(one.0.clone())), "the first look only takes what is there");
    assert!(!seen.look(Some(two.0.clone())), "the store moved: its conversations are not new starts");
    assert!(!seen.look(Some(two.0.clone())), "nothing changed in it");
    std::fs::write(two.0.join("mission_c.jsonl"), "{}\n").unwrap();
    assert!(seen.look(Some(two.0.clone())), "a conversation written after the look is new");
    assert!(!seen.look(Some(two.0.clone())), "and announced once");
}

// A conversation's file can appear empty and get its first record later. Writing into a file that is already there
// does not change the folder's own time, so while a file is empty the folder is read again on every look.
#[test]
fn a_conversation_whose_file_was_empty_is_announced_once_its_record_lands() {
    let dir = folder("empty-then-written");
    std::fs::write(dir.0.join("mission_a.jsonl"), "{}\n").unwrap();
    let mut seen = Seen::default();
    assert!(!seen.look(Some(dir.0.clone())), "the first look only takes what is there");
    std::fs::write(dir.0.join("mission_b.jsonl"), "").unwrap();
    assert!(!seen.look(Some(dir.0.clone())), "an empty file is not yet a conversation");
    let folder_time = std::fs::metadata(&dir.0).unwrap().modified().unwrap();
    std::fs::OpenOptions::new().append(true).open(dir.0.join("mission_b.jsonl")).unwrap().write_all(b"{}\n").unwrap();
    assert_eq!(std::fs::metadata(&dir.0).unwrap().modified().unwrap(), folder_time, "the folder's time did not move");
    assert!(seen.look(Some(dir.0.clone())), "its first record makes it a new conversation");
    assert!(!seen.look(Some(dir.0.clone())), "and announced once");
}

// Electron appends each later record of a turn to the turn's own file (mission-store index.ts at 3f8b2e0b2, appendEvents),
// which leaves the folder's own time where it was: the file's own length and time say it changed.
#[test]
fn a_record_written_into_a_conversation_already_there_is_told_once() {
    let dir = folder("written-again");
    std::fs::write(dir.0.join("mission_a.jsonl"), "{}\n").unwrap();
    std::fs::write(dir.0.join("mission_b.jsonl"), "{}\n").unwrap();
    let mut seen = Seen::default();
    assert!(!seen.look(Some(dir.0.clone())), "the first look only takes what is there");
    assert!(!seen.look(Some(dir.0.clone())), "nothing changed");
    let folder_time = std::fs::metadata(&dir.0).unwrap().modified().unwrap();
    std::fs::OpenOptions::new().append(true).open(dir.0.join("mission_a.jsonl")).unwrap().write_all(b"{}\n").unwrap();
    assert_eq!(std::fs::metadata(&dir.0).unwrap().modified().unwrap(), folder_time, "the folder's time did not move");
    assert!(seen.look(Some(dir.0.clone())), "a record written into a conversation already there is told");
    assert!(!seen.look(Some(dir.0.clone())), "and told once");
}
