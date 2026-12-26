//! Whole task walks on actual controls and local fake runtime.
use super::*;

// Like the existing first-hour and file-attachment walks: any process-wide
// browser/account/engine stand-in installed by an unrelated test must not
// cross a synthetic user's task. The child runs this exact mounted walk.
fn in_child(name: &str) -> bool {
    const CHILD: &str = "LOCUST_TEST_JOB242_B1_CHILD";
    if std::env::var(CHILD).as_deref() == Ok(name) { return false; }
    let exact = format!("{}::{name}", module_path!());
    let exact = exact.split_once("::").map_or(exact.as_str(), |(_, rest)| rest);
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", exact, "--nocapture"])
        .env(CHILD, name).output().unwrap();
    assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
        "{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    true
}

#[inline(never)]
fn fixture(mode: &str, scenario: &str) -> (Dirs, Store, native::hooks::Guard, Box<Runtime<State>>) {
    let root = std::env::temp_dir().join(format!("locust-walk-b1-{}-{}",
        std::process::id(), TEMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    std::fs::create_dir_all(root.join("work")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    store.save_json("teammates.json", &json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_codec","name":"Codec"}],"missionOwners":{},"settings":{}})).unwrap();
    native::set_open_folder(&store, &root.join("work")).unwrap();
    let hook = native::hooks::install(store.clone(), fake("m1-app-server.py", scenario));
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.data = Some(store.clone());
    s.browser.initialized = true;
    s.layout_pref = "wide".into();
    s.home.folder_path = Some(root.join("work").to_string_lossy().into_owned());
    apply_team(&mut s, vec![teammate(&root, mode)]);
    let mut rt = Box::new(Runtime::new(s, view, (1215.0, 1300.0), Env::new(true, 1.0)));
    rt.on_key = Some(crate::on_key);
    rt.set_tab_visits_controls(true);
    settle(&mut rt);
    (Dirs(root), store, hook, rt)
}

fn seen(rt: &Runtime<State>, words: &str) {
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|v| v.contains(words))), "not drawn: {words}");
}
fn focused(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.focused && e.key.as_deref() == Some(key))
}
fn key(rt: &mut Runtime<State>, k: Key) {
    rt.key(k.into());
    rt.frame(0.016);
}
fn tab_to(rt: &mut Runtime<State>, name: &str) {
    for _ in 0..140 {
        if focused(rt, name) { return; }
        key(rt, Key::Tab);
    }
    panic!("Tab never reached {name}; last {:?}", rt.elements().iter().find(|e| e.focused && !e.exiting).map(|e| e.path.clone()));
}
fn activate(rt: &mut Runtime<State>, name: &str, keyboard: bool) {
    if keyboard {
        tab_to(rt, name);
        assert!(focused(rt, name), "the real control holds the keys");
        key(rt, Key::Text(" ".into()));
        settle(rt);
    } else {
        click(rt, name);
    }
}
fn enter_message(rt: &mut Runtime<State>, text: &str, keyboard: bool) {
    if keyboard { tab_to(rt, "composer"); } else { click(rt, "composer"); }
    assert!(focused(rt, "composer"));
    rt.paste(text);
    rt.frame(0.016);
    assert_eq!(rt.state.draft.text, text);
    key(rt, Key::Enter);
}
fn receipt(store: &Store, mission: &str) -> Vec<Value> {
    std::fs::read_to_string(store.ledger_dir().unwrap().join(format!("{mission}.jsonl"))).unwrap()
        .lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}
fn idle(s: &State, turns: usize) -> bool {
    s.flight.is_none() && s.ledger.as_ref().is_some_and(|p| !p.loading && !p.snapshot.running
        && p.snapshot.turn_metas.len() == turns)
}
fn has_answer(s: &State, text: &str) -> bool {
    s.ledger.as_ref().is_some_and(|p| p.items.iter().any(|i| matches!(i, ledger::Item::Assistant { text: t, .. } if t == text)))
}


// Thread.tsx: editing an earlier user message and opening both branches.
// Unlike the prior witness, replace the actual words, then prove the fake
// receives precisely those edited words and the old ledger never changes.
fn edit_and_resend(keyboard: bool) {
    let (_dirs, store, hook, mut rt) = fixture("ask", "success");
    enter_message(&mut rt, "Synthetic prompt", keyboard);
    pump(&mut rt, "first answer", |s| idle(s, 1));
    let hook = scenario(&store, hook, "resume");
    enter_message(&mut rt, "Synthetic follow-up", keyboard);
    pump(&mut rt, "second answer", |s| idle(s, 2));
    let ids: Vec<_> = rt.state.ledger.as_ref().unwrap().snapshot.turn_metas.iter().map(|m| m.mission_id.clone()).collect();
    let old = ids[1].clone();
    let old_path = store.ledger_dir().unwrap().join(format!("{old}.jsonl"));
    let original = std::fs::read(&old_path).unwrap();
    activate(&mut rt, &format!("edit-message-{old}"), keyboard);
    pump(&mut rt, "edit offer", |s| !s.edit.offer_job.is_pending());
    settle(&mut rt);
    seen(&rt, "Editing an earlier message");
    seen(&rt, "Files stay as they are.");
    assert_eq!(rt.state.draft.text, "Synthetic follow-up");
    if keyboard { tab_to(&mut rt, "composer"); } else { click(&mut rt, "composer"); }
    assert!(focused(&rt, "composer"));
    key(&mut rt, Key::Command('a'));
    rt.paste("Synthetic edited follow-up");
    rt.frame(0.016);
    assert_eq!(rt.state.draft.text, "Synthetic edited follow-up");
    let _hook = scenario(&store, hook, "rewind-edited");
    if keyboard { key(&mut rt, Key::Enter); } else { activate(&mut rt, "send", false); }
    pump(&mut rt, "amended answer", |s| idle(s, 2) && s.ledger.as_ref().unwrap().snapshot.tip != old);
    let new = rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
    assert_eq!(std::fs::read(&old_path).unwrap(), original);
    let meta = first_records(&store).into_iter().find(|r| r["metadata"]["missionId"] == json!(new)).unwrap()["metadata"].clone();
    assert_eq!(meta["continuesFrom"]["missionId"], json!(ids[0]));
    assert_eq!(meta["continuesFrom"]["edited"], json!(true));
    assert_eq!(meta["prompt"], json!("Synthetic edited follow-up"));
    settle(&mut rt);
    seen(&rt, "Started again from an edited message.");
    seen(&rt, "Synthetic edited follow-up");
    assert!(rt.state.draft.text.is_empty());
    pump(&mut rt, "version offer", |s| s.edit.versions.get(&new).is_some_and(|v| v.before.as_deref()==Some(old.as_str())));
    activate(&mut rt, &format!("version-before-{new}"), keyboard);
    pump(&mut rt, "original version", |s| idle(s, 2) && s.ledger.as_ref().unwrap().snapshot.tip == old);
    settle(&mut rt);
    seen(&rt, "Synthetic follow-up");
    assert_eq!(std::fs::read(&old_path).unwrap(), original);
}
#[test]
fn job242_b1_edit_resend_pointer() { if !in_child("job242_b1_edit_resend_pointer") { edit_and_resend(false); } }
#[test]
fn job242_b1_edit_resend_keyboard() { if !in_child("job242_b1_edit_resend_keyboard") { edit_and_resend(true); } }

// SaveRecordDialog and App's Save the record command. Open from the real
// conversation, not directly from an artificially opened export dialog.
fn export_and_read(keyboard: bool) {
    let (dirs, store, _hook, mut rt) = fixture("ask", "success");
    enter_message(&mut rt, "Synthetic prompt", keyboard);
    pump(&mut rt, "answer", |s| idle(s, 1));
    let id = rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
    let path = store.ledger_dir().unwrap().join(format!("{id}.jsonl"));
    let before = std::fs::read(&path).unwrap();
    if keyboard {
        key(&mut rt, Key::Command('k'));
        settle(&mut rt);
        assert!(focused(&rt, "palette-query"));
        rt.paste("Save the record");
        rt.frame(0.016);
        // This is the visible command in the real palette.
        activate(&mut rt, "palette-save-record", true);
    } else {
        activate(&mut rt, &format!("org-menu-open-{id}"), false);
        activate(&mut rt, &format!("org-save-record-{id}"), false);
    }
    settle(&mut rt);
    seen(&rt, "This file contains the conversation. Read it before you send it.");
    assert!(rt.state.save_record.open);
    activate(&mut rt, "save-record-submit", keyboard);
    crate::save_record::save_record_persistence_tests::until(&mut rt, |rt| rt.file_dialog().is_some());
    let (kind, options) = rt.file_dialog().unwrap();
    assert_eq!(kind, rune::FileDialogKind::Save);
    assert_eq!(options.title, "Save the record");
    let target = dirs.0.join("export.md");
    assert!(!target.exists());
    rt.resolve_file_dialog(Some(target.clone())).unwrap();
    crate::save_record::save_record_persistence_tests::until(&mut rt, |rt| !rt.state.save_record.busy);
    settle(&mut rt);
    seen(&rt, "Saved to ");
    let written = std::fs::read_to_string(&target).unwrap();
    assert!(written.contains("Synthetic prompt") && written.contains("Hello world"), "{written}");
    assert!(!target.with_extension("json").exists());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(first_records(&store).len(), 1);
}
#[test]
fn job242_b1_export_pointer() { if !in_child("job242_b1_export_pointer") { export_and_read(false); } }
#[test]
fn job242_b1_export_keyboard() { if !in_child("job242_b1_export_keyboard") { export_and_read(true); } }
