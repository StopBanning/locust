//! A teammate's settings as the window writes them reach the file, and the file's words reach the next turn.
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

// workspace-brief.ts:121 reads LOCUST.md as UTF-8 the way Node does: a byte that is not UTF-8 becomes U+FFFD and the
// rest of the project's instructions are still given.
#[test]
fn a_locust_md_with_one_byte_that_is_not_utf8_is_still_briefed() {
    let (t, store) = fixture();
    let folder = t.0.join("shop");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("LOCUST.md"), b"Run the tests with pnpm test.\nThe shop is called Caf\xe9 Rosa.\n").unwrap();
    let said = brief(&store, "tm_none", &folder, "Fix the cart.").unwrap();
    assert!(said.contains("Run the tests with pnpm test."), "{said}");
    assert!(said.contains("Caf\u{fffd} Rosa"), "{said}");
}

// MemoryScreen.tsx:333-358: an answer is about one line. The note and the other lines are as they are saved now, not as
// a window read them before.
#[test]
fn answering_one_suggested_line_keeps_a_newer_note_and_the_other_lines() {
    let (_t, store) = fixture();
    let line = |id: &str, text: &str| json!({"id": id, "text": text, "by": "Wren", "at": "2026-11-03T15:00:00.000Z"});
    settings(&store, "A newer note.", Some(vec![line("ays_1", "Prefers diffs."), line("ays_2", "Asks first.")])).unwrap();
    let saved = || team(&store).unwrap()["settings"].clone();
    answer_about_you(&store, "ays_1", true).unwrap();
    assert_eq!(saved()["aboutYou"], "A newer note.\nPrefers diffs.");
    assert_eq!(saved()["aboutYouSuggestions"].as_array().unwrap().len(), 1);
    answer_about_you(&store, "ays_1", true).unwrap();
    assert_eq!(saved()["aboutYou"], "A newer note.\nPrefers diffs.", "one already answered is not added twice");
    answer_about_you(&store, "ays_2", false).unwrap();
    assert_eq!(saved()["aboutYou"], "A newer note.\nPrefers diffs.");
    assert!(saved().get("aboutYouSuggestions").is_none(), "no line waiting leaves no key behind");
}
