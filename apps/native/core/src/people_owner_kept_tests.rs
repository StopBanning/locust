//! speed-1 row 5: a conversation's owner is read from the teammates files once while they are unchanged, and a change is
//! seen at once.
use super::*;

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixture() -> (Temp, Store) {
    let path = std::env::temp_dir().join(id("native-owner-kept").unwrap());
    std::fs::create_dir_all(path.join("electron")).unwrap();
    let store = Store::new(path.join("native"), path.join("electron")).unwrap();
    (Temp(path), store)
}

fn reads() -> usize {
    KEPT_READS.with(std::cell::Cell::get)
}

#[test]
fn a_row_s_owner_asked_every_frame_is_read_from_disk_once() {
    let (_t, store) = fixture();
    std::fs::write(
        store.electron().join("teammates.json"),
        json!({"schemaVersion":1,"teammates":[],"missionOwners":{"m_old":"tm_codec"}}).to_string(),
    )
    .unwrap();
    record_owner(&store, "m_new", "tm_scout").unwrap();
    let before = reads();
    for _ in 0..200 {
        assert_eq!(owner_of(&store, "m_new").as_deref(), Some("tm_scout"));
        assert_eq!(owner_of(&store, "m_old").as_deref(), Some("tm_codec"), "Electron's owners, read only");
        assert_eq!(owner_of(&store, "m_nobody"), None);
    }
    assert_eq!(reads() - before, 2, "each file once: the native one and Electron's");
}

#[test]
fn a_changed_teammates_file_is_seen_at_once() {
    let (_t, store) = fixture();
    record_owner(&store, "m_one", "tm_aaaa").unwrap();
    assert_eq!(owner_of(&store, "m_one").as_deref(), Some("tm_aaaa"));
    // The same length, so only the file's time tells the change.
    record_owner(&store, "m_one", "tm_bbbb").unwrap();
    assert_eq!(owner_of(&store, "m_one").as_deref(), Some("tm_bbbb"));
    std::fs::write(
        store.electron().join("teammates.json"),
        json!({"schemaVersion":1,"teammates":[],"missionOwners":{"m_two":"tm_cccc"}}).to_string(),
    )
    .unwrap();
    assert_eq!(owner_of(&store, "m_two").as_deref(), Some("tm_cccc"));
    std::fs::write(
        store.electron().join("teammates.json"),
        json!({"schemaVersion":1,"teammates":[],"missionOwners":{"m_two":"tm_dddd"}}).to_string(),
    )
    .unwrap();
    assert_eq!(owner_of(&store, "m_two").as_deref(), Some("tm_dddd"), "Electron's file changed in place");
}

#[test]
fn a_native_teammates_file_of_another_version_names_no_owner() {
    let (_t, store) = fixture();
    std::fs::create_dir_all(store.root()).unwrap();
    std::fs::write(store.root().join("teammates.json"), json!({"schemaVersion":2,"teammates":[],"missionOwners":{"m_one":"tm_new"}}).to_string()).unwrap();
    std::fs::write(
        store.electron().join("teammates.json"),
        json!({"schemaVersion":1,"teammates":[],"missionOwners":{"m_one":"tm_old"}}).to_string(),
    )
    .unwrap();
    assert_eq!(owner_of(&store, "m_one").as_deref(), Some("tm_old"), "a file this version cannot read is not believed");
}

#[test]
fn a_row_s_owner_asked_every_frame_checks_the_native_file_s_path_once() {
    let (_t, store) = fixture();
    record_owner(&store, "m_new", "tm_scout").unwrap();
    let before = KEPT_CHECKS.with(std::cell::Cell::get);
    for _ in 0..200 {
        assert_eq!(owner_of(&store, "m_new").as_deref(), Some("tm_scout"));
    }
    assert_eq!(KEPT_CHECKS.with(std::cell::Cell::get) - before, 1, "checked when read, not on every ask");
    record_owner(&store, "m_new", "tm_other").unwrap();
    assert_eq!(owner_of(&store, "m_new").as_deref(), Some("tm_other"));
    assert_eq!(KEPT_CHECKS.with(std::cell::Cell::get) - before, 2, "a changed file is checked again as it is read");
}

// Creating symlinks without elevation is Unix-only.
#[cfg(unix)]
#[test]
fn a_native_teammates_file_that_leads_into_codex_s_folder_names_no_owner() {
    let path = std::env::temp_dir().join(id("native-owner-codex").unwrap());
    let _t = Temp(path.clone());
    for dir in ["electron", "codex", "native"] {
        std::fs::create_dir_all(path.join(dir)).unwrap();
    }
    let store = Store::with_codex(path.join("native"), path.join("electron"), vec![path.join("codex")]).unwrap();
    std::fs::write(path.join("codex/teammates.json"), json!({"schemaVersion":1,"teammates":[],"missionOwners":{"m_one":"tm_codex"}}).to_string()).unwrap();
    std::os::unix::fs::symlink(path.join("codex/teammates.json"), store.root().join("teammates.json")).unwrap();
    std::fs::write(
        store.electron().join("teammates.json"),
        json!({"schemaVersion":1,"teammates":[],"missionOwners":{"m_one":"tm_old"}}).to_string(),
    )
    .unwrap();
    for _ in 0..3 {
        assert_eq!(owner_of(&store, "m_one").as_deref(), Some("tm_old"), "a file in Codex's folder is never believed");
    }
}

#[cfg(any(unix, windows))]
fn real_change(path: &std::path::Path) -> (i64, i64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = path.metadata().unwrap();
        (meta.ctime(), meta.ctime_nsec())
    }
    #[cfg(windows)]
    {
        let file = std::fs::File::open(path).unwrap();
        (crate::store_windows::file_cache_identity(&file).unwrap().1, 0)
    }
}

fn roster_row(owner: &str) -> String {
    json!({"schemaVersion":1,"teammates":[],"missionOwners":{"m_fixture":owner}}).to_string()
}

fn write_with_time(path: &std::path::Path, owner: &str, modified: std::time::SystemTime) {
    std::fs::write(path, roster_row(owner)).unwrap();
    std::fs::OpenOptions::new().write(true).open(path).unwrap()
        .set_times(std::fs::FileTimes::new().set_modified(modified)).unwrap();
}

#[cfg(any(unix, windows))]
#[test]
fn job252_in_place_owner_write_restoring_the_same_mtime_is_not_hidden() {
    let (_t, store) = fixture();
    let path = store.electron().join("teammates.json");
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    write_with_time(&path, "tm_aaaa", time);
    let old = path.metadata().unwrap();
    let changed = real_change(&path);
    assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_aaaa"));
    let before = reads();
    // Ensure the actual OS change clock has advanced, rather than
    // pretending a scheduler tick is sufficient on every filesystem.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        write_with_time(&path, "tm_bbbb", time);
        if real_change(&path) != changed { break; }
        assert!(std::time::Instant::now() < deadline, "filesystem supplied no changed receipt");
        std::thread::yield_now();
    }
    let new = path.metadata().unwrap();
    assert_eq!(new.len(), old.len());
    assert_eq!(new.modified().unwrap(), old.modified().unwrap());
    for _ in 0..200 {
        assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_bbbb"));
    }
    assert_eq!(reads() - before, 1, "read the changed file once; unchanged asks keep it");
}

#[cfg(any(unix, windows))]
#[test]
fn job252_replacing_native_roster_at_the_same_length_and_mtime_refreshes_owners() {
    let (_t, store) = fixture();
    std::fs::create_dir_all(store.root()).unwrap();
    let path = store.root().join("teammates.json");
    let replacement = store.root().join("replacement.json");
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    write_with_time(&path, "tm_aaaa", time);
    write_with_time(&replacement, "tm_bbbb", time);
    let old = path.metadata().unwrap();
    let old_stamp = owner_path_stamp(&path).unwrap().1.unwrap();
    assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_aaaa"));
    let before = reads();
    std::fs::remove_file(&path).unwrap();
    std::fs::rename(&replacement, &path).unwrap();
    let new = path.metadata().unwrap();
    assert_eq!(new.len(), old.len());
    assert_eq!(new.modified().unwrap(), old.modified().unwrap());
    let new_stamp = owner_path_stamp(&path).unwrap().1.unwrap();
    // Real replacement objects differ even if their change clock has the
    // same coarse tick. Check the identity portion independently.
    #[cfg(unix)]
    assert_ne!((old_stamp.identity.0, old_stamp.identity.1), (new_stamp.identity.0, new_stamp.identity.1));
    #[cfg(windows)]
    assert_ne!(old_stamp.identity.0, new_stamp.identity.0);
    for _ in 0..200 {
        assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_bbbb"));
    }
    assert_eq!(reads() - before, 1);
}

#[test]
fn job252_unknown_owner_stamp_reads_fresh_instead_of_hiding_or_caching_the_record() {
    let (_t, store) = fixture();
    let path = store.electron().join("teammates.json");
    std::fs::write(&path, roster_row("tm_aaaa")).unwrap();
    assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_aaaa"));
    struct Unknown;
    impl Drop for Unknown { fn drop(&mut self) { KEPT_UNKNOWN.with(|v| v.set(false)); } }
    let _unknown = Unknown;
    KEPT_UNKNOWN.with(|v| v.set(true));
    std::fs::write(&path, roster_row("tm_bbbb")).unwrap();
    let before = reads();
    for _ in 0..2 {
        assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_bbbb"));
    }
    assert_eq!(reads() - before, 2, "unknown evidence must not reuse a memo");
}

// Keep the older refusal assertions meaningful on the new three-attempt
// road: replace the file in every observation, not only the first one.
// Each payload has a different length, so no clock precision is assumed.
fn race_owner_on_every_attempt(
    hook: &'static std::thread::LocalKey<std::cell::RefCell<Option<Box<dyn FnOnce()>>>>,
    path: std::path::PathBuf,
    remaining: usize,
) {
    hook.with(|slot| *slot.borrow_mut() = Some(Box::new(move || {
        let owner = match remaining {
            3 => "tm_first_racing_value",
            2 => "tm_second_racing_value_with_more_text",
            _ => "tm_after_with_different_length",
        };
        std::fs::write(&path, roster_row(owner)).unwrap();
        if remaining > 1 { race_owner_on_every_attempt(hook, path, remaining - 1); }
    })));
}

#[cfg(any(unix, windows))]
#[test]
fn job252_owner_observation_replaced_before_open_is_not_published() {
    let (_t, store) = fixture();
    let path = store.electron().join("teammates.json");
    std::fs::write(&path, roster_row("tm_before")).unwrap();
    race_owner_on_every_attempt(&KEPT_BEFORE_OPEN, path.clone(), 3);
    assert_eq!(owner_of(&store, "m_fixture"), None);
    assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_after_with_different_length"));
}

#[cfg(any(unix, windows))]
#[test]
fn job252_owner_record_that_changes_during_the_read_is_not_published() {
    let (_t, store) = fixture();
    let path = store.electron().join("teammates.json");
    std::fs::write(&path, roster_row("tm_before")).unwrap();
    race_owner_on_every_attempt(&KEPT_AFTER_BYTES, path.clone(), 3);
    assert_eq!(owner_of(&store, "m_fixture"), None);
    assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_after_with_different_length"));
}

#[cfg(any(unix, windows))]
#[test]
fn job252_owner_record_replaced_before_memo_publication_is_not_published() {
    let (_t, store) = fixture();
    let path = store.electron().join("teammates.json");
    std::fs::write(&path, roster_row("tm_before")).unwrap();
    race_owner_on_every_attempt(&KEPT_BEFORE_MEMO, path.clone(), 3);
    assert_eq!(owner_of(&store, "m_fixture"), None);
    assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_after_with_different_length"));
}

#[cfg(any(unix, windows))]
#[test]
fn job252_unavailable_post_read_owner_descriptor_cannot_be_certified_by_the_path() {
    let (_t, store) = fixture();
    let path = store.electron().join("teammates.json");
    std::fs::write(&path, roster_row("tm_fixture")).unwrap();
    let before = owner_path_stamp(&path).unwrap().1.unwrap();
    // Only the held descriptor's post-read observation is unavailable.
    // The current pathname has its original, known metadata receipt.
    KEPT_AFTER_STAMP_UNKNOWN.with(|slot| slot.set(true));
    assert_eq!(owner_of(&store, "m_fixture"), None);
    assert!(owner_path_stamp(&path).unwrap().1.unwrap() == before);
    assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_fixture"));
}

#[cfg(any(unix, windows))]
#[test]
fn job252_replaced_roster_is_read_again_before_falling_back_to_the_older_owner() {
    let (_t, store) = fixture();
    std::fs::create_dir_all(store.root()).unwrap();
    let path = store.root().join("teammates.json");
    let alternate = store.root().join("replacement.json");
    std::fs::write(store.electron().join("teammates.json"), roster_row("tm_old_companion")).unwrap();
    std::fs::write(&path, roster_row("tm_first_native")).unwrap();
    assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_first_native"));
    std::fs::write(&path, roster_row("tm_intermediate_native")).unwrap();
    std::fs::write(&alternate, roster_row("tm_new_native_owner" )).unwrap();
    let target = path.clone();
    KEPT_BEFORE_OPEN.with(|slot| *slot.borrow_mut() = Some(Box::new(move || {
        std::fs::remove_file(&target).unwrap();
        std::fs::rename(alternate, target).unwrap();
    })));
    assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_new_native_owner"),
        "the same lookup must not momentarily borrow the companion's old owner");
    let before = reads();
    for _ in 0..200 { assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_new_native_owner")); }
    assert_eq!(reads(), before, "settled replacement is not reread while unchanged");
}

#[cfg(any(unix, windows))]
#[test]
fn job252_owner_retries_a_single_change_during_bytes_and_before_publication() {
    for hook in [&KEPT_AFTER_BYTES, &KEPT_BEFORE_MEMO] {
        let (_t, store) = fixture();
        let path = store.electron().join("teammates.json");
        std::fs::write(&path, roster_row("tm_before")).unwrap();
        race_owner_on_every_attempt(hook, path.clone(), 1);
        assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_after_with_different_length"));
        let before = reads();
        assert_eq!(owner_of(&store, "m_fixture").as_deref(), Some("tm_after_with_different_length"));
        assert_eq!(reads(), before);
    }
}
