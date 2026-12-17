use super::*;

const SLOTS: [CompareSlotId; 3] = [CompareSlotId::A, CompareSlotId::B, CompareSlotId::C];

// apps/desktop/src/shared/the-judges-pick-is-marked.test.ts:14
// case: from its closing sentence
#[test]
fn judges_last_sentence_names_the_kept_answer() {
    let said = "Answer A is a working dodge loop.\n\nAnswer C puts you in a wheat field.\n\nI would keep Answer C, because it plays like a small arcade game.";
    assert_eq!(judge_pick_of(said, &SLOTS), Some(CompareSlotId::C));
}

// apps/desktop/src/shared/the-judges-pick-is-marked.test.ts:19
// case: in bold, or as a line of its own
#[test]
fn judges_pick_reads_standalone_and_inline_bold() {
    assert_eq!(judge_pick_of("**Keep: Answer B**", &SLOTS), Some(CompareSlotId::B));
    assert_eq!(judge_pick_of("I would **keep Answer A**.", &SLOTS), Some(CompareSlotId::A));
}

// apps/desktop/src/shared/the-judges-pick-is-marked.test.ts:24
// case: the last one it names counts
#[test]
fn judges_last_named_pick_wins() {
    assert_eq!(
        judge_pick_of("At first I would keep Answer A. On reflection, I would keep Answer B.", &SLOTS),
        Some(CompareSlotId::B)
    );
}

// apps/desktop/src/shared/the-judges-pick-is-marked.test.ts:28
// case: never one it would not keep
#[test]
fn a_negated_pick_is_never_marked() {
    assert_eq!(judge_pick_of("I would not keep Answer A.", &SLOTS), None);
    assert_eq!(judge_pick_of("I wouldn't keep Answer B as it is.", &SLOTS), None);
}

// apps/desktop/src/shared/the-judges-pick-is-marked.test.ts:33
// case: never one this comparison does not have
#[test]
fn an_unknown_or_missing_pick_is_never_marked() {
    assert_eq!(
        judge_pick_of("I would keep Answer C.", &[CompareSlotId::A, CompareSlotId::B]),
        None
    );
    assert_eq!(judge_pick_of("They are all fine.", &SLOTS), None);
}


struct RetryFixture {
    root: PathBuf,
    store: CompareStore,
}
impl RetryFixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-judge-retry-{}", crate::native::uuid_v4().unwrap()));
        let store = CompareStore::new(root.clone(), None).unwrap();
        Self { root, store }
    }
    fn comparison(&self, ask: &str) -> Compare {
        self.store.create(CreateCompareInput {
            teammate_id: None, prompt: ask.into(),
            routes: vec![CompareRoute::new("opencode", "opencode/nemotron-3-ultra-free"), CompareRoute::new("opencode", "opencode/ling-3.0-flash-fin-free")],
            changes: false, changes_in: None, blind: false, base: None, rerun_of: None,
        }).unwrap()
    }
    fn turn(&self, cmp: &Compare, slot: CompareSlotId, id: &str) -> Compare {
        self.store.add_turn(&cmp.compare_id, slot, id).unwrap()
    }
    fn retry(&self, cmp: &Compare, slot: CompareSlotId, id: &str) -> Compare {
        self.store.retry(&cmp.compare_id, slot, id).unwrap()
    }
}
impl Drop for RetryFixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}

// apps/desktop/src/main/a-column-can-be-tried-again.test.ts:38
// case: puts the new answer in the failed one's place, turn for turn, and keeps the failed one folded in
#[test]
fn retry_keeps_turn_alignment_membership_and_restart() {
    use CompareSlotId::{A, B};
    let f = RetryFixture::new();
    let cmp = f.comparison("What does a worktree let you do?");
    for (slot, id) in [(A, "m_a1"), (B, "m_b1"), (A, "m_a2"), (B, "m_b2")] { f.turn(&cmp, slot, id); }
    let tried = f.retry(&cmp, B, "m_b2_again");
    let b = tried.slots.iter().find(|slot| slot.slot == B).unwrap();
    assert_eq!(b.mission_ids, ["m_b1", "m_b2_again"]);
    assert_eq!(b.retried, ["m_b2"]);
    assert_eq!(tried.slots.iter().find(|slot| slot.slot == A).unwrap().mission_ids, ["m_a1", "m_a2"]);
    let member = compare_membership(std::slice::from_ref(&tried));
    for id in ["m_b2", "m_b2_again"] {
        assert_eq!(member[id], (cmp.compare_id.clone(), B));
    }
    let reloaded = CompareStore::new(f.root.clone(), None).unwrap().get(&cmp.compare_id).unwrap().unwrap();
    let again = reloaded.slots.iter().find(|slot| slot.slot == B).unwrap();
    assert_eq!(again.mission_ids, b.mission_ids);
    assert_eq!(again.retried, b.retried);
}

// apps/desktop/src/main/a-column-can-be-tried-again.test.ts:63
// case: gives a column that could not start its first turn, and drops the refusal
#[test]
fn retry_gives_a_refused_column_its_first_turn() {
    use CompareSlotId::{A, B};
    let f = RetryFixture::new();
    let cmp = f.comparison("Name three uses of a worktree.");
    f.turn(&cmp, A, "m_a1");
    f.store.refuse(&cmp.compare_id, B, "The folder is too big to copy for this column.").unwrap();
    let tried = f.retry(&cmp, B, "m_b1");
    let b = tried.slots.iter().find(|slot| slot.slot == B).unwrap();
    assert_eq!(b.mission_ids, ["m_b1"]);
    assert!(b.refused.is_none());
    assert!(b.retried.is_empty());
}

// apps/desktop/src/main/a-column-can-be-tried-again.test.ts:76
// case: goes, copies and all, only when every answer it held is gone for good (0.445)
#[test]
fn comparison_goes_only_when_every_current_and_replaced_answer_is_gone() {
    use CompareSlotId::{A, B};
    let f = RetryFixture::new();
    let one = f.comparison("One.");
    f.turn(&one, A, "m_a1");
    f.turn(&one, B, "m_b1");
    let one = f.retry(&one, B, "m_b1_again");
    let two = f.turn(&f.comparison("Two."), A, "m_x");
    let fresh = f.comparison("Three, never started.");
    let gone = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect();
    let selected = compares_gone_with(&[one.clone(), two, fresh], &gone(&["m_a1", "m_b1_again", "m_b1"]));
    assert_eq!(selected.iter().map(|c| &c.compare_id).collect::<Vec<_>>(), [&one.compare_id]);
    assert!(compares_gone_with(&[one], &gone(&["m_a1", "m_b1_again"])).is_empty());
}

// apps/desktop/src/main/a-column-can-be-tried-again.test.ts:92
// case: says so for a column the comparison does not have
#[test]
fn retry_says_when_the_requested_column_does_not_exist() {
    let f = RetryFixture::new();
    let cmp = f.comparison("Anything.");
    assert_eq!(f.store.retry(&cmp.compare_id, CompareSlotId::C, "m_c1").unwrap_err(), "That comparison has no such column.");
}
