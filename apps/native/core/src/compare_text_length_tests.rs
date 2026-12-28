//! Compare's limits count characters the way Electron does (compare-store.ts `text`: JavaScript string length), not
//! bytes. A question or a judge's points in Japanese or Russian take two or three bytes a character.
use super::*;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn root() -> Temp {
    let d = std::env::temp_dir().join(format!("locust-compare-length-{}", crate::invariants::unique_nanos()));
    fs::create_dir_all(&d).unwrap();
    Temp(d)
}
fn input(prompt: &str) -> CreateCompareInput {
    CreateCompareInput {
        teammate_id: None,
        prompt: prompt.into(),
        routes: vec![CompareRoute::new("claude", "fable"), CompareRoute::new("codex", "gpt-6-astra")],
        changes: false,
        changes_in: None,
        blind: false,
        base: None,
        rerun_of: None,
    }
}

// compare-store.ts:288: a question of up to 8,000 characters is compared. 3,000 Japanese characters are 9,000 bytes.
#[test]
fn a_long_question_in_japanese_is_compared_and_read_back_whole() {
    let t = root();
    let store = CompareStore::new(t.0.clone(), None).unwrap();
    let asked = "日本語の質問".repeat(500);
    let made = store.create(input(&asked)).expect("Electron compares a question of 3,000 characters");
    let back = store.get(&made.compare_id).unwrap().expect("the comparison is still there after it is read again");
    assert_eq!(back.prompt, asked);
}

// compare-store.ts:405 and :155: a judge's points are kept up to 1,000 characters. 600 Russian letters are 1,200 bytes.
#[test]
fn a_judges_points_in_russian_are_still_there_when_read_again() {
    let t = root();
    let store = CompareStore::new(t.0.clone(), None).unwrap();
    let made = store.create(input("Which is clearer?")).unwrap();
    let points = "Ясность".repeat(85) + "абцде";
    assert_eq!(points.chars().count(), 600);
    store.add_turn(&made.compare_id, CompareSlotId::A, "m_a").unwrap();
    store.add_turn(&made.compare_id, CompareSlotId::B, "m_b").unwrap();
    store
        .judge(&made.compare_id, CompareRoute::new("claude", "fable"), "m_judge", Some(&points), Vec::new())
        .unwrap();
    let back = store.get(&made.compare_id).unwrap().unwrap();
    assert_eq!(back.judge.and_then(|j| j.criteria), Some(points));
}

// compare-store.ts:351: why a column could not start is kept up to 1,000 characters.
#[test]
fn why_a_column_could_not_start_is_kept_in_any_script() {
    let t = root();
    let store = CompareStore::new(t.0.clone(), None).unwrap();
    let made = store.create(input("Which is clearer?")).unwrap();
    let why = "Модель недоступна. ".repeat(30);
    store.refuse(&made.compare_id, CompareSlotId::B, &why).unwrap();
    let back = store.get(&made.compare_id).unwrap().unwrap();
    assert_eq!(back.slots[1].refused.as_deref(), Some(why.as_str()));
}

// compare-store.ts:313 (`label.slice(0, 120)`): a column's name is cut to 120 units when written, so it is read back.
#[test]
fn a_column_named_in_emoji_keeps_its_name_after_it_is_read_again() {
    let t = root();
    let store = CompareStore::new(t.0.clone(), None).unwrap();
    let mut asked = input("Which is clearer?");
    asked.routes[0].label = Some("🦗".repeat(70));
    let made = store.create(asked).unwrap();
    let back = store.get(&made.compare_id).unwrap().unwrap();
    assert_eq!(back.slots[0].route.label, Some("🦗".repeat(60)));
}
