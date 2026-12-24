use super::*;
use rune::{Env, Key, Runtime};

fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (1280.0, 880.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(0.05);
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    settle(rt);
    let item = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key} in the Tune window"));
    let [x, y, w, h] = item.visible;
    assert!(w > 0.0 && h > 0.0, "{key} is clipped: {item:?}");
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn replace(rt: &mut Runtime<State>, key: &str, text: &str) {
    click(rt, key);
    rt.key(rune::KeyEvent { key: Key::Command('a'), mods: rune::Mods { cmd: true, ..Default::default() } });
    rt.paste(text);
    rt.frame(0.0);
}

fn card_words(rt: &Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| e.path.contains("/tune-modal/"))
        .filter_map(|e| e.text).collect::<Vec<_>>().join(" ")
}

// case: keeps the ask and all three instruction boxes editable with the teammate cap
#[test]
fn tune_keeps_the_ask_and_all_three_instruction_boxes_editable_with_the_cap() {
    let mut s = State::default();
    s.tune_card = Some(sample_card("opencode"));
    let mut rt = window(s);
    for (key, label) in [
        ("tune-ask", "Ask to run again"),
        ("tune-current-input", "Current instructions"),
        ("tune-work-input", "How it works instructions"),
        ("tune-know-input", "What it knows instructions"),
    ] {
        assert_eq!(
            rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap().label.as_deref(),
            Some(label)
        );
    }
    assert!(card_words(&rt).contains("The teammate’s own standing instructions. Empty is allowed."));
    replace(&mut rt, "tune-ask", "Explain the cause.");
    assert_eq!(build_tune_routes(rt.state.tune_card.as_ref().unwrap()).unwrap().0, "Explain the cause.");
    let long = "a".repeat(3998) + "🙂x";
    replace(&mut rt, "tune-current-input", &long);
    assert!(card_words(&rt).contains("4000 / 4000"));
    let baseline = "a".repeat(3998) + "🙂";
    let route_instructions = |rt: &Runtime<State>, index: usize| {
        build_tune_routes(rt.state.tune_card.as_ref().unwrap()).unwrap().1[index]
            .instructions.clone().unwrap()
    };
    assert_eq!(route_instructions(&rt, 0), baseline);
    // Draft fields are editable with the same cap, not just a submit-time refusal.
    for (key, index) in [("tune-work-input", 1), ("tune-know-input", 2)] {
        replace(&mut rt, key, &long);
        assert_eq!(route_instructions(&rt, index), baseline);
    }
    click(&mut rt, "tune-current-input");
    rt.key(rune::KeyEvent { key: Key::Command('a'), mods: rune::Mods { cmd: true, ..Default::default() } });
    rt.key(Key::Backspace.into());
    rt.frame(0.0);
    assert_eq!(route_instructions(&rt, 0), "");
    rt.paste("First line.");
    rt.key(Key::Enter.into());
    rt.paste("Second line.");
    rt.frame(0.0);
    assert_eq!(route_instructions(&rt, 0), "First line.\nSecond line.");
}

// case: starts one disclosed draft turn on /tune, while only the button starts the three trials
#[test]
fn tune_names_the_cost_of_all_three_trials_before_running_them() {
    let mut s = State::default();
    let mut card = sample_card("opencode");
    card.model = "opencode/example-free".into();
    card.drafting = true;
    s.tune_card = Some(card);
    let mut rt = window(s);
    let text = card_words(&rt);
    assert!(text.contains("Opening /tune starts one side turn on this model to draft the edits. The three comparison runs start only when you press Run all three."), "{text}");
    assert!(text.contains("Drafting the two edits…"), "{text}");
    assert!(
        text.contains("Three runs of Example Free — free. Each works in its own copy where Compare supports one; you choose what to keep."),
        "{text}"
    );
    // Pressing the marked control during the draft cannot start a comparison.
    click(&mut rt, "tune-run-all");
    rt.update(|s,_| wait_for_run_check_test(s));
    rt.frame(0.016);
    assert!(rt.state.tune_card.as_ref().unwrap().problem.is_none());
    assert!(rt.state.compare.active_id.is_none());
    rt.update(|s, _| {
        let c = s.tune_card.as_mut().unwrap();
        c.model = "opencode/example".into();
        c.drafting = false;
    });
    rt.frame(0.0);
    let text = card_words(&rt);
    assert!(
        text.contains("Three runs of Example — counts against your plan three times. Each works in its own copy where Compare supports one; you choose what to keep."),
        "{text}"
    );
    assert!(text.contains("Review and edit all three before running. Keeping Current is a valid outcome."));
    rt.update(|s, _| {
        // The exact free suffix is not enough on another runtime.
        let c = s.tune_card.as_mut().unwrap();
        c.runtime = "codex".into();
        c.model = "example-free".into();
    });
    rt.frame(0.0);
    assert!(card_words(&rt).contains("counts against your plan three times."));
}

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

// case: keeps the same model and account on three explicit candidates, including Current and empty instructions
#[test]
fn tune_runs_the_edited_current_on_the_same_route_and_keeping_it_does_not_save_it() {
    let dir = Temp(std::env::temp_dir().join(format!("locust-tune-trials-{}", locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(dir.0.join("electron/mission-ledger")).unwrap();
    let store = locust_core::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    store.save_json("teammates.json", &serde_json::json!({
        "schemaVersion": 1,
        "teammates": [{"teammateId": "tm_1", "name": "Codec", "role": "Code & Migrations",
            "instructions": "Be concise.", "route": {"runtime": "codex", "model": "same", "account": "account_one", "effort": "high", "mode": "ask"}}],
        "missionOwners": {}, "settings": {}
    })).unwrap();

    let work = dir.0.join("work");
    std::fs::create_dir(&work).unwrap();
    // A private file blocks creation of the three copies. Run reaches the ordinary comparison store but
    // each column must refuse before talking to an engine. Never install a process-wide test engine.
    let copy_root = locust_core::compare_copies::compare_root(&store);
    assert_eq!(copy_root, store.root().join("compare"), "use only this test's own copy directory");
    std::fs::write(&copy_root, "keep copies blocked in this fixture").unwrap();
    assert!(locust_core::compare_copies::copy_refusal(&work, None).is_none());

    let mut s = State::default();
    s.data = Some(store.clone());
    s.home.folder_path = Some(work.to_string_lossy().into_owned());
    let mut card = sample_card("codex");
    card.model = "same".into();
    card.account = Some("account_one".into());
    card.effort = Some("high".into());
    s.tune_card = Some(card);
    let mut rt = window(s);
    replace(&mut rt, "tune-current-input", "A comparison-only baseline.");
    assert!(rt.state.compare.active_id.is_none(), "editing a draft doesn't launch a trial");
    assert!(!store.root().join("compares.json").exists());
    click(&mut rt, "tune-run-all");
    rt.update(|s,_| wait_for_run_check_test(s));
    rt.frame(0.016);
    crate::compare_window_tests::wait_for_compare_file_work(&mut rt);

    let cmp_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
    let id = rt.state.compare.active_id.as_deref().expect("comparison opened").to_owned();
    let cmp = cmp_store.get(&id).unwrap().unwrap();
    assert!(cmp.blind && cmp.changes);
    let current = cmp.slots.iter().find(|slot| slot.route.label.as_deref() == Some("Same · Current")).unwrap();
    assert_eq!(current.route.instructions.as_deref(), Some("A comparison-only baseline."));
    assert_eq!(cmp.prompt, "Check this patch.");
    assert_eq!(cmp.slots.len(), 3);
    assert!(cmp.slots.iter().all(|candidate| {
        candidate.route.runtime == "codex" && candidate.route.model == "same"
            && candidate.route.effort.as_deref() == Some("high")
            && candidate.route.account.as_deref() == Some("account_one")
            && candidate.refused.is_some() && candidate.mission_ids.is_empty()
    }));
    assert!(current.route.skill.is_none());

    let slot = current.slot;
    // Let the kept result stand for a completed trial. This exercise tests Keep's real storage and
    // no-save behavior, not the provider or copying files into a destination that no longer exists.
    cmp_store.retry(&id, slot, "fixture_finished_current").unwrap();
    rt.update(|s, _| {
        s.home.folder_path = None;
        s.compare.snapshots.insert("fixture_finished_current".into(), ledger::Snapshot {
            tip: "fixture_finished_current".into(),
            items: vec![ledger::Item::Assistant { item_id: "reply".into(), text: "Done.".into(), r#final: true }],
            ..Default::default()
        });
        crate::compare_view::reload_compares(s);
        crate::compare_view::wait_for_compares(s);
    });
    settle(&mut rt);
    let key = format!("compare-keep-{}", slot.as_str());
    let (button, _) = rt.presented(&key).expect("the finished column has a Keep button");
    let (scroller, _) = rt.presented("compare-scroll").expect("the comparison's scroller");
    if button[1] + button[3] > scroller[1] + scroller[3] {
        rt.update(|_, tx| tx.scroll_to_instant("compare-scroll", 0.0, button[1] - scroller[1]));
    }
    click(&mut rt, &key);
    crate::compare_window_tests::wait_for_compare_file_work(&mut rt);
    let kept = cmp_store.get(&id).unwrap().unwrap();
    assert_eq!(kept.kept.as_ref().map(|k| k.slot), Some(slot), "Keep should settle the chosen column: {:?}", rt.state.compare.problem);
    assert_eq!(read_teammate_saved(&store, "tm_1").unwrap().1, "Be concise.");
    assert!(rt.find("compare-kept-tune").is_some(), "the kept tune is drawn");
    assert_eq!(rt.find("tune-use-instructions"), None, "keeping Current never offers to write it back");
}

// a-tune-can-give-a-claude-teammate-a-skill.test.ts:84–98.
// case: take "knows" as a skill beside Current, and nothing but a skill there
#[test]
fn a_tune_draft_receipt_keeps_the_whole_skill_beside_current_or_falls_back_without_an_edit() {
    use serde_json::json;
    const CURRENT: &str = "Be concise.";
    let skill = json!({"name":"check-the-cause","description":"Use when explaining why something failed: name the evidence before the cause.","body":"- Quote the line that shows the failure.\n- Say which assumption the cause rests on."});
    let how = json!({"instructions":"Be concise. Check your work before you finish.","why":"The answer stopped before checking."});
    let knows = json!({"skill":skill,"why":"The answer named a cause with no evidence."});
    let valid = json!({"how":how,"knows":knows});
    let receive = |raw: String, enabled: bool| {
        let dir = Temp(std::env::temp_dir().join(format!("locust-tune-receipt-{}", locust_core::invariants::unique_nanos())));
        std::fs::create_dir_all(dir.0.join("electron/mission-ledger")).unwrap();
        let store = locust_core::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
        let draft = "m_tune_draft";
        let ledger = store.ledger_dir().unwrap();
        std::fs::create_dir_all(&ledger).unwrap();
        let rows = [
            json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":draft,"runtime":"claude","model":"claude-haiku-5-5","prompt":"Draft","createdAt":"2026-10-21T12:00:00Z"}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-10-21T12:00:01Z","type":"message.delta","payload":{"itemId":"draft","text":raw,"operation":"replace","final":true}}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-10-21T12:00:02Z","type":"run.completed","payload":{}}}),
        ];
        std::fs::write(ledger.join(format!("{draft}.jsonl")), rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
        let mut state = State::default();
        let mut card = sample_card(if enabled { "claude" } else { "gemini" });
        card.draft_mission_id = Some(draft.into());
        card.drafting = true;
        card.takes_skills = enabled;
        card.current_instructions.replace_text(CURRENT);
        state.data = Some(store);
        state.tune_card = Some(card);
        assert!(poll_draft_answer(&mut state), "the real tune receipt is consumed");
        state.tune_card.take().unwrap()
    };
    for raw in [valid.to_string(), format!("Here are the drafts: {valid}"), format!("<think>{{not JSON}}</think>Here are the drafts:\n```json\n{valid}\n```")] {
        let card = receive(raw, true);
        assert!(card.know_skill_mode, "the addressed draft must keep the skill");
        assert_eq!(card.know_inst.text, CURRENT);
        assert_eq!(card.work_inst.text, how["instructions"].as_str().unwrap());
        assert_eq!(card.work_why, how["why"].as_str().unwrap());
        assert_eq!(card.know_why, knows["why"].as_str().unwrap());
        for (field, key) in [(&card.skill_name, "name"), (&card.skill_desc, "description"), (&card.skill_body, "body")] {
            assert_eq!(field.text, skill[key].as_str().unwrap());
        }
        assert_eq!(card.draft_note, None);
    }
    let mut wrong = valid.clone();
    wrong["knows"]["skill"]["name"] = json!("Bad Name");
    for (raw, enabled) in [(valid.to_string(), false), (wrong.to_string(), true), (json!({"how":knows,"knows":knows}).to_string(), true)] {
        let card = receive(raw, enabled);
        assert!(!card.know_skill_mode);
        assert_eq!(card.know_inst.text, CURRENT);
        assert_eq!(card.work_inst.text, CURRENT);
        const FALLBACK: &str = "The drafts could not be written. These are copies of Current; you can write your own.";
        assert_eq!(card.draft_note.as_deref(), Some(FALLBACK));
        assert_eq!(card.work_why, FALLBACK);
        assert_eq!(card.know_why, FALLBACK);
    }
    let unchanged = receive(json!({"how":how,"knows":{"instructions":CURRENT,"why":"Nothing to add."}}).to_string(), true);
    assert!(!unchanged.know_skill_mode);
    assert_eq!(unchanged.know_inst.text, CURRENT);
    assert_eq!(unchanged.know_why, "Nothing to add.");
}

// apps/desktop/src/renderer/src/tuning-never-applies-instructions-by-itself.test.tsx:25
// case: explains why tuning needs a finished teammate conversation and a model
#[test]
fn tune_admission_reaches_only_a_finished_teammate_turn_with_a_model() {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    open_from_composer(&mut s);
    assert_eq!(s.composer_note.as_deref(), Some("Open a teammate’s conversation to tune its instructions. Nothing was started."));
    assert!(s.tune_card.is_none());

    s.teammates.push(Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Code & Migrations".into(),
        runtime: Some("codex".into()), model: None, account: None, busy: false, runs_in: "local".into(), folder: None });
    s.selected = 0;
    s.conversations.insert("tm_wren".into(), Conversation::default());
    open_from_composer(&mut s);
    assert_eq!(s.composer_note.as_deref(), Some("Finish a turn in this teammate’s conversation first. Nothing was started."));

    s.conversations.get_mut("tm_wren").unwrap().conversation_id = Some("m_1".into());
    s.status_tone = StatusTone::Amber;
    open_from_composer(&mut s);
    assert_eq!(s.composer_note.as_deref(), Some("Finish a turn in this teammate’s conversation first. Nothing was started."));
    s.status_tone = StatusTone::Green;
    open_from_composer(&mut s);
    assert_eq!(s.composer_note.as_deref(), Some("Choose this teammate’s model in Edit teammate first. Nothing was started."));
    assert!(s.tune_card.is_none());

    s.teammates[0].model = Some("gpt-6".into());
    open_from_composer(&mut s);
    assert_eq!(s.composer_note.as_deref(), Some("Native data folder could not be read."), "the valid route reaches the real store boundary");
}

fn tuning_receipt(raw: &str, current: &str) -> (Temp, State) {
    use serde_json::json;
    let dir = Temp(std::env::temp_dir().join(format!("tune-parity-{}", locust_core::invariants::unique_nanos())));
    let store = locust_core::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    let ledger = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger).unwrap();
    let draft = "m_tune_parity_draft";
    let rows = [
        json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":draft,"runtime":"claude","model":"haiku","prompt":"Draft","createdAt":"2026-10-21T12:00:00Z"}}),
        json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-10-21T12:00:01Z","type":"message.delta","payload":{"itemId":"draft","text":raw,"operation":"replace","final":true}}}),
        json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-10-21T12:00:02Z","type":"run.completed","payload":{}}}),
    ];
    std::fs::write(ledger.join(format!("{draft}.jsonl")), rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    let mut state = State::default();
    let mut card = sample_card("claude");
    card.current_instructions.replace_text(current);
    card.draft_mission_id = Some(draft.into());
    card.drafting = true;
    state.data = Some(store);
    state.tune_card = Some(card);
    (dir, state)
}

fn poll_draft_answer(s: &mut State) -> bool {
    let changed = poll(s);
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while s.tune_ledger.job.is_pending() {
        assert!(std::time::Instant::now() < deadline, "tune ledger read did not end");
        std::thread::yield_now();
    }
    if let Some(answer) = s.tune_ledger.job.take() { return land_draft(s, answer) || changed; }
    changed
}

const DRAFTS: &str = r#"{"how":{"instructions":"Check your work.","why":"The previous answer stopped before checking its result."},"knows":{"instructions":"Name the assumptions behind each conclusion.","why":"The previous answer treated an assumption as a fact."}}"#;

// apps/desktop/src/renderer/src/tuning-never-applies-instructions-by-itself.test.tsx:54
// case: does not lose a completed draft when the person edits the ask at the same moment
#[test]
fn an_ask_edit_preserves_the_completed_drafts_on_the_mounted_tune_card() {
    let (_dir, s) = tuning_receipt(DRAFTS, "Be concise.");
    let mut rt = window(s);
    replace(&mut rt, "tune-ask", "A revised ask.");
    rt.update(|s, _| assert!(poll_draft_answer(s)));
    settle(&mut rt);
    let card = rt.state.tune_card.as_ref().unwrap();
    assert_eq!(card.ask.text, "A revised ask.", "the draft receipt never replaces the person’s ask");
    assert_eq!(card.work_inst.text, "Check your work.");
    assert_eq!(card.work_why, "The previous answer stopped before checking its result.");
    assert_eq!(card.know_inst.text, "Name the assumptions behind each conclusion.");
    assert_eq!(card.know_why, "The previous answer treated an assumption as a fact.");
    assert!(!card.drafting);
}

// App.tsx:4936–4944 supplies the completed draft later. The mounted
// user can edit Ask while the worker holds its receipt; unknown is not done.
#[test]
fn job217_tune_ledger_worker_keeps_the_editable_draft_until_a_known_end() {
    use std::sync::{Arc, Mutex, mpsc};
    let (_dir, s) = tuning_receipt(DRAFTS, "Be concise.");
    let path = s.data.as_ref().unwrap().root().join("mission-ledger/m_tune_parity_draft.jsonl");
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let mut rt = Box::new(window(s));
    let (entered, started) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = Mutex::new(held);
    let caller = std::thread::current().id();
    rt.state.tune_ledger.gate = Some(Arc::new(move || {
        assert_ne!(caller, std::thread::current().id());
        entered.send(()).unwrap();
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    rt.update(|s, _| { poll(s); });
    started.recv_timeout(Duration::from_secs(30)).unwrap();
    replace(&mut rt, "tune-ask", "A revised ask.");
    assert!(rt.state.tune_card.as_ref().unwrap().drafting);
    release.send(()).unwrap();
    rt.state.tune_ledger.gate = None;
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while rt.state.tune_ledger.job.is_pending() {
        assert!(std::time::Instant::now() < deadline, "unknown tune read did not end");
        std::thread::yield_now();
    }
    rt.update(|s, _| {
        if let Some(answer) = s.tune_ledger.job.take() { land_draft(s, answer); }
    });
    assert!(rt.state.tune_card.as_ref().unwrap().drafting, "unknown cannot settle Tune");
    std::fs::write(path, bytes).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while rt.state.tune_card.as_ref().unwrap().drafting {
        assert!(std::time::Instant::now() < deadline, "known tune end did not land");
        rt.update(|s, _| { poll(s); });
        std::thread::yield_now();
    }
    settle(&mut rt);
    let card = rt.state.tune_card.as_ref().unwrap();
    assert_eq!(card.ask.text, "A revised ask.");
    assert_eq!(card.work_inst.text, "Check your work.");
}

// apps/desktop/src/renderer/src/tuning-never-applies-instructions-by-itself.test.tsx:70
// case: bounds JSON drafts and leaves copies of Current on missing, malformed or untrusted shapes
#[test]
fn the_real_tune_receipt_rejects_untrusted_drafts_as_copies_of_current() {
    use serde_json::json;
    let good: serde_json::Value = serde_json::from_str(DRAFTS).unwrap();
    let current = "Be concise.";
    for raw in [DRAFTS.to_owned(), format!("```json\n{DRAFTS}\n```")] {
        let (_dir, mut s) = tuning_receipt(&raw, current);
        assert!(poll_draft_answer(&mut s));
        let card = s.tune_card.unwrap();
        assert_eq!(card.work_inst.text, "Check your work.");
        assert_eq!(card.know_inst.text, "Name the assumptions behind each conclusion.");
        assert!(card.draft_note.is_none());
    }
    for raw in ["".into(), "not JSON".into(), "null".into(), "[]".into(), r#"{"how":{}}"#.into(),
        json!({"how":good["how"],"knows":{"instructions":4,"why":"Wrong type."}}).to_string(),
        json!({"how":{"instructions":"x".repeat(4001),"why":"Long."},"knows":good["knows"]}).to_string(),
        json!({"how":{"instructions":"a\0b","why":"Null."},"knows":good["knows"]}).to_string(), "x".repeat(32_001),
    ] {
        let (_dir, mut s) = tuning_receipt(&raw, current);
        assert!(poll_draft_answer(&mut s));
        let card = s.tune_card.unwrap();
        assert_eq!(card.work_inst.text, current);
        assert_eq!(card.know_inst.text, current);
        assert_eq!((card.work_why.as_str(), card.know_why.as_str()), (TUNE_FALLBACK, TUNE_FALLBACK));
        assert_eq!(card.draft_note.as_deref(), Some(TUNE_FALLBACK));
    }
    let initial = current_drafts("");
    let (_dir, mut s) = tuning_receipt(&json!({
        "how":{"instructions":"","why":TUNE_FALLBACK}, "knows":{"instructions":"","why":TUNE_FALLBACK}
    }).to_string(), "");
    assert!(poll_draft_answer(&mut s));
    let card = s.tune_card.unwrap();
    assert_eq!((&card.work_inst.text, &card.know_inst.text), (&initial.work.instructions, &initial.know.instructions));
    assert_eq!((card.work_why.as_str(), card.know_why.as_str()), (TUNE_FALLBACK, TUNE_FALLBACK));
    assert!(card.draft_note.is_none(), "valid empty instructions are not a malformed draft");
}

fn skill_card(runtime: &str) -> TuneCardState {
    let mut card = sample_card(runtime);
    card.know_skill_mode = true;
    card.know_inst.replace_text("Be concise.");
    card.know_why = "The answer named a cause with no evidence.".into();
    card.skill_name.replace_text("check-the-cause");
    card.skill_desc.replace_text("Use when explaining why something failed: name the evidence before the cause.");
    card.skill_body.replace_text("- Quote the line that shows the failure.");
    card
}

fn rendered_tune_field(rt: &Runtime<State>, key: &str, label: &str) {
    let el = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing tune field {key}"));
    assert_eq!(el.label.as_deref(), Some(label));
}

// apps/desktop/src/renderer/src/a-tune-can-give-a-claude-teammate-a-skill.test.tsx:66
// case: shows What it knows as a skill beside Current’s instructions: its name, when to use it, and what it says
#[test]
fn the_skill_card_draws_the_three_skill_fields_beside_the_two_instruction_fields() {
    let mut s = State::default();
    s.tune_card = Some(skill_card("claude"));
    let mut rt = window(s);
    settle(&mut rt);
    for (key, label) in [("tune-current-input", "Current instructions"), ("tune-work-input", "How it works instructions"),
        ("tune-know-box", "What it knows skill"), ("tune-skill-name", "What it knows skill name"),
        ("tune-skill-desc", "What it knows skill: when to use it"), ("tune-skill-body", "What it knows skill: what it says")] {
        rendered_tune_field(&rt, key, label);
    }
    assert!(rt.find("tune-know-input").is_none());
    let words = card_words(&rt);
    assert!(words.contains("A skill beside Current’s instructions: Claude Code loads it only when the work matches when to use it."));
    assert!(rt.find("tune-skill-incomplete").is_none());
    let card = rt.state.tune_card.as_ref().unwrap();
    assert_eq!(card.skill_name.text, "check-the-cause");
    assert_eq!(card.skill_body.text, "- Quote the line that shows the failure.");
}

// apps/desktop/src/renderer/src/a-tune-can-give-a-claude-teammate-a-skill.test.tsx:89
// case: stays instructions for a teammate whose draft brought no skill, with a switch to write one
#[test]
fn a_plain_tune_offers_write_skill_only_to_runtimes_that_take_it() {
    for (runtime, takes) in [("claude", true), ("opencode", true), ("gemini", false)] {
        let mut s = State::default();
        s.tune_card = Some(sample_card(runtime));
        let mut rt = window(s);
        settle(&mut rt);
        rendered_tune_field(&rt, "tune-know-input", "What it knows instructions");
        assert!(rt.find("tune-skill-name").is_none());
        if takes {
            rendered_tune_field(&rt, "tune-skill-toggle", "Write a skill instead");
        } else {
            assert!(rt.find("tune-skill-toggle").is_none());
        }
    }
}

// apps/desktop/src/renderer/src/a-tune-can-give-a-claude-teammate-a-skill.test.tsx:99
// case: switches either way round, setting a skill aside rather than losing it
#[test]
fn both_skill_toggle_presses_preserve_the_skill_and_the_separate_instruction_edit() {
    let mut s = State::default();
    s.tune_card = Some(skill_card("claude"));
    let press_toggle = |rt: &mut Runtime<State>| {
        // In skill mode this button follows the three fields and can start below the viewport.
        rt.update(|_, tx| tx.scroll_into_view_in("tune-body", "tune-skill-toggle"));
        click(rt, "tune-skill-toggle");
    };
    let mut rt = window(s);
    press_toggle(&mut rt);
    let plain = rt.state.tune_card.as_ref().unwrap();
    assert!(!plain.know_skill_mode);
    assert_eq!(plain.know_inst.text, "Be concise.");
    assert_eq!(plain.know_why, "The answer named a cause with no evidence.");
    let original = plain.skill_aside.clone().expect("skill set aside by the actual button");
    assert_eq!((&*original.name, &*original.description, &*original.body),
        ("check-the-cause", "Use when explaining why something failed: name the evidence before the cause.", "- Quote the line that shows the failure."));
    press_toggle(&mut rt);
    let again = rt.state.tune_card.as_ref().unwrap();
    assert!(again.know_skill_mode);
    assert!(again.skill_aside.is_none());
    assert_eq!((&again.skill_name.text, &again.skill_desc.text, &again.skill_body.text), (&original.name, &original.description, &original.body));

    rt.update(|s, _| s.tune_card = Some(sample_card("claude")));
    press_toggle(&mut rt);
    let fresh = rt.state.tune_card.as_ref().unwrap();
    assert!(fresh.know_skill_mode);
    assert!(fresh.skill_name.text.is_empty() && fresh.skill_desc.text.is_empty() && fresh.skill_body.text.is_empty());
    assert!(!rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some("tune-run-all")).unwrap().focusable);
}

// Electron TuneTeammate.tsx:107–116 leaves Current editable while alternatives are
// drafting; App.tsx:4953–4956 builds the fallback drafts from that live Current.
#[test]
fn current_edited_while_drafting_survives_into_the_fallback_trials() {
    let (_dir, s) = tuning_receipt("not a draft", "Original standing instructions.");
    let mut rt = window(s);
    let edited = "Use the edited baseline, not the saved one.";
    replace(&mut rt, "tune-current-input", edited);
    let card = rt.state.tune_card.as_ref().unwrap();
    assert!(card.drafting, "editing Current does not prematurely settle the draft");
    assert_eq!(card.current_instructions.text, edited);

    rt.update(|s, _| assert!(poll_draft_answer(s), "the mounted card receives the malformed draft"));
    settle(&mut rt);
    let card = rt.state.tune_card.as_ref().unwrap();
    assert!(!card.drafting);
    assert_eq!(card.current_instructions.text, edited);
    assert_eq!(card.work_inst.text, edited, "How falls back to the edited Current");
    assert_eq!(card.know_inst.text, edited, "Knows falls back to the edited Current");
    let (_, routes) = build_tune_routes(card).unwrap();
    assert_eq!(routes.len(), 3);
    assert!(routes.iter().all(|route| route.instructions.as_deref() == Some(edited)));
}

// Electron TuneTeammate.tsx:125–129: the exact model cost comes after all three
// setups and before any trial warning or error, in secondary ink (shell.css:25059).
#[test]
fn the_three_run_cost_is_between_the_setups_and_the_error() {
    const COMPONENT: &str = include_str!("../../../desktop/src/renderer/src/components/TuneTeammate.tsx");
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let cost = COMPONENT.lines().find_map(|line| {
        line.trim().strip_prefix(r#"<p className="lc-tune__cost">"#)
            .and_then(|line| line.strip_suffix("</p>"))
    }).expect("Electron's run cost is a paragraph");
    let (lead, cost) = cost.split_once("{card.model}").unwrap();
    let (branches, tail) = cost.split_once('}').unwrap();
    let mut branches = branches.split('\'');
    assert_eq!(branches.next(), Some("{card.free ? "));
    let free = branches.next().unwrap();
    branches.next();
    let paid = branches.next().unwrap();
    let ink_token = CSS.split_once(".lc-tune__cost {").unwrap().1.split_once('}').unwrap().0
        .split_once("color: var(--lc-").unwrap().1.split_once(')').unwrap().0;
    let look = crate::look::controls::Look::new(true);

    for (model, display, cost) in [
        ("opencode/example-free", "Example Free", free),
        ("opencode/example", "Example", paid),
    ] {
        let mut s = State::default();
        let mut card = sample_card("opencode");
        card.model = model.into();
        card.problem = Some("A failure after the cost.".into());
        s.tune_card = Some(card);
        let mut rt = window(s);
        settle(&mut rt);
        let elements = rt.elements();
        let warning = format!("{lead}{display}{cost}{tail}");
        let warning = elements.iter().find(|e| !e.exiting && e.path.contains("/tune-body/")
            && e.text.as_deref() == Some(warning.as_str()))
            .unwrap_or_else(|| panic!("missing the exact cost from Electron: {warning}"));
        let columns = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("tune-columns")).unwrap();
        let problem = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("tune-problem")).unwrap();
        assert!(warning.rect[1] >= columns.rect[1] + columns.rect[3], "cost belongs below all the setups");
        assert!(problem.rect[1] >= warning.rect[1] + warning.rect[3], "cost belongs above the error");
        assert_eq!(warning.text_color, Some(look.c(ink_token)));
    }
}
