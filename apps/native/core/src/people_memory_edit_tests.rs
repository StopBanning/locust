//! The person's own edit of a memory on the Memory screen (memory-store.ts `update`, MemoryScreen.tsx save): the new
//! words are cleaned the way every memory is (`boundedMemoryText`), and a secret is refused in its own words.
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
    assert!(text.encode_utf16().count() <= 300, "len={}: {text}", text.encode_utf16().count());
    assert!(text.ends_with('…'), "{text}");
}

// memory-store.ts:532-533: a secret in an edit is refused with what it is, not as text that is too long.
#[test]
fn an_edit_holding_a_secret_is_refused_for_the_secret() {
    let (_t, store, id) = kept_memory();
    let words = "The admin login is admin / P@ssw0rd-2026!";
    let kind = crate::secrets::secret_in(words).expect("a password the store refuses");
    assert_eq!(change_memory(&store, &id, "edit", Some(words)), Err(crate::secrets::secret_refusal(kind)));
    assert_eq!(memories(&store).unwrap()["memories"][0]["text"], "Tests run with pnpm test.");
}

#[test]
fn job256_f1008_persons_punctuation_edit_is_not_learned_memory_deduplication() {
    let (_t, store, id) = kept_memory();
    change_memory(&store, &id, "edit", Some("Use C++")).unwrap();
    change_memory(&store, &id, "edit", Some("Use C#")).unwrap();
    let file = memories(&store).unwrap();
    let row = &file["memories"][0];
    assert_eq!(row["memoryId"], id);
    assert_eq!(row["text"], "Use C#");
    assert_eq!(row["previousText"], "Use C++");
    assert_eq!(row["updatedBy"]["name"], "you");
    // Learned un-named memories still use the existing punctuation-blind
    // de-duplication. Only the person's explicit Edit is an exact rewrite.
    let added = add_memory_for(&store, "Use C++", None, "workspace", "ws_test",
        json!({"name":"Codec"}), "kept", Some("made-up-turn")).unwrap();
    assert_eq!(added, Added::Nothing);
    assert_eq!(memories(&store).unwrap(), file);
}
