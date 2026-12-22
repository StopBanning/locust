//! The person's own edit of a memory on the Memory screen (memory-store.ts `update`, MemoryScreen.tsx save): the new
//! words are cleaned the way every memory is (`boundedMemoryText`).
use super::*;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn kept_memory() -> (Temp, Store, String) {
    let path = std::env::temp_dir().join(id("native-memory-edit-test").unwrap());
    std::fs::create_dir_all(path.join("electron")).unwrap();
    let store = Store::new(path.join("native"), path.join("electron")).unwrap();
    add_memory(&store, "Tests run with pnpm test.", None, "workspace", "ws_test", json!({"name": "Codec"}), "kept").unwrap();
    let id = memories(&store).unwrap()["memories"][0]["memoryId"].as_str().unwrap().to_owned();
    (Temp(path), store, id)
}

// memory-store.ts:597 (`boundedMemoryText(input.text)`): an edit pasted over two lines is one line, as a memory is.
#[test]
fn an_edit_over_two_lines_is_kept_as_one_line() {
    let (_t, store, id) = kept_memory();
    change_memory(&store, &id, "edit", Some("Tests run with pnpm test.\n\nNever   use npm.")).unwrap();
    assert_eq!(memories(&store).unwrap()["memories"][0]["text"], "Tests run with pnpm test. Never use npm.");
}

// shared/memory.ts:165: past 300 characters a memory ends in an ellipsis, so it is plain that the rest was cut.
#[test]
fn an_edit_past_three_hundred_characters_says_it_was_cut() {
    let (_t, store, id) = kept_memory();
    change_memory(&store, &id, "edit", Some(&"word ".repeat(80))).unwrap();
    let text = memories(&store).unwrap()["memories"][0]["text"].as_str().unwrap().to_owned();
    assert_eq!(text, memory_text(&"word ".repeat(80)));
    assert!(text.ends_with('…'), "{text}");
}
