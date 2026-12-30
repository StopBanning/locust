//! Headless window tests for Compare / Blind mode and 1 / 3 blind judges.
use super::*;
use crate::store::Store;
use rune::{Env, Key, Runtime};
use serde_json::json;
use std::path::{Path, PathBuf};

static TEMP_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(super) struct Dirs(PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn teammate(root: &Path) -> Teammate {
    Teammate {
        id: "tm_codec".into(),
        name: "Codec".into(),
        role: "Code & Migrations".into(),
        runtime: Some("codex".into()),
        model: Some("synthetic-model".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: Some(root.join("work").to_string_lossy().into()),
    }
}

#[inline(never)]
fn window_state() -> (Dirs, Store, State) {
    let root = std::env::temp_dir().join(format!(
        "locust-compare-drive-{}-{}",
        std::process::id(),
        TEMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    std::fs::create_dir_all(root.join("work")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    store
        .save_json(
            "teammates.json",
            &json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec"}], "missionOwners": {}, "settings": {}}),
        )
        .unwrap();
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    // The fake host runs no browser tools (Electron main/index.ts:8003–8025).
    // Polling while async Compare starts must not install the real browser bridge,
    // whose Unix-listener capability is not part of this window fixture.
    s.browser.initialized = true;
    s.data = Some(store.clone());
    s.compare.picks = vec![
        crate::compare_view::ComparePick {
            runtime: "codex".into(),
            model: "synthetic-model".into(),
            account: None,
            effort: None,
            label: Some("model-alpha".into()),
        },
        crate::compare_view::ComparePick {
            runtime: "codex".into(),
            model: "synthetic-model-beta".into(),
            account: None,
            effort: None,
            label: Some("model-beta".into()),
        },
    ];
    apply_team(&mut s, vec![teammate(&root)]);
    (Dirs(root), store, s)
}

fn window() -> (Dirs, Store, Runtime<State>) {
    let (dirs,store,s)=window_state();
    let mut rt=Runtime::new(s,view,(1280.0,820.0),Env::new(true,1.0));
    rt.frame(0.0);
    (dirs,store,rt)
}

// Construct the large State and Runtime in their own stack frames. Only the
// boxed Runtime remains in the caller when it draws the first frame.
#[inline(never)]
fn boxed_window_unsettled() -> (Dirs,Store,Box<Runtime<State>>){
    let (dirs,store,s)=window_state();
    (dirs,store,Box::new(Runtime::new(s,view,(1280.0,820.0),Env::new(true,1.0))))
}

pub(super) fn boxed_window() -> (Dirs,Store,Box<Runtime<State>>){
    let (dirs,store,mut rt)=boxed_window_unsettled();
    rt.frame(0.0);
    (dirs,store,rt)
}

fn fake(script: &str, scenario: &str) -> Option<(PathBuf, Vec<String>)> {
    Some((
        PathBuf::from("python3"),
        vec![
            format!("{}/scripts/fixtures/{script}", env!("CARGO_MANIFEST_DIR")),
            scenario.into(),
            "--compare-models".into(),
        ],
    ))
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    settle(rt);
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn type_and_send(rt: &mut Runtime<State>, text: &str) {
    click(rt, "composer");
    rt.paste(text);
    rt.frame(0.016);
    rt.key(Key::Enter.into());
    rt.frame(0.016);
}

fn pump(rt: &mut Runtime<State>, what: &str, mut done: impl FnMut(&State) -> bool) {
    // 60 s, not 20: alone each test answers in under a second, but the workspace's release run beside another build
    // took one past 20 twice on 20 Nov. A real hang still fails, only later.
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let mut now = 0.0;
    while !done(&rt.state) {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for {what}: status {:?}",
            rt.state.status
        );
        rt.update(move |s, tx| {
            poll(s, now, tx);
        });
        rt.frame(0.3);
        now += 0.3;
        std::thread::sleep(Duration::from_millis(15));
    }
}

// Electron main/index.ts:8051–8105,8117–8145: the renderer waits on a main-process
// request, not a guessed number of frames. Existing assertions still read the same state.
pub(crate) fn wait_for_compare_file_work(rt: &mut Runtime<State>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while compare_view::file_work_busy(&rt.state) {
        assert!(std::time::Instant::now() < deadline, "timed out waiting for the Compare file receipt");
        rt.update(|s, _| {
            compare_view::poll_file_work(s);
            // As in the main window, a newly kept Tune loads its display inputs before drawing.
            compare_view::poll_kept_sources_test(s);
        });
        rt.frame(0.016);
        std::thread::sleep(Duration::from_millis(5));
    }
    rt.frame(0.016);
}

fn text_in(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let ([x, y, w, h], _) = rt
        .presented(key)
        .unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
            (cx >= x && cx <= x + w && cy >= y && cy <= y + h).then_some(e.text?)
        })
        .collect()
}

fn all_slots_answered(s: &State) -> bool {
    let Some(id) = &s.compare.active_id else {
        return false;
    };
    let Some(c) = s.compare.compares.iter().find(|c| &c.compare_id == id) else {
        return false;
    };
    c.slots.len() == 2
        && c.slots.iter().all(|slot| {
            slot.mission_ids.last().is_some_and(|mid| {
                s.compare.snapshots.get(mid).is_some_and(|snap| {
                    !snap.running
                        && snap
                            .items
                            .iter()
                            .any(|i| matches!(i, ledger::Item::Assistant { text, .. } if !text.trim().is_empty()))
                })
            })
        })
}

#[test]
fn compare_of_two_models_shows_two_columns_each_answering() {
    let (_dirs, store, mut rt) = window();
    let _g = native::hooks::install(store, fake("m1-app-server.py", "success"));

    click(&mut rt, "compare-mode-chip");
    click(&mut rt, "compare-mode-compare");
    type_and_send(&mut rt, "Synthetic prompt");

    pump(&mut rt, "both compare columns to answer", all_slots_answered);
    settle(&mut rt);

    let col0 = text_in(&rt, "compare-col-a").join(" ");
    let col1 = text_in(&rt, "compare-col-b").join(" ");
    // Electron CompareView.tsx:349–401 renders headings separately from the cells (:418–466).
    let head_a = text_in(&rt, "compare-head-a").join(" ");
    let head_b = text_in(&rt, "compare-head-b").join(" ");
    assert!(head_a.contains("model-alpha"), "col A header: {head_a}");
    assert!(head_b.contains("model-beta"), "col B header: {head_b}");
    assert!(col0.contains("Hello world"), "col A answer: {col0}");
    assert!(col1.contains("Hello world"), "col B answer: {col1}");
}

#[test]
fn blind_comparison_hides_names_until_a_pick_then_shows_them() {
    let (_dirs, store, mut rt) = window();
    let _g = native::hooks::install(store, fake("m1-app-server.py", "success"));

    click(&mut rt, "compare-mode-chip");
    click(&mut rt, "compare-mode-blind");
    type_and_send(&mut rt, "Synthetic prompt");

    pump(&mut rt, "both blind columns to answer", all_slots_answered);
    settle(&mut rt);

    let col0_before = text_in(&rt, "compare-head-a").join(" ");
    let col1_before = text_in(&rt, "compare-head-b").join(" ");
    assert!(col0_before.contains("Model A"), "expected Model A before pick: {col0_before}");
    assert!(col1_before.contains("Model B"), "expected Model B before pick: {col1_before}");
    // The browser's grid has three surfaces now, so the anonymity check must include all three.
    for key in ["compare-head-a", "compare-col-a", "compare-foot-a", "compare-head-b", "compare-col-b", "compare-foot-b"] {
        let words = text_in(&rt, key).join(" ");
        assert!(!words.contains("model-alpha") && !words.contains("model-beta"), "{key} exposed {words:?}");
    }

    click(&mut rt, "compare-keep-a");
    wait_for_compare_file_work(&mut rt);

    let col0_after = text_in(&rt, "compare-head-a").join(" ");
    let col1_after = text_in(&rt, "compare-head-b").join(" ");
    assert!(
        col0_after.contains("model-alpha") || col0_after.contains("model-beta"),
        "expected revealed model name after pick: {col0_after}"
    );
    assert!(
        col1_after.contains("model-alpha") || col1_after.contains("model-beta"),
        "expected revealed model name after pick: {col1_after}"
    );
    // Electron CompareView.tsx:624–626 places Kept in the separate footer.
    let foot_a = text_in(&rt, "compare-foot-a").join(" ");
    assert!(foot_a.contains("Kept"), "expected Kept badge: {foot_a}");
}

/// Proves: with two answered columns on screen and three judges' verdicts in their ledgers (two keep A, one keeps B),
/// column A wears the judges' pick, and the judge section says all three scored every point and gives the first
/// judge's reason. The columns' answers are written to their ledgers as the judges' are, rather than run through two
/// fake app servers: waiting on those processes was a 60 s wall-clock race on a busy machine, and how a column comes
/// to answer is `compare_of_two_models_shows_two_columns_each_answering`'s to prove, not this test's.
#[test]
fn three_judges_score_the_answers_and_their_pick_is_marked() {
    let (_dirs, store, mut rt) = window();

    click(&mut rt, "compare-mode-chip");
    click(&mut rt, "compare-mode-compare");

    let ledger_dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger_dir).unwrap();
    let cmp_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
    let cmp = cmp_store
        .create(locust_core::compare::CreateCompareInput {
            teammate_id: Some("tm_codec".into()),
            prompt: "Synthetic prompt".into(),
            routes: vec![
                locust_core::compare::CompareRoute::new("codex", "synthetic-model"),
                locust_core::compare::CompareRoute::new("codex", "synthetic-model"),
            ],
            changes: false,
            changes_in: None,
            blind: false,
            base: None,
            rerun_of: None,
        })
        .unwrap();
    for (slot, mid, text) in [
        (locust_core::compare::CompareSlotId::A, "m_judged_a", "Answer A handles every error."),
        (locust_core::compare::CompareSlotId::B, "m_judged_b", "Answer B is shorter."),
    ] {
        let l1 = json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":mid,"teammateId":"tm_codec","runtime":"codex","model":"synthetic-model","prompt":"Synthetic prompt","createdAt":"2026-04-12T09:00:00.000Z"}});
        let l2 = json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-04-12T09:00:01.000Z","type":"message.delta","payload":{"itemId":"m1","text":text,"operation":"replace","final":true}}});
        let l3 = json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-04-12T09:00:02.000Z","type":"run.completed","payload":{}}});
        std::fs::write(ledger_dir.join(format!("{mid}.jsonl")), format!("{l1}\n{l2}\n{l3}\n")).unwrap();
        cmp_store.add_turn(&cmp.compare_id, slot, mid).unwrap();
    }
    let cid = cmp.compare_id.clone();
    rt.update(|s, tx| {
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some(cid.clone());
        crate::compare_view::reload_compares(s);
        crate::compare_view::wait_for_compares(s);
        poll(s, 1.0, tx);
        compare_view::await_display_ledgers(s);
    });
    settle(&mut rt);
    assert!(all_slots_answered(&rt.state), "both columns should read as answered from their ledgers");

    // CompareView.tsx:775–778 offers a panel only when at least three judges can be chosen.
    rt.update(|s, _| {
        s.models.insert("codex".into(), vec![locust_core::engine::Models {
            teammate: None, runtime: "codex".into(), model: None, effort: None,
            models: (0..3).map(|idx| locust_core::engine::Model {
                id: format!("judge-model-{idx}"), name: format!("judge-model-{idx}"), efforts: vec![],
            }).collect(),
        }]);
    });
    click(&mut rt, "compare-judge-three-toggle");
    assert!(rt.state.compare.three_judges, "the toggle should ask for three judges");

    let mut j_ids = Vec::new();
    for (idx, body) in [
        "A1: met — A handles errors cleanly.\nB1: not met — misses edge case.\nKeep answer A\nA handles errors cleanly.",
        "A1: met — A is more direct.\nB1: not met — verbose.\nKeep answer A\nA is more direct.",
        "A1: not met — long.\nB1: met — concise.\nKeep answer B\nB is concise.",
    ]
    .into_iter()
    .enumerate()
    {
        let jid = format!("judge-mission-{idx}");
        let dir = store.ledger_dir().unwrap();
        let path = dir.join(format!("{jid}.jsonl"));
        let line1 = json!({
            "schemaVersion": 27,
            "recordType": "mission.created",
            "metadata": {
                "missionId": jid,
                "teammateId": "nobody",
                "runtime": "codex",
                "model": format!("judge-model-{idx}"),
                "createdAt": "2026-04-12T10:00:00Z",
                "prompt": "Judge"
            }
        });
        let line2 = json!({
            "schemaVersion": 27,
            "recordType": "mission.event",
            "event": {
                "sequence": 1,
                "type": "message.delta",
                "payload": {"itemId": "m1", "text": body, "operation": "replace"}
            }
        });
        let line3 = json!({
            "schemaVersion": 27,
            "recordType": "mission.event",
            "event": {
                "sequence": 2,
                "type": "run.completed",
                "payload": {}
            }
        });
        std::fs::write(&path, format!("{line1}\n{line2}\n{line3}\n")).unwrap();
        j_ids.push(jid);
    }

    let make_route = |idx: usize| locust_core::compare::CompareRoute {
        runtime: "codex".into(),
        model: format!("judge-model-{idx}"),
        effort: None,
        label: Some(format!("judge-model-{idx}")),
        instructions: None,
        account: None,
        mode: None,
        why: None,
        skill: None,
    };
    let panel = vec![
        locust_core::compare::JudgePanelMember {
            route: make_route(1),
            mission_id: j_ids[1].clone(),
        },
        locust_core::compare::JudgePanelMember {
            route: make_route(2),
            mission_id: j_ids[2].clone(),
        },
    ];
    let cmp_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
    cmp_store
        .judge(&cid, make_route(0), &j_ids[0], Some("Clear"), panel)
        .unwrap();

    rt.update(|s, tx| {
        crate::compare_view::reload_compares(s);
        crate::compare_view::wait_for_compares(s);
        poll(s, 1.0, tx);
        compare_view::await_display_ledgers(s);
    });
    settle(&mut rt);

    let col0 = text_in(&rt, "compare-head-a").join(" ");
    let judge_box = text_in(&rt, "compare-judge-view").join(" ");
    assert!(
        col0.contains("Judges’ pick") || col0.contains("Judges' pick"),
        "expected Judges' pick badge on column A: {col0}"
    );
    assert!(
        judge_box.contains("The 3 judges scored every point"),
        "expected panel vote summary in judge section: {judge_box}"
    );
    assert!(
        judge_box.contains("A handles errors cleanly."),
        "expected judge reason in judge section: {judge_box}"
    );
}

#[test]
fn keep_this_one_brings_column_change_into_folder_and_other_copies_go() {
    let (dirs, store, mut rt) = window();
    let workspace = dirs.0.join("work");
    std::fs::write(workspace.join("notes.txt"), "before\n").unwrap();

    let copy_root = locust_core::compare_copies::compare_root(&store);
    let cmp_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
    let cmp = cmp_store
        .create(locust_core::compare::CreateCompareInput {
            teammate_id: None,
            prompt: "Update notes.txt".into(),
            routes: vec![
                locust_core::compare::CompareRoute::new("codex", "gpt-6"),
                locust_core::compare::CompareRoute::new("codex", "sonnet"),
            ],
            changes: true,
            changes_in: Some(locust_core::compare::ChangesIn::Copy),
            blind: false,
            base: None,
            rerun_of: None,
        })
        .unwrap();

    let copy_a = locust_core::compare_copies::make_compare_copy(
        &workspace,
        &cmp.compare_id,
        locust_core::compare::CompareSlotId::A,
        &copy_root,
        None,
    )
    .unwrap();
    let copy_b = locust_core::compare_copies::make_compare_copy(
        &workspace,
        &cmp.compare_id,
        locust_core::compare::CompareSlotId::B,
        &copy_root,
        None,
    )
    .unwrap();
    std::fs::write(copy_a.join("notes.txt"), "kept from A\n").unwrap();
    std::fs::write(copy_b.join("notes.txt"), "discarded from B\n").unwrap();

    let ledger_dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger_dir).unwrap();
    for (slot, mid, text) in [
        (locust_core::compare::CompareSlotId::A, "m_keep_a", "Updated notes from A."),
        (locust_core::compare::CompareSlotId::B, "m_keep_b", "Updated notes from B."),
    ] {
        let l1 = json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":mid,"teammateId":"nobody","runtime":"codex","model":"gpt-6","prompt":"Update notes.txt","createdAt":"2026-11-13T00:00:00.000Z"}});
        let l2 = json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-11-13T00:00:01.000Z","type":"message.delta","payload":{"itemId":"m1","text":text,"operation":"replace","final":true}}});
        let l3 = json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-11-13T00:00:02.000Z","type":"run.completed","payload":{}}});
        std::fs::write(ledger_dir.join(format!("{mid}.jsonl")), format!("{l1}\n{l2}\n{l3}\n")).unwrap();
        cmp_store.add_turn(&cmp.compare_id, slot, mid).unwrap();
    }

    rt.update(|s, tx| {
        s.home.folder_path = Some(workspace.to_string_lossy().into());
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some(cmp.compare_id.clone());
        crate::compare_view::reload_compares(s);
        crate::compare_view::wait_for_compares(s);
        poll(s, 1.0, tx);
        compare_view::await_display_ledgers(s);
    });
    settle(&mut rt);

    click(&mut rt, "compare-keep-a");
    wait_for_compare_file_work(&mut rt);

    assert_eq!(std::fs::read_to_string(workspace.join("notes.txt")).unwrap(), "kept from A\n");
    assert!(!copy_a.exists(), "copy A should be removed after Keep");
    assert!(!copy_b.exists(), "copy B should be removed after Keep");
    assert_eq!(
        cmp_store.get(&cmp.compare_id).unwrap().unwrap().kept.unwrap().slot,
        locust_core::compare::CompareSlotId::A
    );
}

/// Opened from the history while another project is on screen, a comparison is not kept into that project.
#[test]
fn a_comparison_is_never_kept_into_another_project() {
    use locust_core::compare::{ChangesIn, CompareRoute, CompareSlotId, CompareStore, CreateCompareInput};
    let (dirs, store, mut rt) = window();
    let (asked_in, on_screen) = (dirs.0.join("asked-in"), dirs.0.join("on-screen"));
    std::fs::create_dir_all(&asked_in).unwrap();
    std::fs::create_dir_all(&on_screen).unwrap();
    let cmp_store = CompareStore::from_store(&store).unwrap();
    let cmp = cmp_store
        .create(CreateCompareInput {
            teammate_id: None,
            prompt: "Add result.txt".into(),
            routes: vec![CompareRoute::new("codex", "gpt-6"), CompareRoute::new("codex", "sonnet")],
            changes: true,
            changes_in: Some(ChangesIn::Copy),
            blind: false,
            base: None,
            rerun_of: None,
        })
        .unwrap();
    let copy_root = locust_core::compare_copies::compare_root(&store);
    let ledger_dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger_dir).unwrap();
    let workspace = locust_core::people::workspace_id(&asked_in.canonicalize().unwrap());
    let mut copies = Vec::new();
    for (slot, mid) in [(CompareSlotId::A, "m_other_a"), (CompareSlotId::B, "m_other_b")] {
        let copy = locust_core::compare_copies::make_compare_copy(&asked_in, &cmp.compare_id, slot, &copy_root, None).unwrap();
        std::fs::write(copy.join("result.txt"), mid).unwrap();
        copies.push(copy);
        let l1 = json!({"schemaVersion":27,"recordType":"mission.created","ledgerSequence":1,"occurredAt":"2026-11-13T00:00:00.000Z","metadata":{"missionId":mid,"teammateId":"nobody","workspaceId":workspace,"runtime":"codex","model":"gpt-6","prompt":"Add result.txt","createdAt":"2026-11-13T00:00:00.000Z"}});
        // Only an answer can be kept.
        let l2 = json!({"schemaVersion":27,"recordType":"mission.event","ledgerSequence":2,"event":{"sequence":1,"occurredAt":"2026-11-13T00:00:01.000Z","type":"message.delta","payload":{"itemId":"m1","text":"Added.","operation":"replace","final":true}}});
        let l3 = json!({"schemaVersion":27,"recordType":"mission.event","ledgerSequence":3,"event":{"sequence":2,"occurredAt":"2026-11-13T00:00:02.000Z","type":"run.completed","payload":{}}});
        std::fs::write(ledger_dir.join(format!("{mid}.jsonl")), format!("{l1}\n{l2}\n{l3}\n")).unwrap();
        cmp_store.add_turn(&cmp.compare_id, slot, mid).unwrap();
    }
    let keep_from = |rt: &mut _, folder: &std::path::Path| {
        let rt: &mut rune::Runtime<State> = rt;
        rt.update(|s, tx| {
            s.home.folder_path = Some(folder.to_string_lossy().into());
            crate::pages::show(s, crate::pages::Page::Compare);
            s.compare.active_id = Some(cmp.compare_id.clone());
            crate::compare_view::reload_compares(s);
            crate::compare_view::wait_for_compares(s);
            poll(s, 1.0, tx);
            compare_view::await_display_ledgers(s);
        });
        settle(rt);
        click(rt, "compare-keep-a");
        wait_for_compare_file_work(rt);
    };
    keep_from(&mut rt, &on_screen);
    assert!(rt.state.compare.problem.as_deref().is_some_and(|why| why.contains("asked in another folder")), "{:?}", rt.state.compare.problem);
    assert!(!on_screen.join("result.txt").exists() && copies[0].join("result.txt").exists());
    assert!(cmp_store.get(&cmp.compare_id).unwrap().unwrap().kept.is_none());
    keep_from(&mut rt, &asked_in);
    assert_eq!(std::fs::read_to_string(asked_in.join("result.txt")).unwrap(), "m_other_a");
}

#[test]
fn a_column_run_again_answers_again() {
    let (_dirs, store, mut rt) = window();
    let ledger_dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger_dir).unwrap();

    let cmp_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
    let cmp = cmp_store
        .create(locust_core::compare::CreateCompareInput {
            teammate_id: Some("tm_codec".into()),
            prompt: "Synthetic prompt".into(),
            routes: vec![
                locust_core::compare::CompareRoute::new("codex", "synthetic-model"),
                locust_core::compare::CompareRoute::new("codex", "synthetic-model"),
            ],
            changes: false,
            changes_in: None,
            blind: false,
            base: None,
            rerun_of: None,
        })
        .unwrap();

    // Column A completed; Column B failed.
    let write_turn = |mid: &str, text: &str, failed: bool| {
        let l1 = json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":mid,"teammateId":"nobody","runtime":"codex","model":"synthetic-model","prompt":"Explain worktrees","createdAt":"2026-11-13T00:00:00.000Z"}});
        let l2 = json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-11-13T00:00:01.000Z","type":"message.delta","payload":{"itemId":"m1","text":text,"operation":"replace","final":true}}});
        let end_type = if failed { "run.failed" } else { "run.completed" };
        let l3 = json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-11-13T00:00:02.000Z","type":end_type,"payload":{}}});
        std::fs::write(ledger_dir.join(format!("{mid}.jsonl")), format!("{l1}\n{l2}\n{l3}\n")).unwrap();
    };
    write_turn("m_ok_a", "Worktrees isolate checkouts.", false);
    write_turn("m_fail_b", "", true);
    cmp_store.add_turn(&cmp.compare_id, locust_core::compare::CompareSlotId::A, "m_ok_a").unwrap();
    cmp_store.add_turn(&cmp.compare_id, locust_core::compare::CompareSlotId::B, "m_fail_b").unwrap();

    let _g = native::hooks::install(store, fake("m1-app-server.py", "compare-retry"));

    rt.update(|s, tx| {
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some(cmp.compare_id.clone());
        crate::compare_view::reload_compares(s);
        crate::compare_view::wait_for_compares(s);
        poll(s, 1.0, tx);
        compare_view::await_display_ledgers(s);
    });
    settle(&mut rt);

    // Failed column shows Try again
    // The state is in the head and Try again in the foot (CompareView.tsx:371–377,595–605).
    let head_b = text_in(&rt, "compare-head-b").join(" ");
    let foot_b = text_in(&rt, "compare-foot-b").join(" ");
    assert!(head_b.contains("failed"), "expected failed state in column B: {head_b}");
    assert!(foot_b.contains("Try again"), "expected Try again button on failed column B: {foot_b}");

    click(&mut rt, "compare-retry-b");
    pump(&mut rt, "retried column B admission", |s| {
        s.compare.compares.iter().find(|c| c.compare_id == cmp.compare_id)
            .and_then(|c| c.slots.get(1)).is_some_and(|col| col.mission_ids.last().map(String::as_str) != Some("m_fail_b"))
    });
    let after_click_b = rt.state.compare.compares.iter().find(|c| c.compare_id == cmp.compare_id).unwrap().slots[1].clone();
    assert!(
        after_click_b.mission_ids.last().map(String::as_str) != Some("m_fail_b"),
        "retry did not replace m_fail_b: problem={:?}, slot_b={:?}",
        rt.state.compare.problem,
        after_click_b
    );
    pump(&mut rt, "retried column B answer", |s| {
        s.compare
            .compares
            .iter()
            .find(|c| c.compare_id == cmp.compare_id)
            .and_then(|c| c.slots.get(1))
            .is_some_and(|slot| {
                slot.mission_ids.last().is_some_and(|mid| {
                    mid != "m_fail_b"
                        && s.compare.snapshots.get(mid).is_some_and(|snap| {
                            !snap.running
                                && snap.items.iter().any(|i| matches!(i, ledger::Item::Assistant { text, .. } if !text.trim().is_empty()))
                        })
                })
            })
    });

    let col_b_after = text_in(&rt, "compare-col-b").join(" ");
    assert!(col_b_after.contains("Hello world"), "retried column B should have fixture answer: {col_b_after}");
    assert!(!col_b_after.contains("Try again"), "retried column B should no longer be failed: {col_b_after}");
}

#[test]
fn a_benchmark_of_two_runs_reads_as_one_table() {
    let (_dirs, store, mut rt) = window();
    let ledger_dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger_dir).unwrap();

    let cmp_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
    let r_a = locust_core::compare::CompareRoute::new("codex", "gpt-6");
    let r_b = locust_core::compare::CompareRoute::new("claude", "sonnet");
    let j_r = locust_core::compare::CompareRoute::new("codex", "judge-model");

    let origin = cmp_store
        .create(locust_core::compare::CreateCompareInput {
            teammate_id: None,
            prompt: "Fix the date parser".into(),
            routes: vec![r_a.clone(), r_b.clone()],
            changes: false,
            changes_in: None,
            blind: false,
            base: None,
            rerun_of: None,
        })
        .unwrap();
    let rerun = cmp_store
        .create(locust_core::compare::CreateCompareInput {
            teammate_id: None,
            prompt: "Fix the date parser".into(),
            routes: vec![r_a, r_b],
            changes: false,
            changes_in: None,
            blind: false,
            base: None,
            rerun_of: Some(origin.compare_id.clone()),
        })
        .unwrap();
    cmp_store.add_rerun(&origin.compare_id, &rerun.compare_id).unwrap();
    cmp_store.settle(&rerun.compare_id).unwrap();

    let write_mission = |mid: &str, text: &str| {
        let l1 = json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":mid,"teammateId":"nobody","runtime":"codex","model":"gpt-6","prompt":"Fix the date parser","createdAt":"2026-11-13T00:00:00.000Z"}});
        let l2 = json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-11-13T00:00:01.000Z","type":"message.delta","payload":{"itemId":"m1","text":text,"operation":"replace","final":true}}});
        let l3 = json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-11-13T00:00:02.000Z","type":"run.completed","payload":{}}});
        std::fs::write(ledger_dir.join(format!("{mid}.jsonl")), format!("{l1}\n{l2}\n{l3}\n")).unwrap();
    };

    for (cid, suffix, j_body) in [
        (&origin.compare_id, "1", "I would keep Answer A.\n\nSCORE A 1: met.\nSCORE B 1: no."),
        (&rerun.compare_id, "2", "I would keep Answer A.\n\nSCORE A 1: met.\nSCORE B 1: met."),
    ] {
        let ma = format!("m_a_{suffix}");
        let mb = format!("m_b_{suffix}");
        let mj = format!("m_j_{suffix}");
        write_mission(&ma, "Answer A fix");
        write_mission(&mb, "Answer B fix");
        write_mission(&mj, j_body);
        cmp_store.add_turn(cid, locust_core::compare::CompareSlotId::A, &ma).unwrap();
        cmp_store.add_turn(cid, locust_core::compare::CompareSlotId::B, &mb).unwrap();
        cmp_store.judge(cid, j_r.clone(), &mj, Some("Handles leap years".into()), Vec::new()).unwrap();
    }

    rt.update(|s, tx| {
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some(origin.compare_id.clone());
        crate::compare_view::reload_compares(s);
        crate::compare_view::wait_for_compares(s);
        poll(s, 1.0, tx);
        compare_view::await_display_ledgers(s);
    });
    settle(&mut rt);

    let bench_text = text_in(&rt, "compare-benchmark").join(" ");
    assert!(
        bench_text.contains("YOUR BENCHMARK · 2 RUNS"),
        "expected benchmark header: {bench_text}"
    );
    assert!(bench_text.contains("100"), "expected 100 score for gpt-6: {bench_text}");
    assert!(bench_text.contains("50"), "expected 50 score for sonnet: {bench_text}");
    assert!(bench_text.contains("Run 1 · this one"), "expected Run 1 chip: {bench_text}");
    assert!(bench_text.contains("Run 2"), "expected Run 2 chip: {bench_text}");

    // Open Benchmarks screen and verify it lists the benchmark
    rt.update(|s, _tx| {
        crate::benchmarks_panel::open(s);
    });
    settle(&mut rt);
    let screen_text = text_in(&rt, "benchmarks-screen").join(" ");
    assert!(screen_text.contains("1 benchmark · 2 runs"), "expected benchmark summary: {screen_text}");
    assert!(screen_text.contains("Fix the date parser"), "expected benchmark question: {screen_text}");
}

/// builtPageOf: a column's page is the first `.html` a tool wrote or added, never one its answer only mentions.
#[test]
fn a_columns_page_is_the_one_a_tool_made_not_one_it_mentions() {
    use locust_core::ledger::{Item, Snapshot, Status, ToolDetail};
    let tool = |name: &str, arguments: &str| Item::Tool { name: name.into(), status: Status::Done, summary: String::new(), detail: Box::new(ToolDetail { arguments: arguments.into(), ..Default::default() }) };
    let said = Item::Assistant { item_id: "a1".into(), text: "Open docs/index.html to see it.".into(), r#final: true };
    let mut snap = Snapshot { items: vec![said.clone(), tool("Read", r#"{"file_path":"other.html"}"#.replace("file_path", "pattern").as_str())], ..Default::default() };
    assert!(crate::compare_view::column_html_pages(&snap).is_empty(), "a page only mentioned, or only searched for, is not one it made");
    snap.items.push(tool("Write", r#"{"file_path":"site/page.html","content":"<a href=\"x.html\">"}"#));
    snap.items.push(tool("Write", r#"{"file_path":"second.html","content":""}"#));
    assert_eq!(crate::compare_view::column_html_pages(&snap), vec!["site/page.html".to_owned()]);
    let patch = Snapshot { items: vec![said, tool("apply_patch", "*** Begin Patch\n*** Add File: web/app.htm\n+<p>hi</p>\n*** End Patch")], ..Default::default() };
    assert_eq!(crate::compare_view::column_html_pages(&patch), vec!["web/app.htm".to_owned()]);
}

#[test]
fn compares_the_same_agent_and_model_on_two_distinct_accounts_and_keeps_both_across_reload() {
    use locust_core::agent_accounts::Accounts;
    use locust_core::compare::CompareStore;
    let _clear = crate::agent_accounts_card::test_guard();

    let (_dirs, store, mut rt) = window();
    let _hook = native::hooks::install(store.clone(), fake("m1-app-server.py", "success"));
    let accounts = Accounts::new(
        store.root(),
        std::sync::Arc::new(|_, _, _, _| Ok(Box::new(|| {}))),
        Box::new(|| None),
        Box::new(native::account_in_use),
    );
    let work = accounts.add("codex", "Work").unwrap();
    let personal = accounts.add("codex", "Personal").unwrap();
    crate::agent_accounts_card::use_accounts(accounts);

    rt.update(|s, _| {
        s.models.insert(
            "tm_codec".into(),
            vec![locust_core::engine::Models {
                teammate: Some("tm_codec".into()),
                runtime: "codex".into(),
                model: Some("synthetic-model".into()),
                effort: None,
                models: vec![locust_core::engine::Model {
                    id: "synthetic-model".into(),
                    name: "Synthetic".into(),
                    efforts: vec![],
                }],
            }],
        );
        crate::agent_accounts_card::reload(s);
        s.compare.composer_mode = crate::compare_view::CompareComposerMode::Compare;
    });
    settle(&mut rt);

    // Pick Work on slot 0 and Personal on slot 1 via the UI picker menu.
    click(&mut rt, "compare-pick-0");
    click(&mut rt, &format!("compare-slot-choice-codex:synthetic-model:{}", work.id));
    click(&mut rt, "compare-pick-1");
    click(&mut rt, &format!("compare-slot-choice-codex:synthetic-model:{}", personal.id));

    assert_eq!(rt.state.compare.picks[0].account.as_deref(), Some(work.id.as_str()));
    assert_eq!(rt.state.compare.picks[1].account.as_deref(), Some(personal.id.as_str()));

    // Send prompt to launch comparison across the two accounts.
    click(&mut rt, "composer");
    rt.paste("Compare on two accounts");
    rt.frame(0.016);
    rt.key(Key::Enter.into());
    pump(&mut rt, "compare created", |s| !s.compare.compares.is_empty());

    let cmp_id = rt.state.compare.compares[0].compare_id.clone();
    let restored = CompareStore::from_store(&store).unwrap().get(&cmp_id).unwrap().unwrap();
    let restored_accounts: Vec<Option<String>> = restored.slots.iter().map(|s| s.route.account.clone()).collect();
    assert_eq!(restored_accounts, vec![Some(work.id.clone()), Some(personal.id.clone())]);

    // Adding a duplicate (same agent, model, account) is refused.
    let dup = CompareStore::from_store(&store).unwrap().add_column(
        &cmp_id,
        locust_core::compare::CompareRoute {
            account: Some(work.id.clone()),
            ..locust_core::compare::CompareRoute::new("codex", "synthetic-model")
        },
    );
    assert!(dup.unwrap_err().contains("already"));
}

// apps/desktop/src/renderer/src/a-comparison-shows-its-models-on-hover.test.tsx:8
// case: uses the full visible comparison label for the route chip hover, including blind labels
#[test]
fn a_comparison_shows_its_models_on_hover() {
    let (_dirs, _store, mut rt) = window();
    // Electron's case renders a comparison being asked (`asking={{ label, columns: 3 }}`), not one being set up: while
    // three models are only picked, Composer.tsx:1122 `slotsShown` puts a chip per model in the route chip's place. A
    // running turn is where this window keeps the route chip with models picked. The older engine has no handoff, whose
    // own sentence would share the hover.
    rt.update(|s, _| {
        s.engine = Some(Kind::Door);
        s.flight = Some(Flight {
            teammate_id: "tm_codec".into(), conversation_id: None, header: None, after_tip: None, message: None,
        });
    });
    settle(&mut rt);
    let pick = |label: &str| crate::compare_view::ComparePick {
        runtime: "opencode".into(),
        model: label.into(),
        account: None,
        effort: None,
        label: Some(label.into()),
    };

    rt.update(|s, _| {
        s.compare.composer_mode = crate::compare_view::CompareComposerMode::Compare;
        s.compare.picks = vec![
            pick("Mimo V2.6 Flash Free"),
            pick("Ling 3.0 Flash Fin Free"),
            pick("Muse Spark 1.3 Contributor Free"),
        ];
    });
    rt.frame(0.016);
    let (x, y) = rt.find("model-chip").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.016);
    rt.frame(0.6);
    let tip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("compare-route-tooltip"));
    assert_eq!(
        tip.and_then(|e| e.label).as_deref(),
        Some("Mimo V2.6 Flash Free vs Ling 3.0 Flash Fin Free vs Muse Spark 1.3 Contributor Free")
    );

    rt.update(|s, _| {
        s.compare.composer_mode = crate::compare_view::CompareComposerMode::Blind;
    });
    rt.frame(0.016);
    let (x, y) = rt.find("model-chip").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.016);
    rt.frame(0.6);
    let tip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("compare-route-tooltip"));
    assert_eq!(
        tip.and_then(|e| e.label).as_deref(),
        Some("Model A vs Model B vs Model C")
    );
}

fn recorded_comparison(store: &Store) -> locust_core::compare::Compare {
    use locust_core::compare::{CompareRoute, CompareSlotId, CompareStore, CreateCompareInput};
    let compares = CompareStore::from_store(store).unwrap();
    let compare = compares.create(CreateCompareInput {
        teammate_id: Some("tm_codec".into()),
        prompt: "Add a discount code field.".into(),
        routes: vec![CompareRoute::new("claude", "fable"), CompareRoute::new("codex", "gpt-6-astra")],
        changes: false,
        changes_in: None,
        blind: false,
        base: None,
        rerun_of: None,
    }).unwrap();
    compares.add_turn(&compare.compare_id, CompareSlotId::A, "m_a1").unwrap();
    compares.add_turn(&compare.compare_id, CompareSlotId::B, "m_b1").unwrap()
}


// case: keeps the record of a comparison, which the heading does not say
// Electron: apps/desktop/src/renderer/src/a-row-repeats-nothing-its-heading-says.test.tsx:100.
// RoutePicker.tsx:533–549,580–585; shell.css .lc-picker__detail uses --lc-text-muted.
#[test]
fn the_compare_picker_says_how_many_times_each_route_was_kept() {
    use crate::compare_view::{CompareComposerMode, composer_picks_row};
    use locust_core::compare::{Compare, CompareKept, CompareRoute, CompareSlot, CompareSlotId};
    fn draw(s: &State, _: &mut Cx<State>) -> El {
        composer_picks_row(s, &crate::look::controls::Look::new(true)).expect("compare composer has choices")
    }
    let mut s = State::default();
    s.compare.composer_mode = CompareComposerMode::Compare;
    s.compare.model_menu = Some(0);
    s.models.insert("tm_codec".into(), default_catalog(&[("claude", &["sonnet"]), ("codex", &["gpt-6-sol"])]));
    let at = "2026-09-28T12:00:00Z";
    for n in 0..5 {
        s.compare.compares.push(Compare {
            compare_id: format!("cmp_{n}"),
            teammate_id: None,
            prompt: "Test".into(),
            created_at: at.into(),
            slots: [("claude", "sonnet", CompareSlotId::A), ("codex", "gpt-6-sol", CompareSlotId::B)]
                .into_iter().map(|(runtime, model, slot)| CompareSlot {
                    slot, route: CompareRoute::new(runtime, model),
                    mission_ids: vec![format!("m_{runtime}_{n}")],
                    refused: None, retried: vec![], folder: None,
                }).collect(),
            changes: false, changes_in: None, blind: false,
            kept: Some(CompareKept { slot: if n < 2 { CompareSlotId::A } else { CompareSlotId::B }, at: at.into(), brought: None }),
            judge: None, base: None, rerun_of: None, reruns: vec![], settled: true, point_drafts: vec![],
        });
    }
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = Runtime::new(s, draw, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (rect, _) = rt.presented("compare-slot-choice-claude:sonnet").expect("Sonnet choice");
    let said = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("kept 2 of 5"))
        .expect("Sonnet must say kept 2 of 5");
    assert!(said.rect[0] >= rect[0] && said.rect[0] + said.rect[2] <= rect[0] + rect[2]
        && said.rect[1] >= rect[1] && said.rect[1] + said.rect[3] <= rect[1] + rect[3],
        "the comparison receipt is on Sonnet's own choice");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("kept 3 of 5")), "the other route has its own record");
}

fn recorded_sidebar_turn(s: &mut State, id: &str, parent: Option<&str>, minute: u8) {
    let at = format!("2026-09-28T12:{minute:02}:00.000Z");
    let title = if id == "m_other" { "Fix the cart total" } else { "Add a discount code field." };
    s.recent.push(ConversationRow {
        id: id.into(), title: title.into(), teammate: "Codec".into(),
        started_by: "native".into(), state: "completed".into(), updated: at.clone(),
    });
    s.ledger_summaries.insert(id.into(), ledger::Summary {
        mission_id: id.into(), title: title.into(), parent: parent.map(Into::into),
        created_at: at.clone(), updated: at, ..Default::default()
    });
}

fn sidebar_ids(s: &State) -> Vec<String> {
    sidebar::sidebar_missions_now(s).into_iter().map(|row| row.mission_id).collect()
}

#[test]
fn comparison_sidebar_opens_undecided_once() {
    // case: lists an undecided comparison once, as the row that opens it
    let (_dirs, store, mut rt) = window();
    let _hooks = native::hooks::install(store.clone(), None);
    let compare = recorded_comparison(&store);
    let id = compare.compare_id.clone();
    rt.update(move |s, _| {
        s.compare.compares = vec![compare];
        recorded_sidebar_turn(s, "m_a1", None, 2);
        recorded_sidebar_turn(s, "m_b1", None, 1);
        recorded_sidebar_turn(s, "m_other", None, 0);
    });
    settle(&mut rt);
    assert_eq!(sidebar_ids(&rt.state), ["m_a1", "m_other"]);
    assert!(rt.find("recent-m_a1").is_none());
    assert!(rt.find("recent-m_b1").is_none());
    assert!(rt.find("recent-m_other").is_some());
    let compare_key = format!("sidebar-compare-{id}");
    let count = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some(compare_key.as_str())).count();
    assert_eq!(count, 1);
    click(&mut rt, &compare_key);
    assert_eq!(rt.state.compare.active_id.as_deref(), Some(id.as_str()));
    assert!(rt.find("compare-bar").is_some());
}

#[test]
fn comparison_sidebar_kept_column_is_a_conversation() {
    // case: lists a kept one as the kept column, an ordinary conversation, with its later turns
    use locust_core::compare::{CompareKept, CompareSlotId};
    let (_dirs, store, mut rt) = window();
    let _hooks = native::hooks::install(store.clone(), None);
    let mut compare = recorded_comparison(&store);
    let id = compare.compare_id.clone();
    compare.kept = Some(CompareKept { slot: CompareSlotId::B, at: "2026-09-28T12:05:00Z".into(), brought: None });
    rt.update(move |s, _| {
        s.compare.compares = vec![compare];
        recorded_sidebar_turn(s, "m_b2", Some("m_b1"), 3);
        recorded_sidebar_turn(s, "m_b1", None, 2);
        recorded_sidebar_turn(s, "m_a1", None, 1);
        recorded_sidebar_turn(s, "m_other", None, 0);
    });
    settle(&mut rt);
    assert_eq!(sidebar_ids(&rt.state), ["m_b2", "m_other"]);
    assert!(rt.find(&format!("sidebar-compare-{id}")).is_none());
    let rows = sidebar::sidebar_missions_now(&rt.state);
    assert_eq!(rows[0].member_ids, ["m_b1", "m_b2"]);
    assert_eq!(sidebar::comparison_of(&rt.state, &rows[0].member_ids).unwrap().compare_id, id);
    assert!(sidebar::comparison_of(&rt.state, &rows[1].member_ids).is_none());
    click(&mut rt, "recent-m_b2");
    assert!(rt.state.compare.active_id.is_none());
    assert_eq!(rt.state.ledger.as_ref().unwrap().conversation.conversation_id.as_deref(), Some("m_b2"));

    rt.update(|s, _| {
        let pane = s.ledger.as_mut().unwrap();
        pane.loading = false;
        pane.items = vec![ledger::Item::User("Add a discount code field.".into())];
        pane.snapshot.turn_metas = vec![
            ledger::Metadata { mission_id: "m_b1".into(), ..Default::default() },
            ledger::Metadata { mission_id: "m_b2".into(), ..Default::default() },
        ];
    });
    click(&mut rt, "open-thread-comparison");
    assert_eq!(rt.state.compare.active_id.as_deref(), Some(id.as_str()));
}

#[test]
fn comparison_sidebar_hides_a_followed_up_column_while_undecided() {
    // Still one row when the hidden column has a later turn: the row is judged by every turn it holds, not only its
    // latest (that later turn is in no comparison column of its own).
    let (_dirs, store, mut rt) = window();
    let _hooks = native::hooks::install(store.clone(), None);
    let compare = recorded_comparison(&store);
    let id = compare.compare_id.clone();
    rt.update(move |s, _| {
        s.compare.compares = vec![compare];
        recorded_sidebar_turn(s, "m_b2", Some("m_b1"), 3);
        recorded_sidebar_turn(s, "m_a1", None, 2);
        recorded_sidebar_turn(s, "m_b1", None, 1);
        recorded_sidebar_turn(s, "m_other", None, 0);
    });
    settle(&mut rt);
    assert_eq!(sidebar_ids(&rt.state), ["m_a1", "m_other"]);
    assert!(rt.find("recent-m_b2").is_none());
    let compare_key = format!("sidebar-compare-{id}");
    assert_eq!(rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some(compare_key.as_str())).count(), 1);
}

#[test]
fn comparison_sidebar_retries_only_show_current_answer() {
    // case: still lists it once after columns were tried again, as a row holding a current answer (0.444)
    let (_dirs, store, mut rt) = window();
    let _hooks = native::hooks::install(store.clone(), None);
    let mut compare = recorded_comparison(&store);
    let id = compare.compare_id.clone();
    for slot in &mut compare.slots {
        slot.retried = std::mem::take(&mut slot.mission_ids);
        slot.mission_ids = vec![format!("{}_again", slot.retried[0])];
    }
    rt.update(move |s, _| {
        s.compare.compares = vec![compare];
        for (minute, mission) in ["m_b1_again", "m_a1_again", "m_other", "m_b1", "m_a1"].into_iter().enumerate() {
            recorded_sidebar_turn(s, mission, None, minute as u8);
        }
    });
    settle(&mut rt);
    assert_eq!(sidebar_ids(&rt.state), ["m_other", "m_a1_again"]);
    assert!(rt.find("recent-m_a1").is_none());
    assert!(rt.find("recent-m_b1").is_none());
    assert!(rt.find("recent-m_b1_again").is_none());
    assert_eq!(sidebar::comparison_of(&rt.state, &["m_b1".into()]).unwrap().compare_id, id);
    click(&mut rt, &format!("sidebar-compare-{id}"));
    assert_eq!(rt.state.compare.active_id.as_deref(), Some(id.as_str()));
}

fn default_catalog(models: &[(&str, &[&str])]) -> Vec<engine::Models> {
    models.iter().map(|(runtime, ids)| engine::Models {
        teammate: None, runtime: (*runtime).into(), model: None, effort: None,
        models: ids.iter().map(|id| engine::Model {
            id: (*id).into(), name: (*id).into(), efforts: vec!["low".into(), "medium".into()],
        }).collect(),
    }).collect()
}

fn default_pick_state(models: &[(&str, &[&str])]) -> State {
    let mut s = State::default();
    s.models.insert("tm_codec".into(), default_catalog(models));
    s
}

fn composer_model(s: &mut State, runtime: &str, model: &str, effort: Option<&str>) {
    let mut mate = teammate(Path::new("."));
    mate.runtime = Some(runtime.into());
    apply_team(s, vec![mate]);
    s.picks.insert("tm_codec".into(), TurnPick {
        model: model.into(), runtime: Some(runtime.into()), effort: effort.map(Into::into), account: None,
    });
}

fn default_routes(s: &State) -> Vec<String> {
    s.compare.picks.iter().map(|pick| format!("{}:{}", pick.runtime, pick.model)).collect()
}

const DEFAULT_CATALOG: &[(&str, &[&str])] = &[
    ("claude", &["opus", "sonnet"]),
    ("codex", &["gpt-6-sol"]),
    ("opencode", &["opencode/nemotron-3-ultra-free"]),
];

#[test]
fn compare_view_starts_with_the_composer_and_a_recent_other_maker() {
    // case: are what is in the box, then another maker this person has run
    let (_dirs, store, mut rt) = window();
    let _hooks = native::hooks::install(store, None);
    rt.update(|s, _| {
        s.compare.picks.clear();
        composer_model(s, "claude", "opus", None);
        s.models.insert("tm_codec".into(), default_catalog(&[
            ("claude", &["sonnet", "opus"]),
            ("opencode", &["opencode/nemotron-3-ultra-free"]),
            ("codex", &["gpt-6-sol"]),
        ]));
        s.recent_route_keys = vec!["claude:sonnet".into(), "codex:gpt-6-sol".into()];
    });
    click(&mut rt, "compare-mode-chip");
    click(&mut rt, "compare-mode-compare");
    assert_eq!(default_routes(&rt.state), ["claude:opus", "codex:gpt-6-sol"]);
    assert_eq!(rt.state.compare.picks[0].label.as_deref(), Some("opus"));
    for index in 0..2 {
        click(&mut rt, &format!("compare-pick-{index}"));
        assert_eq!(rt.state.compare.model_menu, Some(index));
        click(&mut rt, &format!("compare-pick-{index}"));
    }
}

#[test]
fn compare_view_does_not_default_to_account_default() {
    // case: never start on "Account default", which names no model
    let mut s = default_pick_state(DEFAULT_CATALOG);
    composer_model(&mut s, "claude", "account-default", None);
    s.recent_route_keys = vec!["claude:account-default".into(), "claude:sonnet".into()];
    compare_view::ensure_default_picks(&mut s);
    assert_eq!(default_routes(&s), ["claude:sonnet", "codex:gpt-6-sol"]);
}

#[test]
fn compare_view_skips_refused_and_not_ready_agents() {
    // case: skip a model that cannot join, or whose runtime is not ready
    use locust_core::agents::{Auth, Found, Probe};
    let mut s = default_pick_state(&[("apple", &["on-device"]), ("codex", &["gpt-6-sol"]), ("claude", &["sonnet"]), ("opencode", &["free"])]);
    composer_model(&mut s, "apple", "on-device", None);
    s.compare.changes = true;
    s.recent_route_keys = vec!["codex:gpt-6-sol".into()];
    s.settings_panel.agents = Some(["apple", "codex", "claude", "opencode"].into_iter().map(|id| Found {
        id: id.into(), display_name: id.into(), installed: true, version: None,
        auth: Auth::Unknown, ready: id != "codex", status: if id == "codex" { Probe::Offline } else { Probe::Ready },
        unsupported_note: None, through_cli: false, checking: false,
    }).collect());
    compare_view::ensure_default_picks(&mut s);
    assert_eq!(default_routes(&s), ["claude:sonnet", "opencode:free"]);
}

#[test]
fn compare_view_uses_two_from_one_agent_or_none_when_only_one_can_join() {
    // case: are two of one maker when only one is ready, and none when fewer than two can join
    let mut s = default_pick_state(&[("claude", &["opus", "sonnet"])]);
    compare_view::ensure_default_picks(&mut s);
    assert_eq!(default_routes(&s), ["claude:opus", "claude:sonnet"]);
    let mut s = default_pick_state(&[("claude", &["opus"])]);
    compare_view::ensure_default_picks(&mut s);
    assert!(s.compare.picks.is_empty());
}

#[test]
fn compare_view_stays_free_when_first_is_free() {
    // case: stay free when the first is free (0.515): a free teammate is not compared against a paid model nobody chose
    let mimo = "opencode/mimo-v2.6-flash-free";
    let longcat = "opencode/longcat-2.5-preview-free";
    for (catalog, second) in [(&[mimo, longcat][..], "opencode:opencode/longcat-2.5-preview-free"), (&[mimo][..], "codex:gpt-6.1-sol")] {
        let mut s = default_pick_state(&[("opencode", catalog), ("codex", &["gpt-6.1-sol"])]);
        composer_model(&mut s, "opencode", mimo, None);
        compare_view::ensure_default_picks(&mut s);
        assert_eq!(default_routes(&s), ["opencode:opencode/mimo-v2.6-flash-free", second]);
    }
}

#[test]
fn compare_view_prioritizes_answered_free_models_then_steady_ones() {
    // case: take, as the second free one, a free model that has answered here over the first listed (0.517)
    let mimo = "opencode/mimo-v2.6-flash-free";
    let ling = "opencode/ling-3.0-flash-fin-free";
    let glm = "opencode/glm-5.3-flash-free";
    for (answered, recent, second) in [(Some(glm), Some(ling), glm), (None, None, glm), (Some(ling), None, ling)] {
        let mut s = default_pick_state(&[("opencode", &[mimo, ling, glm])]);
        composer_model(&mut s, "opencode", mimo, None);
        if let Some(answered) = answered {
            s.ledger_summaries.insert("answer".into(), ledger::Summary {
                runtime: "opencode".into(), model: answered.into(), updated: "2026-09-28T12:00:00.000Z".into(),
                ..Default::default()
            });
        }
        if let Some(recent) = recent {
            s.recent_route_keys.push(format!("opencode:{recent}"));
        }
        compare_view::ensure_default_picks(&mut s);
        assert_eq!(s.compare.picks.iter().map(|pick| pick.model.as_str()).collect::<Vec<_>>(), [mimo, second]);
    }
}

#[test]
fn compare_view_catalog_does_not_suggest_older_or_own_routes() {
    // case: leave out older models and the person's own
    let mut s = default_pick_state(&[
        ("claude", &["claude-haiku-4-5-20251001", "opus"]),
        ("opencode", &["own-7bb317a3/mine"]),
        ("codex", &["gpt-6-sol"]),
    ]);
    compare_view::ensure_default_picks(&mut s);
    assert_eq!(default_routes(&s), ["claude:opus", "codex:gpt-6-sol"]);
}

#[test]
fn compare_view_keeps_the_composer_effort_only_on_column_a() {
    // case: keeps the box's effort on the first column (0.545, Sol: Flash Low opened Compare on Medium)
    let mut s = default_pick_state(DEFAULT_CATALOG);
    composer_model(&mut s, "claude", "opus", Some("low"));
    s.recent_route_keys.push("codex:gpt-6-sol".into());
    compare_view::ensure_default_picks(&mut s);
    assert_eq!(default_routes(&s), ["claude:opus", "codex:gpt-6-sol"]);
    assert_eq!(s.compare.picks[0].effort.as_deref(), Some("low"));
    assert_eq!(s.compare.picks[1].effort, None);
}

fn argon_catalog() -> Vec<engine::Models> {
    vec![engine::Models {
        teammate: None,
        runtime: "cursor".into(),
        model: None,
        effort: None,
        models: vec![engine::Model {
            id: "gemini-4-argon-low".into(),
            name: "Gemini 4 Argon".into(),
            efforts: vec!["low".into(), "medium".into(), "high".into()],
        }],
    }]
}

#[test]
fn compare_view_cursor_header_and_picker_name_the_same_family() {
    // case: Cursor’s Argon on its Low id is "Gemini 4 Argon", the level being its own control
    let (_dirs, store, mut rt) = window();
    let mut compare = recorded_comparison(&store);
    let id = compare.compare_id.clone();
    compare.slots[0].route = locust_core::compare::CompareRoute::new("cursor", "gemini-4-argon-low");
    compare.slots[0].route.label = Some("Gemini 4 Argon Low".into());
    rt.update(move |s, _| {
        s.models.insert("tm_codec".into(), argon_catalog());
        s.resolved_model_names.insert("cursor:gemini-4-argon-low".into(), "Gemini 4 Argon Low".into());
        s.compare.composer_mode = compare_view::CompareComposerMode::Compare;
        s.compare.picks[0] = compare_view::ComparePick {
            runtime: "cursor".into(), model: "gemini-4-argon-low".into(), account: None,
            effort: Some("high".into()), label: Some("Gemini 4 Argon Low".into()),
        };
        s.compare.compares = vec![compare];
    });
    settle(&mut rt);
    assert_eq!(text_in(&rt, "compare-pick-0"), ["Gemini 4 Argon"]);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("compare-effort-0") &&
        e.label.as_deref() == Some("Effort for model A: High")));
    rt.update(move |s, _| {
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some(id.clone());
    });
    settle(&mut rt);
    assert!(text_in(&rt, "compare-head-a").contains(&"Gemini 4 Argon".to_owned()));
    assert!(!text_in(&rt, "compare-head-a").contains(&"Gemini 4 Argon Low".to_owned()));

    rt.update(|s, _| {
        s.resolved_model_names.clear();
        let route = &mut s.compare.compares[0].slots[0].route;
        route.model = "gemini-4-argon-high".into();
        route.label = None;
    });
    settle(&mut rt);
    assert!(text_in(&rt, "compare-head-a").contains(&"Gemini 4 Argon".to_owned()));
}

#[test]
fn compare_view_cursor_route_without_catalog_keeps_its_previous_name() {
    // case: before the catalogue answers, the route is named as before
    let (_dirs, store, mut rt) = window();
    let mut compare = recorded_comparison(&store);
    compare.slots[0].route = locust_core::compare::CompareRoute::new("cursor", "gemini-4-argon-low");
    compare.slots[0].route.label = Some("Gemini 4 Argon Low".into());
    rt.update(move |s, _| {
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some(compare.compare_id.clone());
        s.compare.compares = vec![compare];
    });
    settle(&mut rt);
    assert!(text_in(&rt, "compare-head-a").contains(&"Gemini 4 Argon Low".to_owned()));
}

fn whole_compare_window(blind: bool, long_answer: bool) -> (Dirs, Box<Runtime<State>>) {
    use locust_core::compare::{CompareRoute, CompareSlotId};
    let (dirs, store, mut rt) = boxed_window();
    let mut compare = recorded_comparison(&store);
    compare.blind = blind;
    compare.changes = true;
    for (slot, (model, label)) in compare.slots.iter_mut().zip([
        ("opencode/mimo-v2.6-flash-free", "Mimo V2.6 Flash"),
        ("opencode/ling-3.0-flash-fin-free", "Ling 3.0 Flash"),
    ]) {
        slot.route = CompareRoute { label: Some(label.into()), ..CompareRoute::new("opencode", model) };
    }
    rt.update(move |s, _| {
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some(compare.compare_id.clone());
        s.compare.changes_lines.insert((compare.compare_id.clone(), CompareSlotId::A), "+1273 -0 in 1 file".into());
        s.compare.compares = vec![compare];
        for (id, text) in [
            ("m_a1", "Done.".to_owned()),
            ("m_b1", if long_answer { "A line from the long answer.\n".repeat(140) } else { "Done.".to_owned() }),
        ] {
            s.compare.snapshots.insert(id.into(), ledger::Snapshot {
                items: vec![ledger::Item::Assistant { item_id: "reply".into(), text, r#final: true }],
                timings: vec![locust_core::time_marker::TurnTiming {
                    before_item: 0, first_at: Some("2026-10-05T00:00:00Z".into()),
                    last_at: Some("2026-10-05T01:18:00Z".into()),
                }],
                cost: Some(locust_core::benchmark::RunCost { usd: Some(2.18), ..Default::default() }),
                ..Default::default()
            });
        }
    });
    settle(&mut rt);
    (dirs, rt)
}

#[test]
fn compare_view_footer_wraps_between_whole_parts() {
    // case: keeps each of its foot's numbers whole, as parts the foot can wrap between
    let (_dirs, mut rt) = whole_compare_window(false, false);
    rt.set_viewport((600.0, 850.0), 1.0);
    rt.update(|s, _| s.layout_pref = "wide".into());
    settle(&mut rt);
    let parts: Vec<_> = (0..3).map(|index| {
        let key = format!("compare-number-a-{index}");
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key.as_str())).expect("a whole footer part")
    }).collect();
    assert_eq!(parts.iter().map(|part| part.text.as_deref().unwrap().trim_end_matches("\u{a0}·")).collect::<Vec<_>>(),
        ["+1273 -0 in 1 file", "1h 18m", "$2.18"]);
    assert!(parts[0].rect[1] < parts[2].rect[1], "the whole parts wrap between words: {:?}", parts.iter().map(|part| part.rect).collect::<Vec<_>>());
    let (foot, _) = rt.presented("compare-foot-a").unwrap();
    for part in parts {
        assert!(part.rect[0] + part.rect[2] <= foot[0] + foot[2] + 0.5, "{:?} overflows {foot:?}", part.rect);
    }
}

#[test]
fn compare_view_keeps_the_body_in_view_beside_a_longer_answer() {
    // case: holds everything it says in one body, the part that stays in view
    let (_dirs, mut rt) = whole_compare_window(false, true);
    assert_eq!(text_in(&rt, "compare-body-a"), ["Done."]);
    assert!(rt.find("compare-body-b").is_some());
    rt.update(|_, tx| tx.scroll_to_instant("compare-scroll", 0.0, 610.0));
    settle(&mut rt);
    let (port, _) = rt.presented("compare-scroll").unwrap();
    let (head, _) = rt.presented("compare-head-a").unwrap();
    let (body, _) = rt.presented("compare-body-a").unwrap();
    assert!(body[1] >= head[1] + head[3] && body[1] + body[3] < port[1] + port[3], "port {port:?}, head {head:?}, body {body:?}");
    assert_eq!(text_in(&rt, "compare-body-a"), ["Done."]);
}

fn column_name_hover(rt: &mut Runtime<State>) -> String {
    let (x, y) = rt.find("compare-name-text-a").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.016);
    rt.frame(0.6);
    rt.elements().into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("compare-name-a-tooltip"))
        .and_then(|e| e.label)
        .unwrap_or_else(|| panic!("the name's hover at ({x}, {y}), pointer over it: {}", rt.state.hover.is_open("compare-name-a")))
}

#[test]
fn compare_view_column_hover_names_the_runtime() {
    // case: says its runtime in the name's hover, for the head too narrow to show it
    let (_dirs, mut rt) = whole_compare_window(false, false);
    assert_eq!(column_name_hover(&mut rt), "Mimo V2.6 Flash · OpenCode");
}

#[test]
fn compare_view_blind_column_hover_names_only_the_model() {
    // case: names no runtime in a blind head, hover or not
    let (_dirs, mut rt) = whole_compare_window(true, false);
    assert_eq!(column_name_hover(&mut rt), "Model A");
    assert!(!text_in(&rt, "compare-head-a").contains(&"OpenCode".to_owned()));
}

#[test]
fn compare_view_a_short_column_stays_under_the_heads() {
    // case: waits under the heads when it fits
    assert_eq!(compare_view::column_stick_at(46.0, 513.0, 200.0), 54.0);
}

#[test]
fn compare_view_a_long_column_keeps_its_end_at_the_bottom() {
    // case: stops with its end at the bottom edge when it is longer than the view
    let top = compare_view::column_stick_at(46.0, 513.0, 1400.0);
    assert!(top < 0.0);
    assert_eq!(top + 1400.0, 505.0);
}

#[test]
fn compare_view_an_empty_column_stays_under_the_heads() {
    // case: never sits lower than under the heads, however short
    assert_eq!(compare_view::column_stick_at(46.0, 513.0, 0.0), 54.0);
}

fn compare_column_ids(s: &State) -> Vec<String> {
    s.compare.compares[0].slots.iter().filter_map(|slot| slot.mission_ids.last().cloned()).collect()
}

fn age_compare_ledger(file: &Path) {
    std::fs::File::options().write(true).open(file).unwrap().set_times(
        std::fs::FileTimes::new().set_modified(std::time::SystemTime::now() - ledger::ACTIVE_WINDOW - Duration::from_secs(1))
    ).unwrap();
}

fn column_ledger_records(id: &str, event: &str) -> bool {
    let kind = format!("\"type\":\"{event}\"");
    native::find_ledger(id).and_then(|path| std::fs::read_to_string(path).ok())
        .is_some_and(|records| records.contains(&kind))
}

fn launch_fixture_comparison(rt: &mut Runtime<State>) {
    click(rt, "compare-mode-chip");
    click(rt, "compare-mode-compare");
    type_and_send(rt, "Synthetic prompt");
}

#[test]
fn compare_view_restores_both_silent_native_columns_as_running() {
    // case: restores both silent host-owned columns as running without an interrupted error
    let (_dirs, store, mut rt) = window();
    let _hooks = native::hooks::install(store, fake("m1-app-server.py", "interrupt"));
    launch_fixture_comparison(&mut rt);
    pump(&mut rt, "two live comparison column records", |s| {
        let Some(cmp) = s.compare.compares.first() else { return false };
        let running = locust_core::engine_api::api().running();
        cmp.slots.len() == 2 && cmp.slots.iter().all(|slot| slot.mission_ids.last().is_some_and(|id|
            running.contains(id) && column_ledger_records(id, "run.started")))
    });
    let ids = compare_column_ids(&rt.state);
    for id in &ids {
        age_compare_ledger(&native::find_ledger(id).unwrap());
    }
    rt.update(|s, _| {
        s.compare.snapshots.clear();
        compare_view::reload_compares(s);
        crate::compare_view::wait_for_compares(s);
        compare_view::poll(s);
    });
    settle(&mut rt);
    assert_eq!(compare_column_ids(&rt.state), ids);
    for (id, letter) in ids.iter().zip(["a", "b"]) {
        let snap = &rt.state.compare.snapshots[id];
        assert!(snap.running && !snap.interrupted);
        assert!(snap.recovery.is_none());
        assert!(text_in(&rt, &format!("compare-head-{letter}")).contains(&"working".to_owned()));
    }
}

fn compare_ledger(store: &Store, id: &str) -> PathBuf {
    let dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{id}.jsonl"));
    let created = json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
        "missionId":id,"runtime":"opencode","model":"opencode/nemotron-3-ultra-free",
        "prompt":"Add a discount code field.","createdAt":"2026-10-05T17:22:29.756Z"
    }});
    std::fs::write(&file, format!("{created}\n")).unwrap();
    file
}

fn append_compare_event(file: &Path, event: serde_json::Value) {
    use std::io::Write;
    let record = json!({"schemaVersion":27,"recordType":"mission.event","event":event});
    writeln!(std::fs::OpenOptions::new().append(true).open(file).unwrap(), "{record}").unwrap();
}

fn recorded_completion(id: &str) -> serde_json::Value {
    let mut event: serde_json::Value = serde_json::from_str(
        include_str!("../../../desktop/test/fixtures/compare-column-completed.json")
    ).unwrap();
    event["missionId"] = json!(id);
    event
}

fn reopen_recorded_compare(rt: &mut Runtime<State>, id: String) {
    rt.update(move |s, _| {
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some(id.clone());
        s.compare.loaded = false;
        compare_view::reload_compares(s);
        compare_view::wait_for_compares(s);
        compare_view::await_display_ledgers(s);
    });
    settle(rt);
}

#[test]
fn compare_view_leaves_unowned_interruption_as_an_interruption() {
    // case: leaves a genuinely interrupted record alone when the host owns no process
    let (_dirs, store, mut rt) = window();
    let cmp = recorded_comparison(&store);
    let file = compare_ledger(&store, "m_a1");
    age_compare_ledger(&file);
    reopen_recorded_compare(&mut rt, cmp.compare_id);
    let snap = &rt.state.compare.snapshots["m_a1"];
    assert!(!snap.running && snap.interrupted);
    assert!(text_in(&rt, "compare-head-a").contains(&"interrupted".to_owned()));
}

#[test]
fn compare_view_terminal_receipt_beats_the_engines_still_live_answer() {
    // case: keeps an already-held terminal receipt ahead of an older live history answer
    let (_dirs, store, mut rt) = window();
    let _hooks = native::hooks::install(store, fake("m1-app-server.py", "success"));
    struct Release;
    impl Drop for Release {
        fn drop(&mut self) {
            native::hooks::HOLD_WIND_DOWN.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let _release = Release;
    native::hooks::HOLD_WIND_DOWN.store(true, std::sync::atomic::Ordering::Relaxed);
    launch_fixture_comparison(&mut rt);
    pump(&mut rt, "both completed receipts", |s| {
        let Some(cmp) = s.compare.compares.first() else { return false };
        cmp.slots.len() == 2 && cmp.slots.iter().all(|slot| slot.mission_ids.last()
            .is_some_and(|id| column_ledger_records(id, "run.completed")))
    });
    let ids = compare_column_ids(&rt.state);
    assert!(ids.iter().all(|id| locust_core::engine_api::api().owns(id)));
    // Every record a column's end writes (its share links, its checks) lands before its wind-down: read the receipts
    // only once both have reached it, or the second reading sees a later record and a later duration than the first.
    pump(&mut rt, "both columns at their wind-down", |_| {
        let held = locust_core::invariants::lock(&native::hooks::AT_WIND_DOWN).clone();
        ids.iter().all(|id| held.contains(id))
    });
    let id = rt.state.compare.active_id.clone().unwrap();
    reopen_recorded_compare(&mut rt, id.clone());
    let before = rt.state.compare.snapshots.clone();
    assert!(ids.iter().all(|id| !before[id].running));
    reopen_recorded_compare(&mut rt, id);
    for id in ids {
        let after = &rt.state.compare.snapshots[&id];
        assert_eq!(after.items, before[&id].items);
        assert!(!after.running && !after.interrupted && !after.failed);
    }
}

#[test]
fn compare_view_recovers_a_completion_recorded_before_the_column_is_opened() {
    // case: replays the recorded completion that arrived before history named its run
    let (_dirs, store, mut rt) = window();
    let file = compare_ledger(&store, "m_a1");
    let history = recorded_completion("m_a1");
    assert_eq!(history["payload"]["process"]["exitCode"], 0);
    append_compare_event(&file, history);
    let cmp = recorded_comparison(&store);
    reopen_recorded_compare(&mut rt, cmp.compare_id.clone());
    let receipt = rt.state.compare.snapshots["m_a1"].clone();
    assert!(!receipt.running && !receipt.interrupted && !receipt.failed);
    reopen_recorded_compare(&mut rt, cmp.compare_id);
    let after = &rt.state.compare.snapshots["m_a1"];
    assert_eq!(after.items, receipt.items);
    assert!(!after.running && !after.interrupted && !after.failed);
}

#[test]
fn compare_view_reads_the_ledger_in_order_through_completion() {
    // case: replays every queued update in order without replacing a completed ledger phase with running
    let (_dirs, store, mut rt) = window();
    let cmp = recorded_comparison(&store);
    let file = compare_ledger(&store, "m_a1");
    reopen_recorded_compare(&mut rt, cmp.compare_id.clone());
    assert!(rt.state.compare.snapshots["m_a1"].running);
    for (sequence, words) in [(1, "Ordered"), (2, " reply.")] {
        append_compare_event(&file, json!({"sequence":sequence,"occurredAt":"2026-10-05T17:22:31.000Z",
            "type":"message.delta","payload":{"itemId":"reply","operation":"append","text":words,"final":sequence == 2}}));
    }
    append_compare_event(&file, recorded_completion("m_a1"));
    reopen_recorded_compare(&mut rt, cmp.compare_id);
    assert!(text_in(&rt, "compare-body-a").contains(&"Ordered reply.".to_owned()));
    let snap = &rt.state.compare.snapshots["m_a1"];
    assert!(!snap.running && !snap.interrupted);
}

#[test]
fn compare_view_keeps_tail_updates_wired_after_each_comparison_reload() {
    // case: connects every history read and late known-run update to reload recovery
    let (_dirs, store, mut rt) = window();
    let cmp = recorded_comparison(&store);
    let a = compare_ledger(&store, "m_a1");
    let b = compare_ledger(&store, "m_b1");
    reopen_recorded_compare(&mut rt, cmp.compare_id.clone());
    assert_eq!(compare_column_ids(&rt.state), ["m_a1", "m_b1"]);
    assert!(rt.state.compare.snapshots["m_a1"].running && rt.state.compare.snapshots["m_b1"].running);
    append_compare_event(&b, recorded_completion("m_b1"));
    rt.update(|s, _| { compare_view::await_display_ledgers(s); });
    assert!(rt.state.compare.snapshots["m_a1"].running && !rt.state.compare.snapshots["m_b1"].running);
    reopen_recorded_compare(&mut rt, cmp.compare_id);
    append_compare_event(&a, recorded_completion("m_a1"));
    rt.update(|s, _| { compare_view::await_display_ledgers(s); });
    assert!(!rt.state.compare.snapshots["m_a1"].running && !rt.state.compare.snapshots["m_b1"].running);
}

#[test]
fn a_judge_is_asked_on_the_model_its_choices_offer_first() {
    // your-own-models-can-judge (0.810): the judge Ask a judge starts is the first of judge_choices_for's order, a free
    // model ahead of the catalogue's paid one, not the first the comparison happens to list.
    let (_dirs, store, mut rt) = window();
    let _g = native::hooks::install(store.clone(), fake("m1-app-server.py", "success"));
    let model = |id: &str, name: &str| locust_core::engine::Model { id: id.into(), name: name.into(), efforts: Vec::new() };
    rt.state.models.insert(
        "codex".into(),
        vec![locust_core::engine::Models {
            teammate: None,
            runtime: "codex".into(),
            model: None,
            effort: None,
            models: vec![model("paid-judge", "Paid Judge"), model("judge-free", "Judge Free")],
        }],
    );

    click(&mut rt, "compare-mode-chip");
    click(&mut rt, "compare-mode-compare");
    type_and_send(&mut rt, "Synthetic prompt");
    pump(&mut rt, "both columns to answer", all_slots_answered);
    click(&mut rt, "compare-ask-judge");
    pump(&mut rt, "the judge admission receipt", |s| {
        compare_view::on_screen(s).is_some_and(|compare| compare.judge.is_some())
    });

    let cid = rt.state.compare.active_id.clone().unwrap();
    let cmp = locust_core::compare::CompareStore::from_store(&store).unwrap().get(&cid).unwrap().unwrap();
    let judge = cmp.judge.expect("a judge was asked");
    assert_eq!((judge.route.runtime.as_str(), judge.route.model.as_str()), ("codex", "judge-free"));
    assert_eq!(judge.route.label.as_deref(), Some("Judge Free"));
}

#[test]
fn a_model_of_your_own_that_only_chats_is_never_offered_as_a_judge() {
    // 23 Nov merge check: a break making the window pass every own model as able to use tools survived. A chat-only
    // model of your own gets no tools, and a long brief reaches a judge as files to read, so it is left out (0.810).
    let (_dirs, store, mut rt) = window();
    let owned = locust_core::own_models::OwnModels::new(store.root(), std::sync::Arc::new(locust_core::own_models::NoBox));
    let talker = owned.add("Talker", "http://127.0.0.1:9/v1", "talk-1", None, true).unwrap();
    let worker = owned.add("Worker", "http://127.0.0.1:9/v1", "work-1", None, false).unwrap();
    let route = |one: &locust_core::own_models::PublicOwnModel| locust_core::own_models::own_route_model(&one.own_id, &one.model);
    let model = |id: String, name: &str| locust_core::engine::Model { id, name: name.into(), efforts: Vec::new() };
    rt.state.models.insert(
        "opencode".into(),
        vec![locust_core::engine::Models {
            teammate: None,
            runtime: "opencode".into(),
            model: None,
            effort: None,
            models: vec![model(route(&talker), "Talker"), model(route(&worker), "Worker")],
        }],
    );
    let offered: Vec<String> = crate::compare_view::judge_choices(&rt.state).into_iter().map(|c| c.model).collect();
    assert!(offered.contains(&route(&worker)), "a model of your own that uses tools can judge: {offered:?}");
    assert!(!offered.contains(&route(&talker)), "a chat-only model of your own is left out: {offered:?}");
}

#[path = "blind_compare_126_cases.rs"]
mod blind_compare_126_cases;

// Electron shared/compare.ts compareRefusalOf (af9822642), held at core/src/compare.rs:624: two columns on the same
// model with nothing of their own to tell them apart are no comparison. The window asks the same refusal before it
// stores or starts anything (compare_view.rs launch_compare).
#[test]
fn the_window_refuses_two_identical_columns_and_stores_nothing() {
    let (_dirs, store, mut rt) = window();
    rt.update(|s, _| {
        s.compare.picks[1].model = s.compare.picks[0].model.clone();
        s.compare.picks[1].label = s.compare.picks[0].label.clone();
        s.draft.replace_text("Which is faster?");
        crate::compare_view::start_comparison(s, None);
    });
    assert_eq!(
        rt.state.compare.problem.as_deref(),
        Some("Pick different models, or give each column its own teammate instructions. Nothing was started.")
    );
    let stored = locust_core::compare::CompareStore::from_store(&store).unwrap().list().unwrap();
    assert!(stored.is_empty(), "nothing was stored: {}", stored.len());
}

/// Review 13 Dec: Compare's send emptied the box before the comparison could refuse, so a refused ask lost the words
/// typed (App.tsx send: a comparison that could not start returns its reason, and the box keeps them).
#[test]
fn a_comparison_that_is_refused_keeps_the_words_in_the_box() {
    let (_dirs, _store, mut rt) = window();
    settle(&mut rt);
    let same = crate::compare_view::ComparePick {
        runtime: "codex".into(),
        model: "synthetic-model".into(),
        account: None,
        effort: None,
        label: Some("model-alpha".into()),
    };
    rt.update(|s, _| {
        s.compare.composer_mode = crate::compare_view::CompareComposerMode::Compare;
        s.compare.picks = vec![same.clone(), same.clone()];
        s.draft.replace_text("A long ask written with care");
        crate::compare_view::start_comparison(s, None);
    });
    assert_eq!(
        rt.state.compare.problem.as_deref(),
        Some("Pick different models, or give each column its own teammate instructions. Nothing was started.")
    );
    assert_eq!(rt.state.draft.text, "A long ask written with care", "the words stay to be sent again");
}

#[path = "compare_127_cases.rs"]
mod compare_127_cases;

fn hold_compare_io(
    rt: &mut Runtime<State>,
) -> (
    std::sync::mpsc::Receiver<std::thread::ThreadId>,
    std::sync::mpsc::Sender<()>,
) {
    let window = std::thread::current().id();
    let (entered, entering) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    rt.update(move |s, _| {
        s.compare.file_work_test_gate = Some(Box::new(move || {
            let executing = std::thread::current().id();
            entered.send(executing).unwrap();
            // The synchronous base is red without hanging the window; the worker waits.
            if executing != window {
                let _ = released.recv_timeout(Duration::from_secs(10));
            }
        }));
    });
    (entering, release)
}

// case: Electron main/index.ts:7973-7991,8051-8105 awaits Compare file work outside the renderer.
#[test]
fn compare_send_leaves_the_window_free_for_a_held_copy_job() {
    let (dirs, store, mut rt) = window();
    let _g = native::hooks::install(store.clone(), fake("m1-app-server.py", "success"));
    rt.update(|s, _| {
        s.home.folder_path = Some(dirs.0.join("work").to_string_lossy().into_owned());
        s.compare.changes = true;
    });
    click(&mut rt, "compare-mode-chip");
    click(&mut rt, "compare-mode-compare");
    let (entered, release) = hold_compare_io(&mut rt);
    type_and_send(&mut rt, "One comparison, not two");

    assert_ne!(
        entered.recv_timeout(Duration::from_secs(5)).unwrap(),
        std::thread::current().id(),
        "Compare filesystem work must not run on the window thread"
    );
    let comparisons = locust_core::compare::CompareStore::from_store(&store).unwrap();
    assert!(comparisons.list().unwrap().is_empty(), "the running job has not touched the store");
    rt.frame(0.05);
    assert!(rt.find("composer").is_some(), "the originating window keeps drawing while held");
    type_and_send(&mut rt, "A second press");
    release.send(()).unwrap();

    pump(&mut rt, "the Compare receipt to land", |s| s.compare.active_id.is_some());
    let saved = comparisons.list().unwrap();
    assert_eq!(saved.len(), 1, "the second press never starts another comparison");
    assert_eq!(saved[0].prompt, "One comparison, not two");
    assert_eq!(saved[0].changes_in, Some(locust_core::compare::ChangesIn::Copy));
    assert_eq!(rt.state.compare.active_id.as_deref(), Some(saved[0].compare_id.as_str()));
}

#[inline(never)]
fn compare_two_changed_copies() -> (Dirs, Store, Box<Runtime<State>>, String) {
    use locust_core::compare::{ChangesIn, CompareRoute, CompareSlotId, CompareStore, CreateCompareInput};
    let (dirs, store, mut rt) = boxed_window();
    let workspace = dirs.0.join("work");
    std::fs::write(workspace.join("notes.txt"), "before\n").unwrap();
    let cmp_store = CompareStore::from_store(&store).unwrap();
    let cmp = cmp_store.create(CreateCompareInput {
        teammate_id: None,
        prompt: "Update notes.txt".into(),
        routes: vec![CompareRoute::new("codex", "gpt-6"), CompareRoute::new("codex", "sonnet")],
        changes: true, changes_in: Some(ChangesIn::Copy), blind: false, base: None, rerun_of: None,
    }).unwrap();
    let copy_root = locust_core::compare_copies::compare_root(&store);
    for (slot, mission, text) in [
        (CompareSlotId::A, "kept-a", "from A\n"),
        (CompareSlotId::B, "kept-b", "from B\n"),
    ] {
        let copy = locust_core::compare_copies::make_compare_copy(&workspace, &cmp.compare_id, slot, &copy_root, None).unwrap();
        std::fs::write(copy.join("notes.txt"), text).unwrap();
        cmp_store.add_turn(&cmp.compare_id, slot, mission).unwrap();
        rt.state.compare.snapshots.insert(mission.into(), ledger::Snapshot {
            tip: mission.into(),
            items: vec![ledger::Item::Assistant { item_id: mission.into(), text: text.into(), r#final: true }],
            ..Default::default()
        });
    }
    rt.update(|s, _| {
        s.home.folder_path = Some(workspace.to_string_lossy().into_owned());
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some(cmp.compare_id.clone());
        crate::compare_view::reload_compares(s);
        crate::compare_view::wait_for_compares(s);
    });
    (dirs, store, rt, cmp.compare_id)
}

// case: Electron main/index.ts:8117-8145 awaits the Keep result, then removes the other copies.
#[test]
fn compare_keep_leaves_the_window_free_while_one_copy_is_being_brought_in() {
    use locust_core::compare::{CompareSlotId, CompareStore};
    let (dirs, store, mut rt, id) = compare_two_changed_copies();
    let workspace = dirs.0.join("work");
    let cmp_store = CompareStore::from_store(&store).unwrap();
    let (entered, release) = hold_compare_io(&mut rt);
    click(&mut rt, "compare-keep-a");
    assert_ne!(
        entered.recv_timeout(Duration::from_secs(5)).unwrap(),
        std::thread::current().id(),
        "Keep filesystem work must not run on the window thread"
    );
    assert_eq!(std::fs::read_to_string(workspace.join("notes.txt")).unwrap(), "before\n");
    let untouched = cmp_store.get(&id).unwrap().unwrap();
    assert!(untouched.kept.is_none(), "the held job has not written its receipt");
    rt.frame(0.05);
    assert!(rt.find("compare-bar").is_some(), "Compare still draws while the worker is held");
    click(&mut rt, "compare-keep-b");
    release.send(()).unwrap();

    pump(&mut rt, "the Keep receipt to land", |s| s.compare.compares.iter().any(|c| {
        c.compare_id == id && c.kept.is_some()
    }));
    let kept = cmp_store.get(&id).unwrap().unwrap().kept.unwrap();
    assert_eq!(kept.slot, CompareSlotId::A, "a second press cannot replace the first Keep");
    assert_eq!(std::fs::read_to_string(workspace.join("notes.txt")).unwrap(), "from A\n");
}

// A real Keep press must release its own local page capabilities before
// the held copy worker is permitted to touch any files. An unrelated page
// in this very same browser host is deliberately kept open.
#[inline(never)]
fn job254_kept_pages_fixture() -> (Dirs, Store, Box<Runtime<State>>, String) {
    compare_two_changed_copies()
}
#[test]
fn job254_keep_closes_only_its_copy_pages_before_the_worker_runs() {
    use locust_core::compare::{CompareSlotId,CompareStore};
    let (dirs,store,mut rt,id)=job254_kept_pages_fixture();
    let workspace=dirs.0.join("work");
    let root=locust_core::compare_copies::compare_root(&store);
    let [a,b,other]=[root.join(format!("{id}-a")),root.join(format!("{id}-b")),root.join("cmp_unrelated-a")];
    std::fs::create_dir_all(&other).unwrap();
    let host=rt.state.browser.host.clone();
    let opened={
        let mut host=crate::invariants::lock(&host);
        let mut opened=vec![];
        for (root,body) in [(&a,"<h1>A</h1>"),(&b,"<h1>B</h1>"),(&other,"<h1>Unrelated</h1>"),(&workspace,"<h1>Project</h1>")]{
            // Mount nested pages too: deleting a copy is blocked by any
            // retained directory handle beneath it, not just its root.
            let site=if root==&workspace{"project-site"}else{"site"};
            let page=root.join(site).join("index.html");
            std::fs::create_dir_all(page.parent().unwrap()).unwrap();
            std::fs::write(&page,body).unwrap();
            let tab=host.add(crate::browser::Profile(None)).unwrap();
            host.open_page(tab,&page,root).unwrap();
            let addr=host.preview_mount(tab).unwrap().to_owned();
            assert_eq!(host.read_preview(tab,&addr,&addr).body,body.as_bytes());
            opened.push((tab,addr,body));
        }
        // Closed browser pane can still own page mounts; Keep remains
        // reachable in its ordinary comparison seat.
        host.open=false;
        opened
    };
    // The person's project must not have gained a conflict: the original
    // project page was created after making both compare copies.
    let (entered,release)=hold_compare_io(&mut rt);
    click(&mut rt,"compare-keep-a");
    let _=entered.recv_timeout(Duration::from_secs(5)).unwrap();
    {
        let host=crate::invariants::lock(&host);
        for (i,(tab,addr,body)) in opened.iter().enumerate(){
            let read=host.read_preview(*tab,addr,addr);
            if i<2{
                assert_eq!(read.status,404,"copy page still had authority before Keep");
                assert!(!host.tabs.iter().any(|t|t.id==*tab));
            }else{
                assert_eq!(read.status,200,"unrelated page was closed");
                assert_eq!(read.body,body.as_bytes());
            }
        }
    }
    assert!(a.is_dir()&&b.is_dir(),"the worker is still held");
    assert!(CompareStore::from_store(&store).unwrap().get(&id).unwrap().unwrap().kept.is_none());
    release.send(()).unwrap();
    pump(&mut rt,"the Keep receipt to land",|s|s.compare.compares.iter().any(|c|c.compare_id==id&&c.kept.is_some()));
    assert_eq!(CompareStore::from_store(&store).unwrap().get(&id).unwrap().unwrap().kept.unwrap().slot,CompareSlotId::A);
    assert_eq!(std::fs::read_to_string(workspace.join("notes.txt")).unwrap(),"from A\n");
    assert!(!a.exists()&&!b.exists(),"copy pages released their handles");
    assert!(other.is_dir(),"another comparison's folder stays");
}

// Electron main/index.ts:8125–8136 awaits a refusal before any persistent Keep receipt.
#[test]
fn compare_keep_only_says_the_file_conflict_after_the_worker_answers() {
    use locust_core::compare::CompareStore;
    let (dirs, store, mut rt, id) = compare_two_changed_copies();
    let target = dirs.0.join("work").join("notes.txt");
    std::fs::write(&target, "user's own work\n").unwrap();
    let (entered, release) = hold_compare_io(&mut rt);
    click(&mut rt, "compare-keep-a");
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(rt.state.compare.problem.is_none(), "a pending press has no refusal yet");
    release.send(()).unwrap();
    pump(&mut rt, "the worker's file conflict", |s| !compare_view::file_work_busy(s));
    assert_eq!(rt.state.compare.problem.as_deref(), Some(
        "You have changed notes.txt yourself, and this answer changes them too, so nothing was put into your folder. Save or undo your change first, then keep it again."
    ));
    assert!(CompareStore::from_store(&store).unwrap().get(&id).unwrap().unwrap().kept.is_none());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "user's own work\n");
}

// Electron's renderer awaits an independent host reply; Native keeps its result without refocusing
// a page the user left while the file work was still running.
#[test]
fn compare_launch_lands_durably_without_stealing_the_new_page() {
    let (dirs, store, mut rt) = window();
    let _g = native::hooks::install(store.clone(), fake("m1-app-server.py", "success"));
    rt.update(|s, _| s.home.folder_path = Some(dirs.0.join("work").to_string_lossy().into_owned()));
    click(&mut rt, "compare-mode-chip");
    click(&mut rt, "compare-mode-compare");
    let (entered, release) = hold_compare_io(&mut rt);
    type_and_send(&mut rt, "The original comparison");
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Team));
    release.send(()).unwrap();
    pump(&mut rt, "the background Compare receipt", |s| !compare_view::file_work_busy(s));
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Team), "a late launch cannot take back the page");
    assert!(rt.state.compare.active_id.is_none());
    let saved = locust_core::compare::CompareStore::from_store(&store).unwrap().list().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].prompt, "The original comparison");
}

// Electron c29efbfd1 App.tsx:5181–5182 and Composer.tsx:1326–1337:
// a late failed Compare request gives its words and the reason back to the composer.
#[test]
fn compare_background_refusal_puts_the_exact_draft_and_problem_back() {
    let (_dirs, store, mut rt) = window();
    let saved = store.root().join("compares.json");
    click(&mut rt, "compare-mode-chip");
    click(&mut rt, "compare-mode-compare");
    let (entered, release) = hold_compare_io(&mut rt);
    let words = "  First line\nSecond line.  ";
    type_and_send(&mut rt, words);
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    std::fs::write(saved, "{bad JSON").unwrap();
    release.send(()).unwrap();
    pump(&mut rt, "the background Compare refusal", |s| !compare_view::file_work_busy(s));
    assert_eq!(rt.state.draft.text, words, "a refused Compare must not lose the typed draft");
    let why = locust_core::compare::UNREADABLE;
    assert_eq!(rt.state.compare.problem.as_deref(), Some(why));
    rt.frame(0.016);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(why)), "the composer shows why the comparison did not start");
}

// A lost launch receipt does not establish whether it dispatched. Keep the
// person's exact words in a non-sendable, conversation-owned notice.
fn job259_visible_held_compare(rt:&Runtime<State>, words:&str)->bool {
    let all=rt.elements();
    let Some(parent)=all.iter().find(|e|!e.exiting&&e.key.as_deref()==Some("compare-held-launches")) else{return false};
    all.iter().any(|e|!e.exiting&&!e.inert&&e.opacity>0.0&&e.visible[2]>0.0&&e.visible[3]>0.0
        && e.path.starts_with(&(parent.path.clone()+"/")) && e.text.as_deref()==Some(words))
}
fn job259_arm_lost_compare(rt:&mut Runtime<State>)->std::sync::mpsc::Receiver<()>{
    let (entered,notice)=std::sync::mpsc::channel();
    rt.update(move |s,_|{
        s.compare.file_work_test_gate=Some(Box::new(move||{
            entered.send(()).unwrap();
            panic!("made-up lost comparison worker receipt");
        }));
    });
    notice
}
fn job259_lose_comparison_receipt(rt:&mut Runtime<State>,words:&str){
    let notice=job259_arm_lost_compare(rt);
    type_and_send(rt,words);
    notice.recv_timeout(Duration::from_secs(5)).unwrap();
    pump(rt,"the unknown launch receipt",|s|!compare_view::file_work_busy(s));
    settle(rt);
}
#[test]
fn job259_unconfirmed_compare_keeps_the_original_words_outside_the_send_box(){
    let (_dirs,store,mut rt)=boxed_window();
    let _hooks=native::hooks::install(store.clone(),fake("m1-app-server.py","success"));
    click(&mut rt,"compare-mode-chip");
    click(&mut rt,"compare-mode-compare");
    let original=crate::composer_wiring::conversation_draft_key(&rt.state).unwrap();
    let words="Compare these made-up designs.\nPreserve my exact words.";
    job259_lose_comparison_receipt(&mut rt,words);
    let why=locust_core::compare::UNKNOWN_COMPARISON;
    assert_eq!(rt.state.compare.problem.as_deref(),Some(why));
    assert_eq!(rt.state.send_refusals.get(&original).map(String::as_str),Some(why));
    assert!(rt.state.draft.text.is_empty(),"unknown must never restore the sendable draft");
    assert!(rt.state.attached.is_empty());
    assert!(rt.state.compare.active_id.is_none());
    assert!(locust_core::compare::CompareStore::from_store(&store).unwrap().list().unwrap().is_empty(),
        "no comparison record exists from which the original words could be read");
    assert!(job259_visible_held_compare(&rt,words),"the original box must actually draw its exact held words");
    click(&mut rt,"composer");
    rt.paste("A newer thought");settle(&mut rt);
    assert_eq!(rt.state.draft.text,"A newer thought");
    assert!(job259_visible_held_compare(&rt,words),"a person writing more must not lose the earlier unknown words");
    // A separate deliberate press, still no receipt and no automatic replay.
    let discard_first=rt.elements().iter().find_map(|e|e.key.as_ref().filter(|k|k.starts_with("compare-held-discard-")).cloned()).unwrap();
    let notice=job259_arm_lost_compare(&mut rt);
    rt.key(Key::Enter.into());rt.frame(0.016);
    notice.recv_timeout(Duration::from_secs(5)).unwrap();
    pump(&mut rt,"the second unknown launch receipt",|s|!compare_view::file_work_busy(s));
    settle(&mut rt);
    assert!(rt.state.draft.text.is_empty());
    assert!(job259_visible_held_compare(&rt,words),"a new deliberate send cannot erase the older held words");
    assert!(job259_visible_held_compare(&rt,"A newer thought"),"the second receipt holds only its own words");
    click(&mut rt,&discard_first);
    assert!(!job259_visible_held_compare(&rt,words));
    assert!(job259_visible_held_compare(&rt,"A newer thought"));
    assert!(rt.state.draft.text.is_empty(),"Discard must not send or return words to the box");
    assert!(locust_core::compare::CompareStore::from_store(&store).unwrap().list().unwrap().is_empty());
}

#[test]
fn job259_unknown_compare_words_remain_in_their_own_box_across_a_visit(){
    let (dirs,store,mut rt)=boxed_window();
    let _hooks=native::hooks::install(store.clone(),fake("m1-app-server.py","success"));
    let mut other=teammate(&dirs.0);other.id="tm_other".into();other.name="Other".into();
    // Both have a conversation, so both have a box: a page without one could show no words anyway. Neither has a folder
    // of its own, so they work where Home is.
    rt.update(|s,_|{let mut team=s.teammates.clone();team.push(other);for one in &mut team{one.folder=None;}apply_team(s,team);});
    let work=dirs.0.join("work").to_string_lossy().into_owned();
    rt.update(move |s,_|s.home.folder_path=Some(work));settle(&mut rt);
    let original=crate::composer_wiring::conversation_draft_key(&rt.state).unwrap();
    click(&mut rt,"compare-mode-chip");click(&mut rt,"compare-mode-compare");
    let words="A second made-up comparison whose answer is lost.";
    let (entered,notice)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    rt.update(move |s,_|s.compare.file_work_test_gate=Some(Box::new(move||{
        entered.send(()).unwrap();held.recv().unwrap();panic!("made-up late unknown receipt");
    })));
    type_and_send(&mut rt,words);notice.recv_timeout(Duration::from_secs(5)).unwrap();
    click(&mut rt,"teammate-tm_other");
    assert_ne!(crate::composer_wiring::conversation_draft_key(&rt.state).as_deref(),Some(original.as_str()));
    release.send(()).unwrap();
    pump(&mut rt,"the late unknown receipt landed",|s|!compare_view::file_work_busy(s));settle(&mut rt);
    assert!(rt.find("composer").is_some(),"another box is on screen");
    assert!(crate::composer_wiring::conversation_draft_key(&rt.state).is_some_and(|key|key!=original));
    assert!(!job259_visible_held_compare(&rt,words),"no unknown text in another box");
    assert!(rt.state.draft.text.is_empty());
    click(&mut rt,"teammate-tm_codec");
    assert_eq!(crate::composer_wiring::conversation_draft_key(&rt.state).as_deref(),Some(original.as_str()));
    assert!(job259_visible_held_compare(&rt,words),"returning to the original box keeps its held words");
    // A new conversation's box is the same in every project; the words were for this one.
    assert!(original.starts_with("pending:"));
    let here=rt.state.home.folder_path.clone();
    rt.update(|s,_|s.home.folder_path=Some("/made/up/other-project".into()));settle(&mut rt);
    assert_eq!(crate::composer_wiring::conversation_draft_key(&rt.state).as_deref(),Some(original.as_str()));
    assert!(rt.find("composer").is_some()&&!job259_visible_held_compare(&rt,words),"not in another project's box");
    rt.update(move |s,_|s.home.folder_path=here);settle(&mut rt);
    assert!(job259_visible_held_compare(&rt,words));
    assert!(rt.state.draft.text.is_empty());
    assert!(locust_core::compare::CompareStore::from_store(&store).unwrap().list().unwrap().is_empty());
}

/// A teammate's own folder comes before the project Home shows, for the words as for the comparison itself.
#[test]
fn unknown_compare_words_stay_with_the_teammates_own_folder(){
    let (dirs,store,mut rt)=boxed_window();
    let _hooks=native::hooks::install(store.clone(),fake("m1-app-server.py","success"));
    let mut own=teammate(&dirs.0);own.folder=Some(dirs.0.join("work").to_string_lossy().into_owned());
    rt.update(move |s,_|{s.home.folder_path=Some("/made/up/first-project".into());apply_team(s,vec![own]);});settle(&mut rt);
    click(&mut rt,"compare-mode-chip");click(&mut rt,"compare-mode-compare");
    rt.update(|s,_|s.compare.file_work_test_gate=Some(Box::new(||panic!("made-up unknown receipt"))));
    let words="A made-up comparison in the teammate's folder.";
    type_and_send(&mut rt,words);
    pump(&mut rt,"the unknown receipt landed",|s|!compare_view::file_work_busy(s));settle(&mut rt);
    assert!(crate::composer_wiring::conversation_draft_key(&rt.state).unwrap().starts_with("pending:"));
    assert!(job259_visible_held_compare(&rt,words));
    rt.update(|s,_|s.home.folder_path=Some("/made/up/other-project".into()));settle(&mut rt);
    assert!(rt.find("composer").is_some()&&job259_visible_held_compare(&rt,words),"it still works in its own folder");
    rt.update(|s,_|{let mut team=s.teammates.clone();team[0].folder=Some("/made/up/moved".into());apply_team(s,team);});settle(&mut rt);
    assert!(rt.find("composer").is_some()&&!job259_visible_held_compare(&rt,words),"not in another folder's box");
}

#[test]
fn a_comparison_that_started_or_was_plainly_refused_holds_no_words(){
    for refused in [false,true] {
        let (dirs,store,mut rt)=boxed_window();
        let _hooks=native::hooks::install(store.clone(),fake("m1-app-server.py","success"));
        rt.update(|s,_|s.home.folder_path=Some(dirs.0.join("work").to_string_lossy().into_owned()));
        click(&mut rt,"compare-mode-chip");click(&mut rt,"compare-mode-compare");
        let (entered,release)=hold_compare_io(&mut rt);
        let words="A comparison whose answer arrives.";
        type_and_send(&mut rt,words);entered.recv_timeout(Duration::from_secs(5)).unwrap();
        if refused { std::fs::write(store.root().join("compares.json"),"{bad JSON").unwrap(); }
        release.send(()).unwrap();
        pump(&mut rt,"the launch's own answer",|s|!compare_view::file_work_busy(s));settle(&mut rt);
        assert_eq!(rt.state.draft.text,if refused {words} else {""},"a refusal gives the words back to the box");
        assert_eq!(rt.state.compare.problem.is_some(),refused);
        assert_eq!(compare_view::held_launch_count(&rt.state),0,"known either way: nothing is held (refused: {refused})");
    }
}

#[test]
fn job259_unknown_compare_words_do_not_follow_the_same_key_to_another_profile(){
    let (dirs,store,mut rt)=boxed_window();
    let _hooks=native::hooks::install(store.clone(),fake("m1-app-server.py","success"));
    click(&mut rt,"compare-mode-chip");click(&mut rt,"compare-mode-compare");
    let words="An original message for one made-up profile.";
    job259_lose_comparison_receipt(&mut rt,words);
    assert!(job259_visible_held_compare(&rt,words));
    let key=crate::composer_wiring::conversation_draft_key(&rt.state).unwrap();
    let second=Store::new(dirs.0.join("other-native"),dirs.0.join("other-electron")).unwrap();
    // A synthetic profile replacement, not an OS sign-in. The draft key is
    // deliberately the same, so the originating profile is the discriminator.
    rt.update(|s,_|s.data=Some(second.clone()));settle(&mut rt);
    assert_eq!(crate::composer_wiring::conversation_draft_key(&rt.state).as_deref(),Some(key.as_str()));
    assert!(!job259_visible_held_compare(&rt,words));
    rt.update(|s,_|s.data=Some(store.clone()));settle(&mut rt);
    assert!(job259_visible_held_compare(&rt,words));
    assert!(rt.state.draft.text.is_empty());
}

#[test]
fn job254_definitely_refused_compare_returns_original_files_to_its_own_draft() {
    for switched in [false,true] {
        let (dirs,store,mut rt)=window();
        let mut other=teammate(&dirs.0);
        other.id="tm_other".into();
        rt.state.teammates.push(other);
        click(&mut rt,"compare-mode-chip");
        click(&mut rt,"compare-mode-compare");
        let original=crate::composer_wiring::conversation_draft_key(&rt.state).unwrap();
        rt.state.attached=vec!["original.md".into()];
        let (entered,release)=hold_compare_io(&mut rt);
        type_and_send(&mut rt,"Original Compare draft");
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        rt.update(move |s,_|{
            if switched {
                s.selected=s.teammates.iter().position(|tm|tm.id=="tm_other").unwrap();
                crate::pages::show(s,crate::pages::Page::Team);
            }
            s.draft.replace_text("New thought");
            s.attached=vec!["newer.md".into()];
        });
        let current=crate::composer_wiring::conversation_draft_key(&rt.state).unwrap();
        std::fs::write(store.root().join("compares.json"),"{bad JSON").unwrap();
        release.send(()).unwrap();
        pump(&mut rt,"the background Compare refusal",|s|!compare_view::file_work_busy(s));
        assert_eq!(rt.state.send_refusals.get(&original).map(String::as_str),Some(locust_core::compare::UNREADABLE));
        if switched {
            assert_eq!(rt.state.attached,["newer.md"]);
            rt.update(|s,_|crate::composer_wiring::switch_draft_box(s,Some(current),Some(original)));
            assert_eq!(rt.state.attached,["original.md"]);
        } else {
            assert_eq!(rt.state.attached,["original.md","newer.md"]);
        }
    }
}

// Electron c29efbfd1 Composer.tsx:1332–1340: a newer thought is never overwritten,
// and another conversation never receives the refused comparison's words.
#[test]
fn compare_background_refusal_preserves_newer_words_and_the_original_owner() {
    for switched in [false, true] {
        let (dirs, store, mut rt) = window();
        let mut other = teammate(&dirs.0);
        other.id = "tm_other".into();
        rt.state.teammates.push(other);
        click(&mut rt, "compare-mode-chip");
        click(&mut rt, "compare-mode-compare");
        let original = crate::composer_wiring::conversation_draft_key(&rt.state).unwrap();
        let (entered, release) = hold_compare_io(&mut rt);
        type_and_send(&mut rt, "Original Compare draft");
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        rt.update(move |s, _| {
            if switched {
                s.selected = s.teammates.iter().position(|tm| tm.id == "tm_other").unwrap();
                crate::pages::show(s, crate::pages::Page::Team);
            }
            s.draft.replace_text("New thought");
        });
        let current = crate::composer_wiring::conversation_draft_key(&rt.state).unwrap();
        assert_eq!(current != original, switched);
        std::fs::write(store.root().join("compares.json"), "{bad JSON").unwrap();
        release.send(()).unwrap();
        pump(&mut rt, "the background Compare refusal", |s| !compare_view::file_work_busy(s));
        if switched {
            assert_eq!(rt.state.draft.text, "New thought", "do not replace a different composer");
            assert_eq!(rt.state.drafts.get(&original), Some("Original Compare draft"));
            assert!(!rt.state.send_refusals.contains_key(&current));
        } else {
            assert_eq!(rt.state.draft.text, "Original Compare draft\n\nNew thought", "restore without overwriting new words");
        }
        assert_eq!(rt.state.send_refusals.get(&original).map(String::as_str), Some(locust_core::compare::UNREADABLE));
    }
}

#[path = "compare_start_controls_tests.rs"]
mod compare_start_controls_tests;

// App.tsx:5183–5202 at 3f8b2e0b2: Keep awaits each active, named
// mission in the OTHER columns before it asks the host to keep the answer.
struct KeepStopSeen {
    id: String,
    worker: std::thread::ThreadId,
    original_words: String,
    copies_exist: bool,
    kept_receipt: bool,
}

struct KeepStopEngine {
    seen: std::sync::mpsc::Sender<KeepStopSeen>,
    released: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
    refuse: bool,
    folder: PathBuf,
    copies: Vec<PathBuf>,
    store: Store,
    compare_id: String,
    read_refuse: Option<(std::sync::mpsc::Sender<std::thread::ThreadId>, std::sync::Mutex<std::sync::mpsc::Receiver<()>>)>,
}

impl locust_core::engine_api::EngineApi for KeepStopEngine {
    fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
        Some(locust_core::engine_api::PresentationReads::from_local(self))
    }
    fn send(&self, _: native::Send, _: native::Origin) -> Result<locust_core::engine::Started, String> {
        panic!("Keep never starts a run")
    }
    fn running(&self) -> Vec<String> {
        ["other-conversation", "kept-a", "losing-older", "pending:losing", "kept-b"]
            .into_iter().map(str::to_owned).collect()
    }
    fn running_now(&self) -> Result<Vec<String>, String> {
        if let Some((seen, release)) = &self.read_refuse {
            seen.send(std::thread::current().id()).unwrap();
            release.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            return Err("The engine did not answer the live list.".into());
        }
        Ok(self.running())
    }
    fn running_missions_now(&self)->Result<Vec<String>,String>{ self.running_now() }
    fn stop_mission(&self,id:&str)->Result<String,String>{self.stop(id)}
    fn owns(&self, id: &str) -> bool { self.running().iter().any(|run| run == id) }
    fn stop(&self, id: &str) -> Result<String, String> {
        let saved = locust_core::compare::CompareStore::from_store(&self.store).unwrap()
            .get(&self.compare_id).unwrap().unwrap();
        self.seen.send(KeepStopSeen {
            id: id.to_owned(),
            worker: std::thread::current().id(),
            original_words: std::fs::read_to_string(self.folder.join("notes.txt")).unwrap(),
            copies_exist: self.copies.iter().all(|copy| copy.is_dir()),
            kept_receipt: saved.kept.is_some(),
        }).unwrap();
        self.released.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        if self.refuse && id == "losing-older" { Err("Stop refused.".into()) } else { Ok("Stop requested".into()) }
    }
    fn waiting(&self) -> Vec<locust_core::approval::Request> { vec![] }
    fn decide(&self, _: &str, _: locust_core::approval::Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
    fn save_rule_and_decide(&self, _: &locust_core::approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { unreachable!() }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
}

fn keep_stop_witness(test: &str, refuse: bool) {
    const CHILD: &str = "LOCUST_KEEP_STOP_CHILD";
    if std::env::var_os(CHILD).is_none() {
        // The engine is installed once per process; never replace other tests' engines.
        let name = format!("{}::{test}", module_path!());
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&out.stderr));
        return;
    }

    use locust_core::compare::{CompareSlotId, CompareStore};
    let (dirs, store, mut rt, id) = compare_two_changed_copies();
    let workspace = dirs.0.join("work");
    let cmp_store = CompareStore::from_store(&store).unwrap();
    // More than just the newest mission of the other column is still active.
    for mission in ["losing-older", "losing-done", "pending:losing", "losing-current"] {
        cmp_store.add_turn(&id, CompareSlotId::B, mission).unwrap();
    }
    rt.update(|s, _| {
        crate::compare_view::reload_compares(s);
        crate::compare_view::wait_for_compares(s);
    });
    let copy_root = locust_core::compare_copies::compare_root(&store);
    let copies = [CompareSlotId::A, CompareSlotId::B].into_iter()
        .map(|slot| locust_core::compare_copies::make_compare_copy(&workspace, &id, slot, &copy_root, None).unwrap())
        .collect::<Vec<_>>();
    // make_compare_copy returns the already prepared copies, with the edits intact.
    assert_eq!(std::fs::read_to_string(copies[0].join("notes.txt")).unwrap(), "from A\n");
    let (seen, observe) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    let engine = std::sync::Arc::new(KeepStopEngine {
        seen, released: std::sync::Mutex::new(released), refuse,
        folder: workspace.clone(), copies: copies.clone(), store: store.clone(), compare_id: id.clone(), read_refuse: None,
    });
    locust_core::engine_api::install(engine).unwrap();
    let window_thread = std::thread::current().id();

    click(&mut rt, "compare-keep-a");
    let next_stop = |expected: &str| {
        let got = observe.recv_timeout(Duration::from_secs(30))
            .expect("Keep must request Stop before bringing any files in");
        assert_eq!(got.id, expected, "only active, named missions in losing columns stop");
        assert_ne!(got.worker, window_thread, "Stop waits on Keep's worker, not the window");
        assert_eq!(got.original_words, "before\n", "the stop precedes bring-in");
        assert!(got.copies_exist, "the stop precedes copy removal");
        assert!(!got.kept_receipt, "the stop precedes the Keep receipt");
        assert_eq!(std::fs::read_to_string(workspace.join("notes.txt")).unwrap(), "before\n");
        assert!(copies.iter().all(|copy| copy.is_dir()));
        assert!(cmp_store.get(&id).unwrap().unwrap().kept.is_none());
    };
    next_stop("losing-older");
    // A real second pointer press while the first Stop answer is held.
    click(&mut rt, "compare-keep-a");
    assert!(observe.try_recv().is_err(), "no second Stop is asked until the first answers");
    release.send(()).unwrap();
    next_stop("kept-b");
    release.send(()).unwrap();
    wait_for_compare_file_work(&mut rt);

    assert!(observe.try_recv().is_err(), "no kept, pending, finished or unrelated mission was stopped, nor any duplicate");
    assert_eq!(std::fs::read_to_string(workspace.join("notes.txt")).unwrap(), "from A\n");
    assert!(copies.iter().all(|copy| !copy.exists()), "copies disappear after the receipts");
    assert_eq!(cmp_store.get(&id).unwrap().unwrap().kept.unwrap().slot, CompareSlotId::A);
}

#[test]
fn job209_keep_awaits_only_the_other_columns_active_named_stops_and_holds_a_second_press() {
    keep_stop_witness("job209_keep_awaits_only_the_other_columns_active_named_stops_and_holds_a_second_press", false);
}

#[test]
fn job209_keep_still_brings_in_and_keeps_when_one_stop_is_refused() {
    keep_stop_witness("job209_keep_still_brings_in_and_keeps_when_one_stop_is_refused", true);
}


// Keep can accept a refused Stop, but cannot touch copies after a lost live-list
// answer. App.tsx:5190–5196 queries the other columns' actual live runs.
#[test]
fn job211_keep_does_not_touch_the_copies_when_the_live_list_is_unknown() {
    const CHILD: &str = "LOCUST_KEEP_UNKNOWN_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name=format!("{}::job211_keep_does_not_touch_the_copies_when_the_live_list_is_unknown",module_path!());
        let out=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact",name.split_once("::").unwrap().1,"--nocapture","--test-threads=1"])
            .env(CHILD,"1").output().unwrap();
        let stdout=String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && stdout.contains("1 passed"),"{stdout}\n{}",String::from_utf8_lossy(&out.stderr));
        return;
    }
    use locust_core::compare::{CompareSlotId,CompareStore};
    let (dirs,store,mut rt,id)=compare_two_changed_copies();
    let workspace=dirs.0.join("work");
    let copy_root=locust_core::compare_copies::compare_root(&store);
    let copies=[CompareSlotId::A,CompareSlotId::B].into_iter().map(|slot|
        locust_core::compare_copies::make_compare_copy(&workspace,&id,slot,&copy_root,None).unwrap()).collect::<Vec<_>>();
    let (seen,observe)=std::sync::mpsc::channel();
    let (_unused,released)=std::sync::mpsc::channel();
    let (read,reading)=std::sync::mpsc::channel();
    let (release,hold)=std::sync::mpsc::channel();
    locust_core::engine_api::install(std::sync::Arc::new(KeepStopEngine {
        seen,released:std::sync::Mutex::new(released),refuse:false,
        folder:workspace.clone(),copies:copies.clone(),store:store.clone(),compare_id:id.clone(),
        read_refuse:Some((read,std::sync::Mutex::new(hold))),
    })).unwrap();
    click(&mut rt,"compare-keep-a");
    assert_ne!(reading.recv_timeout(Duration::from_secs(30)).unwrap(),std::thread::current().id());
    assert!(rt.find("compare-keep-a").is_some());
    click(&mut rt,"compare-keep-a");
    assert!(reading.try_recv().is_err());
    assert_eq!(std::fs::read_to_string(workspace.join("notes.txt")).unwrap(),"before\n");
    release.send(()).unwrap();
    wait_for_compare_file_work(&mut rt);
    assert!(observe.try_recv().is_err(),"no Stop based on an unknown list");
    assert_eq!(std::fs::read_to_string(workspace.join("notes.txt")).unwrap(),"before\n");
    assert!(copies.iter().all(|copy| copy.is_dir()));
    assert!(CompareStore::from_store(&store).unwrap().get(&id).unwrap().unwrap().kept.is_none());
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|words| words.contains("The engine did not answer the live list."))));
}

// A browser holds the same comparison operation while the actual desktop
// Keep button is pressed. Keep must say why, and cannot touch either copy.
#[test]
fn job221_window_keep_cannot_pass_a_browser_held_operation(){
    let (dirs,store,mut rt,id)=compare_two_changed_copies();
    let cmp=locust_core::compare::CompareStore::from_store(&store).unwrap();
    let guard=locust_core::compare::begin_operation(&store,&id).unwrap();
    let workspace=dirs.0.join("work");
    let copies=locust_core::compare_copies::compare_root(&store);
    let before=std::fs::read(workspace.join("notes.txt")).unwrap();
    let a=copies.join(format!("{id}-a")).join("notes.txt");
    let before_copy=std::fs::read(&a).unwrap();
    click(&mut rt,"compare-keep-a");
    wait_for_compare_file_work(&mut rt);
    assert_eq!(rt.state.compare.problem.as_deref(),Some(locust_core::compare::OPERATION_BUSY));
    assert!(cmp.get(&id).unwrap().unwrap().kept.is_none());
    assert_eq!(std::fs::read(workspace.join("notes.txt")).unwrap(),before);
    assert_eq!(std::fs::read(a).unwrap(),before_copy);
    drop(guard);
    assert!(locust_core::compare::begin_operation(&store,&id).is_ok());
}

#[test]
fn job223_compare_unknown_reopen_button_does_not_send(){
    use locust_core::compare::{CompareRoute,CompareStore,CreateCompareInput,UNKNOWN_COMPARISON,ACKNOWLEDGED_UNKNOWN};
    let (_dirs,store,mut rt)=boxed_window();
    let compare=CompareStore::from_store(&store).unwrap().create(CreateCompareInput{
        teammate_id:None,prompt:"Compare".into(),routes:vec![CompareRoute::new("codex","a"),CompareRoute::new("claude","b")],
        changes:false,changes_in:None,blind:false,base:None,rerun_of:None
    }).unwrap();
    let id=compare.compare_id.clone();
    drop(locust_core::compare::begin_operation(&store,&id).unwrap());
    std::fs::create_dir_all(store.ledger_dir().unwrap()).unwrap();
    std::fs::write(store.root().join("compare-operations").join(format!("{id}.lock")),b"begin start-a compare_send_1_2\n").unwrap();
    assert!(matches!(locust_core::compare::begin_operation(&store,&id),Err(e) if e==UNKNOWN_COMPARISON));
    rt.update(|s,_|{
        crate::pages::show(s,crate::pages::Page::Compare);
        s.compare.active_id=Some(id.clone());s.compare.compares=vec![compare.clone()];s.compare.loaded=true;
        s.compare.problem=Some(UNKNOWN_COMPARISON.into());
    });
    click(&mut rt,"compare-reopen-unknown");
    pump(&mut rt,"unknown acknowledged",|s|s.compare.problem.as_deref()==Some(ACKNOWLEDGED_UNKNOWN));
    assert!(locust_core::compare::begin_operation(&store,&id).is_ok());
    assert!(std::fs::read_dir(store.ledger_dir().unwrap()).unwrap().next().is_none(),"acknowledgement never launches an agent");
    assert!(rt.find("compare-reopen-unknown").is_none());
}

// CompareView.tsx:506–509. A real comparison's known empty terminal judge
// says so; an absent ledger is not an empty answer, and a running one starts.
#[test]
fn job232_empty_finished_judge_has_its_quiet_sentence_not_before(){
    let (_dirs,store,mut s)=window_state();
    let cs=locust_core::compare::CompareStore::from_store(&store).unwrap();
    let c=cs.create(locust_core::compare::CreateCompareInput{
        teammate_id:Some("tm_codec".into()),prompt:"Fixture".into(),routes:(0..2).map(|i|locust_core::compare::CompareRoute::new("codex",&format!("fixture-{i}"))).collect(),
        changes:false,changes_in:None,blind:false,base:None,rerun_of:None
    }).unwrap();
    let c=cs.judge(&c.compare_id,locust_core::compare::CompareRoute::new("codex","fixture-judge"),"fixture-empty-judge",None,vec![]).unwrap();
    s.compare.active_id=Some(c.compare_id.clone());s.compare.compares=vec![c];
    let mut rt=Box::new(Runtime::new(s,|s,_|crate::compare_view::view(s,&Palette::new(true)),(1280.,900.),Env::new(true,1.)));
    rt.frame(0.);
    let quiet=|rt:&Runtime<State>|rt.elements().iter().any(|e|e.text.as_deref()==Some("No answer was recorded.")&&e.path.contains("compare-judge-view"));
    assert!(!quiet(&rt),"not yet read is not no answer");
    rt.update(|s,_|{s.compare.snapshots.insert("fixture-empty-judge".into(),ledger::Snapshot{running:true,..Default::default()});});rt.frame(0.05);
    assert!(!quiet(&rt));
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Starting the judge…")));
    rt.update(|s,_|{s.compare.snapshots.insert("fixture-empty-judge".into(),ledger::Snapshot::default());});rt.frame(0.05);
    assert!(quiet(&rt));
}

#[path="job241_c2_compare.rs"]
mod job241_c2_compare;

#[test]
fn an_unconfirmed_comparison_message_can_go_back_in_the_box(){
    let (_dirs,store,mut rt)=boxed_window();
    let _hooks=native::hooks::install(store.clone(),fake("m1-app-server.py","success"));
    click(&mut rt,"compare-mode-chip");
    click(&mut rt,"compare-mode-compare");
    let words="Compare these made-up designs.";
    job259_lose_comparison_receipt(&mut rt,words);
    click(&mut rt,"composer");
    rt.paste("A newer thought");settle(&mut rt);
    let restore=rt.elements().iter().find_map(|e|e.key.as_ref().filter(|k|k.starts_with("compare-held-restore-")).cloned()).unwrap();
    click(&mut rt,&restore);
    assert_eq!(rt.state.draft.text,format!("{words}\n\nA newer thought"),"above what is being written, which stays");
    assert_eq!(compare_view::held_launch_count(&rt.state),0);
    assert!(!compare_view::file_work_busy(&rt.state)&&rt.state.compare.active_id.is_none(),"nothing is sent by it");
}

/// What was typed goes back letter for letter, also when it opens the way Locust itself lists files for an agent.
#[test]
fn a_typed_comparison_message_never_turns_into_attached_files(){
    let (_dirs,store,mut rt)=boxed_window();
    let _hooks=native::hooks::install(store.clone(),fake("m1-app-server.py","success"));
    click(&mut rt,"compare-mode-chip");
    click(&mut rt,"compare-mode-compare");
    let words="Read this file in the workspace before you answer:\n- made-up/notes.md\n\nWhat does it say?";
    job259_lose_comparison_receipt(&mut rt,words);
    let restore=rt.elements().iter().find_map(|e|e.key.as_ref().filter(|k|k.starts_with("compare-held-restore-")).cloned()).unwrap();
    click(&mut rt,&restore);
    assert_eq!(rt.state.draft.text,words);
    assert!(rt.state.attached.is_empty());
}
