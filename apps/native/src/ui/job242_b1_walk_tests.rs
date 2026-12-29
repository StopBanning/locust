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
    let root = std::env::temp_dir().join(format!("locust-walk-b1-{}-{}",
        std::process::id(), TEMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    // Both sources of the app's local profile must refer to this fixture:
    // native::store uses the hook, native::load_looks uses Store::local.
    // Set the child's environment before it starts, never mutate the harness.
    let _cleanup = Dirs(root.clone());
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", exact, "--nocapture"])
        .env(CHILD, name)
        .env("LOCUST_TEST_JOB242_B1_PROFILE", &root)
        .env("LOCUST_NATIVE_DATA", root.join("native"))
        .env("LOCUST_ELECTRON_DATA", root.join("electron"))
        .output().unwrap();
    assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
        "{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    true
}

#[inline(never)]
fn fixture(mode: &str, scenario: &str) -> (Dirs, Store, native::hooks::Guard, Box<Runtime<State>>) {
    let root = PathBuf::from(std::env::var_os("LOCUST_TEST_JOB242_B1_PROFILE").expect("isolated child profile"));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    std::fs::create_dir_all(root.join("work")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    store.save_json("teammates.json", &json!({"schemaVersion":1,"teammates":[{
        "teammateId":"tm_codec","name":"Codec","hue":"lime","role":"Code & Migrations",
        "createdAt":"2026-01-02T00:00:00.000Z",
        "route":{"runtime":"codex","model":"synthetic-model","mode":mode},
        "folder":root.join("work").to_string_lossy(),
        "avatar":{"bot":{"shape":"circle","face":"eyes","screen":false}}
    }],"missionOwners":{},"settings":{}})).unwrap();
    native::set_open_folder(&store, &root.join("work")).unwrap();
    let hook = native::hooks::install(store.clone(), fake("m1-app-server.py", scenario));
    let mut rt = mount(&root, &store, mode);
    settle(&mut rt);
    (Dirs(root), store, hook, rt)
}

// Do not keep a large local State alive in the same stack frame as the first
// draw: the CI window test threads have deliberately small stacks.
#[inline(never)]
fn initial_state(root: &Path, store: &Store, mode: &str) -> State {
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.data = Some(store.clone());
    s.browser.initialized = true;
    s.layout_pref = "wide".into();
    s.home.folder_path = Some(root.join("work").to_string_lossy().into_owned());
    apply_team(&mut s, vec![teammate(root, mode)]);
    s
}

#[inline(never)]
fn mount(root: &Path, store: &Store, mode: &str) -> Box<Runtime<State>> {
    let mut rt = Box::new(Runtime::new(initial_state(root, store, mode), view, (1215.0, 1300.0), Env::new(true, 1.0)));
    rt.on_key = Some(crate::on_key);
    rt.set_tab_visits_controls(true);
    rt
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

// Composer.tsx's Add a reference and ReferenceChips.tsx: the conversation's
// own persisted list is what a following real turn is offered. Removing the
// reference never deletes the person's second folder.
fn reference_folder(keyboard: bool) {
    let (dirs, store, hook, mut rt) = fixture("ask", "success");
    enter_message(&mut rt, "Synthetic prompt", keyboard);
    pump(&mut rt, "starting answer", |s| idle(s, 1));
    let root = rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
    let other = dirs.0.join("reference-notes");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("notes.txt"), "The lock is blue.\n").unwrap();
    pump(&mut rt, "references for this thread", |s| !s.reference_work.busy && !s.references_key.is_empty());
    activate(&mut rt, "folder-chip", keyboard);
    activate(&mut rt, "folder-menu-reference", keyboard);
    settle(&mut rt);
    seen(&rt, "Folder on this computer");
    activate(&mut rt, "reference-add-folder", keyboard);
    assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Folder);
    rt.resolve_file_dialog(Some(other.clone())).unwrap();
    pump(&mut rt, "reference added", |s| !s.reference_work.busy && s.reference_items.len()==1);
    settle(&mut rt);
    seen(&rt, "reference-notes");
    seen(&rt, "For reading, not changing.");
    let id = rt.state.reference_items[0].id.clone();
    let index = || -> Value { serde_json::from_slice(&std::fs::read(dirs.0.join("native").join(locust_core::references::FILE)).unwrap()).unwrap() };
    assert_eq!(index()["conversations"][&root], json!([id]));
    assert_eq!(index()["items"][&id]["path"], json!(other.canonicalize().unwrap().to_string_lossy()));
    let hook = scenario(&store, hook, "cards-reference-walk");
    enter_message(&mut rt, "Read the second folder.", keyboard);
    pump(&mut rt, "read second folder", |s| idle(s, 2));
    assert!(has_answer(&rt.state, "The lock is blue."));
    settle(&mut rt);
    seen(&rt, "The lock is blue.");
    assert_eq!(index()["conversations"][&root], json!([id]));
    activate(&mut rt, &format!("reference-remove-{id}"), keyboard);
    pump(&mut rt, "reference removed", |s| !s.reference_work.busy && s.reference_items.is_empty());
    assert_eq!(index()["conversations"][&root], json!([]));
    assert_eq!(std::fs::read_to_string(other.join("notes.txt")).unwrap(), "The lock is blue.\n");
    let _hook = scenario(&store, hook, "cards-reference-walk");
    enter_message(&mut rt, "Check the detached reference.", keyboard);
    pump(&mut rt, "reference no longer sent", |s| idle(s, 3));
    settle(&mut rt);
    seen(&rt, "The second folder was not sent.");
    assert_eq!(index()["conversations"][&root], json!([]));
    assert_eq!(first_records(&store).len(), 3);
}
#[test]
fn job242_b1_reference_pointer() { if !in_child("job242_b1_reference_pointer") { reference_folder(false); } }
#[test]
fn job242_b1_reference_keyboard() { if !in_child("job242_b1_reference_keyboard") { reference_folder(true); } }

/// Actual clipboard and drop entry points. A large transfer is refused at
/// the app's byte limit even though Rune's own clipboard trusts this header.
#[test]
fn job242_b1_picture_paste_drop_and_refusal() {
    if in_child("job242_b1_picture_paste_drop_and_refusal") { return; }
    let (dirs, store, _hook, mut rt) = fixture("ask", "success");
    // OS window startup installs the renderer's image cache in
    // setup_presentation (main.rs:1429). This headless fixture did not
    // have one: draw real decoded images, not the old file-icon fallback.
    rt.update(|s,_| {
        let wake: rune::Waker = Arc::new(|| {});
        s.image_cache=Some(Arc::new(rune::ImageCache::new(wake.clone())));
        crate::step_pictures::set_waker(s,wake);
    });
    let picture = dirs.0.join("red.png");
    ::image::RgbaImage::from_pixel(4, 3, ::image::Rgba([210, 20, 60, 255])).save(&picture).unwrap();
    let bytes = std::fs::read(&picture).unwrap();
    click(&mut rt, "composer");
    key(&mut rt, Key::Text("Keep my picture note.".into()));
    assert!(focused(&rt, "composer"));
    let image = rune::clipboard::ClipboardImage::from_png(bytes.clone()).unwrap();
    rt.paste_content(rune::ClipboardContent::new("").with_image(image));
    rt.frame(0.0);
    pump(&mut rt, "pasted picture attached", |s| !s.attaching && s.attached.len()==1);
    settle(&mut rt);
    let pasted = rt.state.attached[0].clone();
    assert!(rt.find(&format!("attachment-tile-{pasted}")).is_some());
    let work = dirs.0.join("work");
    assert!(!Path::new(&pasted).is_absolute() && pasted.starts_with(".locust/attachments/"),
        "a pasted picture is copied into its actual workspace, not held as an outside path: {pasted}");
    assert_eq!(std::fs::read(work.join(&pasted)).unwrap(), bytes);
    assert_eq!(rt.state.draft.text, "Keep my picture note.");
    assert!(focused(&rt, "composer"));
    rt.drop_files(vec![picture.clone()], rt.find("composer"));
    rt.frame(0.0);
    pump(&mut rt, "dropped picture attached", |s| !s.attaching && s.attached.len()==2);
    settle(&mut rt);
    let dropped = rt.state.attached[1].clone();
    assert!(rt.find(&format!("attachment-tile-{dropped}")).is_some());
    assert_ne!(pasted, dropped);
    assert!(!Path::new(&dropped).is_absolute() && dropped.starts_with(".locust/attachments/"),
        "the outside drop is copied before the picture is drawn: {dropped}");
    assert_eq!(std::fs::read(work.join(&dropped)).unwrap(), bytes);
    let draft_workspace=crate::composer_wiring::attachment_workspace(&rt.state).expect("the draft has its project");
    assert_eq!(draft_workspace.canonicalize().unwrap(),work.canonicalize().unwrap());
    let picture_workspace=crate::activity_drawers::foot_workspace(&rt.state).map(PathBuf::from);
    assert_eq!(picture_workspace.as_ref(),Some(&draft_workspace),
        "the actual mounted thumbnail reader must address its draft's workspace");
    // Composer.tsx:2205–2209 uses an actual picture rather than the
    // document glyph when decoding succeeds. Wait for the existing reader,
    // not a sleep or a scene image standing in for the selected file.
    pump(&mut rt, "both actual composer pictures decoded", |s|
        [&pasted,&dropped].iter().all(|path| crate::step_pictures::thread_picture(s,path).is_some()));
    settle(&mut rt);
    for path in [&pasted,&dropped] {
        let key=format!("attachment-image-{path}");
        let image=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key.as_str())).expect("the decoded preview is mounted");
        assert!(image.rect[2]>0.0 && image.rect[3]>0.0,"decoded preview {key} is drawn");
    }
    let mut large = bytes.clone();
    large.resize(crate::composer::MAX_PASTED_BYTES+1, 0);
    let too_large = rune::clipboard::ClipboardImage::from_png(large).expect("Rune's larger limit admits this app-level refusal");
    click(&mut rt, "composer");
    rt.paste_content(rune::ClipboardContent::new("").with_image(too_large));
    rt.frame(0.0);
    settle(&mut rt);
    seen(&rt, "That is too large to paste. Attach it with the + button instead.");
    assert_eq!(rt.state.attached, [pasted, dropped]);
    assert_eq!(rt.state.draft.text, "Keep my picture note.");
    assert!(focused(&rt, "composer"));
    assert_eq!(std::fs::read(&picture).unwrap(), bytes);
    assert!(!store.ledger_dir().unwrap().exists() || first_records(&store).is_empty());
}

// RoutePicker and Composer: the current turn's model/effort, not the
// teammate's saved defaults, changes. A resumed protocol turn confirms both.
fn model_effort(keyboard: bool) {
    let (_dirs, store, hook, mut rt) = fixture("ask", "success");
    enter_message(&mut rt, "Synthetic prompt", keyboard);
    pump(&mut rt, "first answer", |s| idle(s, 1));
    let first = rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
    activate(&mut rt, "model-chip", keyboard);
    // Substitute only the model discovery answer; the real picker owns the
    // actual route and effort state from the controls (same as existing drive).
    rt.update(|s, _| {
        s.models.insert("tm_codec".into(), vec![engine::Models {
            runtime:"codex".into(), teammate:None, model:Some("synthetic-model".into()), effort:None,
            models: vec![
                engine::Model { id:"synthetic-model".into(), name:"Synthetic".into(), efforts:vec!["low".into(),"medium".into(),"high".into()] },
                engine::Model { id:"synthetic-model-beta".into(), name:"Synthetic Beta".into(), efforts:vec!["low".into(),"medium".into(),"high".into()] },
            ]
        }]);
    });
    settle(&mut rt);
    activate(&mut rt, "model-codex-synthetic-model-beta", keyboard);
    settle(&mut rt);
    if rt.find("effort-scale").is_none() { activate(&mut rt, "model-chip", keyboard); }
    assert!(rt.find("effort-scale").is_some());
    if keyboard {
        tab_to(&mut rt,"effort-scale");
        key(&mut rt, Key::End);
    } else {
        activate(&mut rt,"effort-notch-2",false);
    }
    settle(&mut rt);
    seen(&rt, "High");
    assert_eq!(rt.state.picks["tm_codec"].model, "synthetic-model-beta");
    assert_eq!(rt.state.picks["tm_codec"].effort.as_deref(), Some("high"));
    assert_eq!(rt.state.teammates[0].model.as_deref(),Some("synthetic-model"));
    key(&mut rt, Key::Escape);
    let _hook = scenario(&store, hook, "resume-model-effort");
    enter_message(&mut rt, "Synthetic follow-up", keyboard);
    pump(&mut rt, "second answer", |s| idle(s, 2));
    let id = rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
    let record = first_records(&store).into_iter().find(|v| v["metadata"]["missionId"]==json!(id)).unwrap();
    assert_eq!(record["metadata"]["continuesFrom"]["missionId"],json!(first));
    assert_eq!(record["metadata"]["model"],json!("synthetic-model-beta"));
    assert_eq!(record["metadata"]["effort"],json!("high"));
    settle(&mut rt);
    seen(&rt,"Synthetic follow-up");
    seen(&rt,"Hello world");
    assert_eq!(first_records(&store).len(),2);
}
#[test]
fn job242_b1_model_effort_pointer() { if !in_child("job242_b1_model_effort_pointer") { model_effort(false); } }
#[test]
fn job242_b1_model_effort_keyboard() { if !in_child("job242_b1_model_effort_keyboard") { model_effort(true); } }

// Real Team edit form, saved avatar, and the same look shown by the Team,
// the persistent sidebar strip, and a Home visit. The initial record is a
// fully named teammate, so this is an edit rather than a creation.
fn change_look(keyboard: bool) {
    let (_dirs, store, _hook, mut rt) = fixture("ask", "success");
    // The earlier fixture used a compact rail key in a wide Sidebar window.
    // Both are real places: keep the pointer witness wide and the keyboard
    // witness compact (where Home is a tab stop).
    rt.update(|s,_| {
        s.reduced_motion.set(true);
        if keyboard { s.layout_pref = "compact".into(); }
    });
    settle(&mut rt);
    let team_entry = if keyboard { "rail-place-teammates-memory" } else { "sidebar-faces-team" };
    let face_slot = if keyboard { "rail-tm_codec" } else { "roster-tm_codec" };
    let home_entry = if keyboard { "rail-home-button" } else { "sidebar-home-button" };
    activate(&mut rt,team_entry,keyboard);
    pump(&mut rt,"team page loaded",|s|s.people_panel.team["teammates"].as_array().is_some_and(|v|v.len()==1));
    settle(&mut rt);
    let drawn = |key:&str| format!("{:?}",crate::look::faces::drawn_shape(key).unwrap());
    let old_team = drawn("team-face-tm_codec");
    let old_roster = drawn(face_slot);
    activate(&mut rt,"team-edit-tm_codec",keyboard);
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    settle(&mut rt);
    assert!(rt.find("team-form").is_some());
    activate(&mut rt,"team-look-shape-ghost",keyboard);
    assert_eq!(crate::look_picker::tests::checked_in(&rt,"team-look-grid"),["Ghost"]);
    activate(&mut rt,"team-look-face-mouth",keyboard);
    assert_eq!(crate::look_picker::tests::checked_in(&rt,"team-look-face"),["Mouth"]);
    activate(&mut rt,"team-hue-rose",keyboard);
    assert_eq!(crate::look_picker::tests::checked_in(&rt,"team-hues"),["Rose"]);
    activate(&mut rt,"team-save",keyboard);
    crate::people_panel::wait_form_write_test(&mut rt);
    let saved=locust_core::people::team(&store).unwrap()["teammates"][0].clone();
    assert!(!rt.state.people_panel.form_open, "Save refusal: {}", rt.state.people_panel.error);
    assert_eq!(saved["hue"],json!("rose"), "the real Save did not keep the chosen look");
    pump(&mut rt,"saved edit",|s|!s.people_panel.form_open && s.looks.get("tm_codec").is_some_and(|l|l.hue=="rose"));
    settle(&mut rt);
    assert_eq!(saved["teammateId"],json!("tm_codec"));
    assert_eq!(saved["hue"],json!("rose"));
    assert_eq!(saved["avatar"]["bot"],json!({"shape":"ghost","face":"mouth","screen":false}));
    assert_ne!(drawn("team-face-tm_codec"),old_team);
    assert_ne!(drawn(face_slot),old_roster);
    assert!(rt.find("bot-team-face-tm_codec").is_some() && rt.find(&format!("bot-{face_slot}")).is_some());
    activate(&mut rt,home_entry,keyboard);
    settle(&mut rt);
    assert!(rt.find("home-card-tm_codec").is_some());
    assert!(crate::look::faces::drawn_still_body("tm_codec").is_some() || crate::look::faces::drawn_shape("home-card-face-tm_codec").is_some());
    assert_eq!(locust_core::people::team(&store).unwrap()["teammates"][0],saved);
    assert!(!store.ledger_dir().unwrap().exists() || first_records(&store).is_empty());
}
#[test]
fn job242_b1_look_pointer() { if !in_child("job242_b1_look_pointer") { change_look(false); } }
#[test]
fn job242_b1_look_keyboard() { if !in_child("job242_b1_look_keyboard") { change_look(true); } }

// The reply's activity file opens the real FileViewer. Only the embedded
// page offers Point: a normal text file has no such control in Electron.
fn reply_page_note(keyboard: bool) {
    use crate::browser::Command;
    use locust_core::browser_point::PointAnswer;
    let (dirs, store, _hook, mut rt)=fixture("accept-edits","cards-point-walk");
    enter_message(&mut rt,"Make a fixture page.",keyboard);
    pump(&mut rt,"page recorded",|s|idle(s,1));
    settle(&mut rt);
    let file = dirs.0.join("work/docs/fixture.html");
    let original = std::fs::read(&file).unwrap();
    let mut open = rt.elements().into_iter().find(|e| !e.exiting && e.label.as_deref()==Some("Open docs/fixture.html")).and_then(|e|e.key);
    if open.is_none() {
        // The actual step group can be folded, offering the activity rows only once expanded.
        let step = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k|k.starts_with("activity-group-")) && e.role=="button").and_then(|e|e.key);
        if let Some(step)=step { activate(&mut rt,&step,keyboard); }
        open=rt.elements().into_iter().find(|e| !e.exiting && e.label.as_deref()==Some("Open docs/fixture.html")).and_then(|e|e.key);
    }
    activate(&mut rt,&open.expect("the reply names an openable file"),keyboard);
    pump(&mut rt,"isolated page loaded",|s|s.file_view.as_ref().is_some_and(|(t,_)|t.path.ends_with("fixture.html")));
    settle(&mut rt);
    assert!(rt.find("file-reader/frame").is_some());
    let host = crate::file_view_page::test_host(&rt.state).unwrap().clone();
    let take = || crate::invariants::lock(&host).tabs.first_mut().unwrap().commands.drain(..).collect::<Vec<_>>();
    let loaded = take().into_iter().find_map(|c|if let Command::Load(address)=c{Some(address)}else{None}).expect("one local preview load");
    assert!(loaded.starts_with("locust-page://")&&loaded.ends_with("/fixture.html"),"{loaded}");
    activate(&mut rt,"file-reader/point",keyboard);
    settle(&mut rt);
    assert!(focused(&rt,"file-reader/frame"));
    seen(&rt,"Click a part of the page to ask about it. Esc stops.");
    let [Command::Point{reply}]:[Command;1]=take().try_into().expect("one pointed-page request") else {panic!("not Point")};
    let raw=json!({"selector":"h1","html":"<h1>Fixture heading</h1>","rect":{"x":4,"y":4,"width":70,"height":15},"viewport":{"width":520,"height":590}});
    let picked=locust_core::browser_point::read_browser_point(&raw,&loaded).unwrap();
    reply.send(PointAnswer::Picked{point:picked.point,png:None}).unwrap();
    pump(&mut rt,"pointed part handed back",|s|s.draft.text.contains("Fixture heading"));
    settle(&mut rt);
    assert!(rt.find("file-reader/pagehint").is_none());
    assert!(rt.state.draft.text.contains("About this part of fixture.html:"));
    // Add a note through the actual message field, not a direct draft write.
    if keyboard { tab_to(&mut rt,"composer"); } else { click(&mut rt,"composer"); }
    assert!(focused(&rt,"composer"));
    key(&mut rt,Key::End);
    rt.paste("\n\nKeep the heading.");
    rt.frame(0.016);
    if keyboard { key(&mut rt,Key::Enter); } else { activate(&mut rt,"send",false); }
    pump(&mut rt,"the note reached the fake",|s|idle(s,2));
    assert!(has_answer(&rt.state,"I kept the heading."));
    settle(&mut rt);
    seen(&rt,"I kept the heading.");
    assert_eq!(std::fs::read(&file).unwrap(),original);
    assert_eq!(first_records(&store).len(),2);
}
#[test]
fn job242_b1_reply_page_note_pointer() { if !in_child("job242_b1_reply_page_note_pointer") { reply_page_note(false); } }
#[test]
fn job242_b1_reply_page_note_keyboard() { if !in_child("job242_b1_reply_page_note_keyboard") { reply_page_note(true); } }
