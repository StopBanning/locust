//! The Team page's run counts (job 60): `roster_owners` reads the turn owners Electron recorded as well as the native
//! ones, read only, and the native file wins when both name the same turn (teammateWork.ts:32-92 counts by owner).
use super::*;

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixture() -> (Temp, Store) {
    let path = std::env::temp_dir().join(id("native-roster-owners").unwrap());
    std::fs::create_dir_all(path.join("electron")).unwrap();
    let store = Store::new(path.join("native"), path.join("electron")).unwrap();
    (Temp(path), store)
}

#[test]
fn a_turn_only_electron_recorded_still_counts_for_its_teammate() {
    let (_t, store) = fixture();
    std::fs::write(
        store.electron().join("teammates.json"),
        json!({"schemaVersion":1,"teammates":[],"missionOwners":{"m_electron":"tm_codec"}}).to_string(),
    )
    .unwrap();
    let native = json!({"missionOwners":{"m_native":"tm_scout"}});
    let owners = roster_owners(&store, &native);
    assert_eq!(owners.get("m_electron").map(String::as_str), Some("tm_codec"), "Electron's owner, read only");
    assert_eq!(owners.get("m_native").map(String::as_str), Some("tm_scout"));
    assert_eq!(owners.len(), 2);
}

#[test]
fn the_native_owner_wins_when_both_files_name_the_turn() {
    let (_t, store) = fixture();
    std::fs::write(
        store.electron().join("teammates.json"),
        json!({"schemaVersion":1,"teammates":[],"missionOwners":{"m_both":"tm_electron"}}).to_string(),
    )
    .unwrap();
    let native = json!({"missionOwners":{"m_both":"tm_native"}});
    assert_eq!(roster_owners(&store, &native).get("m_both").map(String::as_str), Some("tm_native"));
}

// Job 218, batch 1240 fault 3: the real presentation reader (used for
// history and own-copy decisions) resolves owners from both profiles,
// with the Native teammate's current name winning imported old names.
#[test]
fn job218_presentation_names_include_native_teammates_and_native_renames() {
    let (_t, store) = fixture();
    let electron = json!({"schemaVersion":1,
        "teammates":[{"teammateId":"tm_shared","name":"Previous name"},{"teammateId":"tm_imported","name":"Imported teammate"}],
        "missionOwners":{"m_shared":"tm_shared","m_imported":"tm_imported"}});
    let native = json!({"schemaVersion":1,
        "teammates":[{"teammateId":"tm_shared","name":"Renamed teammate"},{"teammateId":"tm_native","name":"Native teammate"}],
        "missionOwners":{"m_native":"tm_native","m_shared":"tm_shared"}});
    let imported_bytes = electron.to_string();
    std::fs::write(store.electron().join("teammates.json"), &imported_bytes).unwrap();
    store.save_json("teammates.json", &native).unwrap();
    let (owners,names) = presentation_owners(&store).unwrap();
    assert_eq!(owners.get("m_native").map(String::as_str), Some("tm_native"));
    assert_eq!(owners.len(), 3);
    assert_eq!(names.get("m_native").map(String::as_str), Some("Native teammate"));
    assert_eq!(names.get("m_shared").map(String::as_str), Some("Renamed teammate"));
    assert_eq!(names.get("m_imported").map(String::as_str), Some("Imported teammate"));
    assert_eq!(names.len(), 3);
    assert_eq!(std::fs::read_to_string(store.electron().join("teammates.json")).unwrap(), imported_bytes,
        "the presentation reader never writes Electron's file");
}
