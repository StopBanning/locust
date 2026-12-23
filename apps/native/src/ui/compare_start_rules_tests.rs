//! What a started column runs in (App.tsx:5172, main/index.ts:8004-8011). Electron has no test of either line.
use super::*;

fn comparison(mode: Option<&str>) -> Compare {
    Compare {
        compare_id: "cmp_mode".into(), teammate_id: None, prompt: "Fix it".into(), created_at: "2026-12-21T12:00:00Z".into(),
        slots: vec![locust_core::compare::CompareSlot {
            slot: CompareSlotId::A,
            route: CompareRoute { mode: mode.map(str::to_owned), ..CompareRoute::new("codex", "gpt-6") },
            mission_ids: vec![], refused: None, retried: vec![], folder: None,
        }],
        // In the folder itself, so no copy is made.
        changes: true, changes_in: Some(ChangesIn::Folder), blind: false, kept: None, judge: None, base: None,
        rerun_of: None, reruns: vec![], settled: false, point_drafts: vec![],
    }
}

#[test]
fn a_column_asks_for_auto_where_its_agent_can_and_only_when_the_comparison_edits() {
    for runtime in ["claude", "codex", "cursor", "opencode"] {
        assert_eq!(column_mode(true, runtime).as_deref(), Some("auto"), "{runtime}");
        assert_eq!(column_mode(false, runtime), None, "{runtime} answers read-only");
    }
    assert_eq!(column_mode(true, "acp"), None, "your own agent runs in no mode of Locust's but one");
}

#[test]
fn a_follow_up_runs_in_auto_only_while_settings_auto_is_still_on() {
    let mode = |route: Option<&str>, auto_on: bool| {
        let cmp = comparison(route);
        slot_origin_for(&cmp, &cmp.slots[0], None, Path::new("/nowhere"), auto_on).1.mode
    };
    assert_eq!(mode(Some("auto"), true), Some(locust_core::approval::Mode::Auto));
    assert_eq!(mode(Some("auto"), false), Some(locust_core::approval::Mode::AcceptEdits), "switched off since, so it edits and no more");
    assert_eq!(mode(None, true), Some(locust_core::approval::Mode::AcceptEdits));
}

// codex-mission.ts:2524-2527 (origin/main): a column may answer in a copy of the folder, but "the ledger's workspace id
// stays the FOLDER's: history is per folder". The window files the column under the person's folder and runs it in the
// copy, so a kept answer can be carried on once the copy is gone.
#[test]
fn a_column_that_answers_in_a_copy_is_filed_under_the_persons_folder() {
    let root = std::env::temp_dir().join(format!("locust-compare-filed-{}", locust_core::invariants::unique_nanos()));
    struct Gone(std::path::PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _gone = Gone(root.clone());
    let (folder, copies) = (root.join("project"), root.join("copies"));
    // The column's copy is already there, so none is made.
    let copy = copies.join("cmp_mode-a");
    std::fs::create_dir_all(&copy).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    let mut cmp = comparison(None);
    cmp.changes_in = Some(ChangesIn::Copy);
    let (runs_in, origin) = slot_origin_for(&cmp, &cmp.slots[0], Some(&folder), &copies, false);
    assert_eq!(runs_in.as_deref(), Some(copy.as_path()), "the column answers in its copy");
    assert_eq!(origin.slot.as_ref().and_then(|slot| slot.cwd.as_deref()), Some(copy.as_path()));
    assert_eq!(origin.folder.as_deref(), Some(folder.as_path()), "and is filed under the person's folder, not the copy");
}
