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

    let cmp_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
    let id = rt.state.compare.active_id.as_deref().expect("comparison opened").to_owned();
    let cmp = cmp_store.get(&id).unwrap().unwrap();
    assert!(cmp.blind && cmp.changes);
    let current = cmp.slots.iter().find(|slot| slot.route.label.as_deref() == Some("Current")).unwrap();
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
    });
    settle(&mut rt);
    let key = format!("compare-keep-{}", slot.as_str());
    let (button, _) = rt.presented(&key).expect("the finished column has a Keep button");
    let (scroller, _) = rt.presented("compare-scroll").expect("the comparison's scroller");
    if button[1] + button[3] > scroller[1] + scroller[3] {
        rt.update(|_, tx| tx.scroll_to_instant("compare-scroll", 0.0, button[1] - scroller[1]));
    }
    click(&mut rt, &key);
    let kept = cmp_store.get(&id).unwrap().unwrap();
    assert_eq!(kept.kept.as_ref().map(|k| k.slot), Some(slot), "Keep should settle the chosen column: {:?}", rt.state.compare.problem);
    assert_eq!(read_teammate_saved(&store, "tm_1").unwrap().1, "Be concise.");
    assert!(rt.find("compare-kept-tune").is_some(), "the kept tune is drawn");
    assert_eq!(rt.find("tune-use-instructions"), None, "keeping Current never offers to write it back");
}
