//! A teammate's settings as the window writes them reach the file.
use super::*;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn fixture() -> (Temp, Store) {
    let path = std::env::temp_dir().join(id("native-settings-stick-test").unwrap());
    std::fs::create_dir_all(path.join("electron")).unwrap();
    let store = Store::new(path.join("native"), path.join("electron")).unwrap();
    (Temp(path), store)
}
fn stored(store: &Store, id: &str) -> Value {
    team(store).unwrap()["teammates"].as_array().unwrap().iter().find(|r| r["teammateId"] == id).cloned().unwrap()
}

// teammate-store.ts:928-939 (setOwnBrowser): off removes the key. The window's switch (people_panel.rs set_own_browser)
// saves the stored record without `ownBrowser`; it must not come back on.
#[test]
fn own_browser_sign_ins_turned_off_stay_off() {
    let (_t, store) = fixture();
    let id = save_teammate_id(&store, json!({"name": "Wren", "hue": "lime", "role": "Custom", "ownBrowser": true})).unwrap();
    assert_eq!(stored(&store, &id)["ownBrowser"], true);
    let mut record = stored(&store, &id);
    record.as_object_mut().unwrap().remove("ownBrowser");
    save_teammate(&store, record).unwrap();
    assert_eq!(stored(&store, &id).get("ownBrowser"), None, "the switch was turned off");
}
