//! The restore card (App.tsx `restoreFolders`), drawn and pressed as a person meets it, over a temporary home and data
//! folder: the folder found is offered, Use turns it off and on, Apply folders moves it and records the move, Later
//! puts the card away.

use super::*;
use serde_json::json;

const OLD: &str = "C:\\work\\demo";

struct Setup {
    _engine: locust_core::native::hooks::NoSavedRules,
    _dir: crate::org::tests::Temp,
    home: PathBuf,
    local: PathBuf,
    ledger: PathBuf,
    rt: Box<rune::Runtime<State>>,
}

fn setup(open_folder: Option<&str>) -> Setup {
    let engine = locust_core::native::hooks::no_saved_rules();
    let (dir, store) = crate::org::tests::temp_store();
    let home = store.root().parent().unwrap().join("home");
    let local = home.join("work").join("demo");
    std::fs::create_dir_all(&local).unwrap();
    let old_id = locust_core::people::workspace_id(Path::new(OLD));
    locust_core::folders::learn(&store, &[(old_id.clone(), OLD.to_owned())]).unwrap();
    // Written as the backup brought it: a teammate set to work in the other computer's folder.
    let teammate = |id: &str, name: &str, folder: &str| json!({"teammateId": id, "name": name, "role": "Custom", "hue": "teal", "createdAt": "2026-09-23T05:00:00.000Z", "folder": folder});
    let team = json!({"schemaVersion": 1, "teammates": [teammate("tm_wren", "Wren", OLD), teammate("tm_robin", "Robin", "/Users/someone/elsewhere")], "missionOwners": {}, "settings": {}});
    store.save_json("teammates.json", &team).unwrap();
    let mut settings = locust_core::workspace_settings::load(&store).unwrap();
    settings.check_commands.insert(old_id.clone(), "npm test".into());
    settings.check_fixes.insert(old_id.clone(), 2);
    locust_core::workspace_settings::save(&store, &settings).unwrap();
    std::fs::create_dir_all(store.ledger_dir().unwrap()).unwrap();
    let ledger = store.ledger_dir().unwrap().join("mission_old.jsonl");
    let created = json!({"schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": "2026-11-01T00:00:00.000Z",
        "metadata": {"missionId": "mission_old", "runId": "run_old", "runtime": "codex", "workspaceId": old_id}});
    std::fs::write(&ledger, format!("{created}\n")).unwrap();
    let other = json!({"schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": "2026-11-01T00:00:00.000Z",
        "metadata": {"missionId": "mission_other", "runId": "run_other", "runtime": "codex", "workspaceId": "ws_another_folder"}});
    std::fs::write(store.ledger_dir().unwrap().join("mission_other.jsonl"), format!("{other}\n")).unwrap();
    let mut s = State::default();
    s.data = Some(store);
    s.home.folder_path = open_folder.map(str::to_owned);
    assert!(show_in(&mut s, &home), "the missing folder is listed");
    let mut rt = Box::new(rune::Runtime::new(
        s,
        |s, _| card(s, &Palette::new(true)).unwrap_or_else(|| col().key("no-card")),
        (900.0, 400.0),
        rune::Env::new(true, 1.0),
    ));
    rt.frame(0.0);
    Setup { _engine: engine, _dir: dir, home, local, ledger, rt }
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    rt.frame(0.016);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while rt.state.restore_applying {
        rt.update_if(|s, _| poll_apply(s));
        assert!(std::time::Instant::now() < deadline, "restore did not answer");
        std::thread::yield_now();
    }
    for _ in 0..40 {
        rt.frame(0.016);
    }
}

fn words(rt: &rune::Runtime<State>) -> String {
    rt.elements().iter().filter_map(|e| e.text.clone().or(e.label.clone())).collect::<Vec<_>>().join("\n")
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn the_card_lists_the_missing_folder_with_the_one_found_already_chosen() {
    let t = setup(None);
    let said = words(&t.rt);
    assert!(said.contains(TITLE), "{said}");
    assert!(said.contains(OLD), "{said}");
    assert!(said.contains(&format!("Use {} ✓", path_text(&t.local))), "{said}");
    assert!(said.contains(LATER_NOTE), "{said}");
    for key in ["restore-folders-choose-0", "restore-folders-apply", "restore-folders-later"] {
        assert!(t.rt.find(key).is_some(), "{key}");
    }
    let _ = &t.home;
}

#[test]
fn job231_restored_folder_choices_are_the_real_ordinary_buttons(){
    let mut t=setup(None);
    let l=crate::look::controls::Look::new(true);
    let check=|rt:&rune::Runtime<State>,busy:bool|{
        for key in ["restore-folders-use-0","restore-folders-choose-0","restore-folders-later"] {
            let b=rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)).unwrap();
            assert_eq!(b.rect[3],30.0);assert_eq!(b.fill,l.c("bg-control"));
            assert_eq!(b.border,l.c("border-control"));assert_eq!(b.border_width,1.0);
            assert!((b.opacity-if busy{0.5}else{1.0}).abs()<0.001);
        }
    };
    check(&t.rt,false);
    t.rt.update(|s,_|s.restore_applying=true);t.rt.settle_all();t.rt.frame(0.016);
    check(&t.rt,true);
}

#[test]
fn use_turns_the_found_folder_off_and_on_and_apply_waits_for_a_choice() {
    let mut t = setup(None);
    press(&mut t.rt, "restore-folders-use-0");
    let said = words(&t.rt);
    assert!(said.contains(&format!("Use {}", path_text(&t.local))) && !said.contains("✓"), "{said}");
    assert!(t.rt.state.restore_folders.choices.is_empty());
    press(&mut t.rt, "restore-folders-apply");
    let store = t.rt.state.data.clone().unwrap();
    assert_eq!(locust_core::folders::path_of(&store, &locust_core::people::workspace_id(Path::new(OLD))).unwrap().as_deref(), Some(OLD), "nothing chosen, nothing moved");
    press(&mut t.rt, "restore-folders-use-0");
    assert!(words(&t.rt).contains(&format!("Use {} ✓", path_text(&t.local))));
}

#[test]
fn apply_folders_moves_the_folder_its_check_and_its_conversations_and_opens_it() {
    let mut t = setup(None);
    let chosen = crate::named_project_send::folder_choices(&t.rt.state);
    press(&mut t.rt, "restore-folders-apply");
    assert!(t.rt.find("restore-folders").is_none(), "the card is put away");
    assert_eq!(crate::named_project_send::folder_choices(&t.rt.state), chosen + 1, "a project choice: an older send's refusal cannot undo it");
    let store = t.rt.state.data.clone().unwrap();
    let old_id = locust_core::people::workspace_id(Path::new(OLD));
    assert_eq!(locust_core::folders::path_of(&store, &old_id).unwrap(), Some(path_text(&t.local)), "the conversations keep their id");
    let settings = locust_core::workspace_settings::load(&store).unwrap();
    assert_eq!(settings.check_commands.get(&locust_core::people::workspace_id(&t.local)).map(String::as_str), Some("npm test"));
    assert_eq!(settings.check_fixes.get(&locust_core::people::workspace_id(&t.local)), Some(&2));
    let team = locust_core::people::team(&store).unwrap();
    let folder_of = |name: &str| team["teammates"].as_array().unwrap().iter().find(|m| m["name"] == name).unwrap()["folder"].clone();
    assert_eq!(folder_of("Wren"), json!(path_text(&t.local)), "the teammate that worked there works there still");
    assert_eq!(folder_of("Robin"), json!("/Users/someone/elsewhere"), "another teammate's folder is left alone");
    let text = std::fs::read_to_string(&t.ledger).unwrap();
    let moved: serde_json::Value = serde_json::from_str(text.lines().nth(1).expect("the move is recorded")).unwrap();
    assert_eq!(moved["event"]["type"], "adapter.diagnostic");
    assert_eq!(moved["event"]["payload"]["code"], "host.folder_moved");
    assert_eq!(moved["event"]["payload"]["message"], format!("Folder moved from {OLD} to {}.", path_text(&t.local)));
    assert_eq!(moved["event"]["id"], "run_old:folder:1");
    let untouched = std::fs::read_to_string(t.ledger.with_file_name("mission_other.jsonl")).unwrap();
    assert_eq!(untouched.lines().count(), 1, "another folder's conversation is not told it moved");
    assert_eq!(t.rt.state.home.folder_path.as_deref(), Some(path_text(&t.local).as_str()), "no folder was open, so this one is");
}

// A deliberate second Apply must finish the original move, even after
// the registry has reached its new path. A healthy ledger must not be
// told twice when another, later ledger could not be appended.
/// A conversation that cannot be written to right now keeps its folder's move waiting; one that is damaged for good does not.
#[cfg(unix)]
fn allow(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
#[test]
fn job256_a_restored_folder_finishes_the_reviewed_move_on_the_next_press() {
    let mut t = setup(None);
    let store = t.rt.state.data.clone().unwrap();
    let old_id = locust_core::people::workspace_id(Path::new(OLD));
    let second = t.ledger.with_file_name("mission_second.jsonl");
    let created = json!({"schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": "2026-11-01T00:00:00.000Z",
        "metadata": {"missionId": "mission_second", "runId": "run_second", "runtime": "codex", "workspaceId": old_id}});
    let original = format!("{created}\n");
    std::fs::write(&second, original).unwrap();
    allow(&second, 0o400);
    press(&mut t.rt, "restore-folders-apply");
    assert!(t.rt.find("restore-folders").is_some(), "a partial move stays visible");
    assert_eq!(locust_core::folders::path_of(&store, &old_id).unwrap(), Some(path_text(&t.local)),
        "the registry phase had already completed");
    let healthy = std::fs::read_to_string(&t.ledger).unwrap();
    assert_eq!(healthy.matches("host.folder_moved").count(), 1);
    // It can be written to again: a fresh choice resumes.
    allow(&second, 0o600);
    press(&mut t.rt, "restore-folders-apply");
    assert!(t.rt.find("restore-folders").is_none(), "the deliberate Apply finishes the pending plan");
    assert_eq!(std::fs::read_to_string(&t.ledger).unwrap(), healthy, "the earlier marker is not repeated");
    assert_eq!(std::fs::read_to_string(&second).unwrap().matches("host.folder_moved").count(), 1);
}

#[test]
fn a_move_that_left_a_damaged_conversation_as_it_was_is_finished_and_says_so() {
    let mut t = setup(None);
    let store = t.rt.state.data.clone().unwrap();
    let old_id = locust_core::people::workspace_id(Path::new(OLD));
    let original = std::fs::read_to_string(&t.ledger).unwrap();
    std::fs::write(&t.ledger, format!("{original}{{\"recordType\":\"mission.ev")).unwrap();
    press(&mut t.rt, "restore-folders-apply");
    assert_eq!(locust_core::folders::path_of(&store, &old_id).unwrap(), Some(path_text(&t.local)));
    let said = words(&t.rt);
    assert!(said.contains("The folders were moved. Some conversations had changed or could not be read, so they were left as they were."), "{said}");
    assert!(!said.contains(OLD) && !said.contains(TITLE), "nothing is left to find: {said}");
    assert!(t.rt.find("restore-folders-apply").is_none(), "nor to apply");
    press(&mut t.rt, "restore-folders-dismiss");
    assert!(t.rt.find("restore-folders").is_none());
}

#[inline(never)]
fn reopen_move_card(store: locust_core::store::Store, home: &Path) -> Box<rune::Runtime<State>> {
    let mut s = State::default();
    s.data = Some(store);
    assert!(show_in(&mut s, home));
    let mut rt = Box::new(rune::Runtime::new(
        s, |s,_| card(s, &Palette::new(true)).unwrap_or_else(|| col().key("no-card")),
        (900.0, 400.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    rt
}

#[test]
fn a_saved_move_that_cannot_be_read_is_set_aside_from_its_card_and_the_folder_is_offered_again() {
    let Setup { _engine, _dir, home, rt, .. } = setup(None);
    let store = rt.state.data.clone().unwrap();
    let plan = store.root().join("restored-folder-plan.json");
    std::fs::write(&plan, b"half a pl").unwrap();
    let mut rt = reopen_move_card(store.clone(), &home);
    assert!(words(&rt).contains("The saved folder move could not be read. Nothing was changed."), "{}", words(&rt));
    assert!(rt.find("restore-folders-apply").is_none(), "there is nothing to apply");
    press(&mut rt, "restore-folders-aside");
    assert!(!plan.exists());
    assert!(std::fs::read_dir(store.root()).unwrap().flatten()
        .any(|e| std::fs::read(e.path()).is_ok_and(|b| b == b"half a pl")), "it is kept");
    let rt = reopen_move_card(store, &home);
    assert!(words(&rt).contains(OLD) && rt.find("restore-folders-apply").is_some(), "{}", words(&rt));
}

#[cfg(unix)]
#[test]
fn job256_a_pending_folder_move_is_offered_after_reopening_but_not_run_until_pressed() {
    let mut t = setup(None);
    let old_id = locust_core::people::workspace_id(Path::new(OLD));
    let store = t.rt.state.data.clone().unwrap();
    let original = std::fs::read_to_string(&t.ledger).unwrap();
    allow(&t.ledger, 0o400);
    press(&mut t.rt, "restore-folders-apply");
    assert_eq!(locust_core::folders::path_of(&store, &old_id).unwrap(), Some(path_text(&t.local)));
    allow(&t.ledger, 0o600);
    drop(t.rt);
    let mut fresh = reopen_move_card(store, &t.home);
    assert!(!fresh.state.restore_folders.matches.is_empty());
    assert!(words(&fresh).contains(OLD), "the pending move is present after the registry changed");
    assert_eq!(std::fs::read_to_string(&t.ledger).unwrap(), original, "reopening does not resume the move");
    press(&mut fresh, "restore-folders-apply");
    assert_eq!(std::fs::read_to_string(&t.ledger).unwrap().matches("host.folder_moved").count(), 1);
}

/// Something the move depends on changed after it had begun: it stops there on every press, and while it waited nothing
/// could be sent in that project, with no way out.
#[cfg(unix)]
#[test]
fn a_waiting_move_that_can_no_longer_be_finished_can_be_set_aside() {
    let mut t = setup(None);
    let store = t.rt.state.data.clone().unwrap();
    allow(&t.ledger, 0o400);
    press(&mut t.rt, "restore-folders-apply");
    allow(&t.ledger, 0o600);
    assert!(t.rt.find("restore-folders-aside").is_none(), "a press can still finish this one");
    let plan = store.root().join("restored-folder-plan.json");
    std::fs::remove_dir_all(&t.local).unwrap();
    press(&mut t.rt, "restore-folders-apply");
    assert!(words(&t.rt).contains(locust_core::restored_folders::FOLDERS_CHANGED), "{}", words(&t.rt));
    assert!(plan.exists(), "it waits until the person says otherwise");
    press(&mut t.rt, "restore-folders-aside");
    assert!(!plan.exists());
    assert!(locust_core::restored_folders::pending_plan(&store).unwrap().is_none(), "nothing is held up any more");
}

#[test]
fn apply_leaves_the_open_folder_alone_when_it_was_another_one() {
    let mut t = setup(Some("/Users/someone/elsewhere"));
    let chosen = crate::named_project_send::folder_choices(&t.rt.state);
    press(&mut t.rt, "restore-folders-apply");
    assert_eq!(t.rt.state.home.folder_path.as_deref(), Some("/Users/someone/elsewhere"));
    assert_eq!(crate::named_project_send::folder_choices(&t.rt.state), chosen, "nothing was chosen here");
}

#[test]
fn apply_waits_while_a_conversation_runs_and_says_so() {
    let mut t = setup(None);
    t.rt.update(|s, _| apply(s, true));
    t.rt.frame(0.016);
    assert!(words(&t.rt).contains(locust_core::restored_folders::WAIT_FOR_RUNS));
    let store = t.rt.state.data.clone().unwrap();
    assert_eq!(locust_core::folders::path_of(&store, &locust_core::people::workspace_id(Path::new(OLD))).unwrap().as_deref(), Some(OLD));
    assert_eq!(std::fs::read_to_string(&t.ledger).unwrap().lines().count(), 1, "no conversation is told it moved");
}

#[test]
fn a_folder_that_is_back_or_gone_again_is_not_applied() {
    let mut t = setup(None);
    std::fs::remove_dir_all(&t.local).unwrap();
    press(&mut t.rt, "restore-folders-apply");
    assert!(words(&t.rt).contains(locust_core::restored_folders::FOLDERS_CHANGED));
    // A path nobody offered for the row is refused whole.
    std::fs::create_dir_all(&t.local).unwrap();
    let id = t.rt.state.restore_folders.matches[0].id.clone();
    let unoffered = path_text(&t.home);
    t.rt.update(move |s, _| {
        s.restore_folders.choices.insert(id, unoffered);
        apply(s, false);
    });
    t.rt.frame(0.016);
    assert!(words(&t.rt).contains(NOT_APPLIED));
    // Offered or not, the home folder the scan looked under is not a project folder.
    let id = t.rt.state.restore_folders.matches[0].id.clone();
    let home = path_text(&t.home);
    t.rt.update(move |s, _| {
        s.restore_folders.offers.get_mut(&id).unwrap().insert(home.clone());
        s.restore_folders.choices.insert(id, home);
        s.restore_folders.message.clear();
        apply(s, false);
    });
    t.rt.frame(0.016);
    assert!(words(&t.rt).contains(locust_core::restored_folders::FOLDERS_CHANGED));
}

#[test]
fn a_picked_folder_is_offered_for_its_row_and_chosen() {
    let mut t = setup(None);
    let picked_folder = t.home.join("Projects").join("demo-copy");
    std::fs::create_dir_all(&picked_folder).unwrap();
    let id = t.rt.state.restore_folders.matches[0].id.clone();
    press(&mut t.rt, "restore-folders-choose-0");
    let title = t.rt.file_dialog().expect("the folder dialog opens").1.title.clone();
    assert_eq!(title, PICK_TITLE);
    t.rt.resolve_file_dialog(Some(picked_folder.clone())).unwrap();
    for _ in 0..40 {
        t.rt.frame(0.016);
    }
    assert_eq!(t.rt.state.restore_folders.choices.get(&id), Some(&path_text(&picked_folder)));
    assert!(t.rt.state.restore_folders.offers[&id].contains(&path_text(&picked_folder)));
    assert!(words(&t.rt).contains(&format!("Use {} ✓", path_text(&picked_folder))));
    // A row the card does not hold takes nothing, and nor does a folder a teammate should not work in.
    picked(&mut t.rt.state, "ws_other", &picked_folder);
    let before = t.rt.state.restore_folders.choices.clone();
    picked(&mut t.rt.state, &id, Path::new("/"));
    picked(&mut t.rt.state, &id, &t.home);
    assert_eq!(t.rt.state.restore_folders.choices, before);
    assert!(!t.rt.state.restore_folders.choices.contains_key("ws_other"));
}

#[test]
fn later_puts_the_card_away_and_nothing_is_moved() {
    let mut t = setup(None);
    press(&mut t.rt, "restore-folders-later");
    assert!(t.rt.find("restore-folders").is_none());
    let store = t.rt.state.data.clone().unwrap();
    assert_eq!(locust_core::folders::path_of(&store, &locust_core::people::workspace_id(Path::new(OLD))).unwrap().as_deref(), Some(OLD));
}

#[test]
fn nothing_missing_shows_no_card() {
    let (_dir, store) = crate::org::tests::temp_store();
    let top = store.root().parent().unwrap().to_path_buf();
    let here = top.join("here");
    std::fs::create_dir_all(&here).unwrap();
    locust_core::folders::learn(&store, &[(locust_core::people::workspace_id(&here), path_text(&here))]).unwrap();
    let mut s = State::default();
    s.data = Some(store);
    assert!(!show_in(&mut s, &top));
    assert!(card(&s, &Palette::new(true)).is_none());
}

#[test]
fn choose_folder_always_opens_the_chooser_with_the_missing_folders_beside_it() {
    let mut t = setup(None);
    let home = t.home.clone();
    t.rt.update(move |s, tx| {
        s.restore_folders = Finding::default();
        choose_workspace_in(s, tx, Some(&home));
    });
    t.rt.frame(0.016);
    wait_scan(&mut t.rt);
    assert!(t.rt.find("restore-folders").is_some(), "the missing folder is listed");
    assert_eq!(t.rt.file_dialog().expect("the chooser opens beside the card").1.title, "Choose a project folder");
    // Nothing missing: the chooser alone, and no card.
    let (_dir, store) = crate::org::tests::temp_store();
    let mut s = State::default();
    s.data = Some(store);
    let mut rt = rune::Runtime::new(s, |_, _| col().key("empty"), (200.0, 200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let top = rt.state.data.as_ref().unwrap().root().parent().unwrap().to_path_buf();
    rt.update(move |s, tx| choose_workspace_in(s, tx, Some(&top)));
    rt.frame(0.016);
    assert_eq!(rt.file_dialog().expect("the folder dialog opens").1.title, "Choose a project folder");
    wait_scan(&mut rt);
    assert!(rt.state.restore_folders.matches.is_empty());
}

fn wait_scan(rt:&mut rune::Runtime<State>) {
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while rt.state.restore_scan.is_some() {
        rt.update_if(|s,tx|poll_scan(s,tx));
        assert!(std::time::Instant::now()<until,"restored-folder check did not answer");
        std::thread::yield_now();
    }
    rt.frame(0.016);
}

// App.tsx:1425–1436,7242–7245. Preserve Native's existing simultaneous
// ordinary chooser/card decision; a held folder scan cannot freeze the
// picker or replace a known card on unreadable/stale input.
#[test]
fn job217_restored_folder_scan_leaves_picker_and_typing_live_and_keeps_the_last_known_card() {
    use std::sync::{Arc,mpsc};
    use std::time::{Duration,Instant};
    for scenario in [0,1,2] {
        let (_dir,store)=crate::org::tests::temp_store();
        let top=store.root().parent().unwrap().to_owned();
        let old=top.join("missing-folder");
        let home=top.join("home");
        std::fs::create_dir_all(&home).unwrap();
        locust_core::folders::learn(&store,&[(locust_core::people::workspace_id(&old),path_text(&old))]).unwrap();
        let mut s=State::default();
        s.data=Some(store.clone());
        s.restore_scan_home=Some(home.clone());
        crate::pages::show_without_draft(&mut s,crate::pages::Page::Home);
        assert!(show_in(&mut s,&home));
        let known=s.restore_folders.clone();
        let (wake,woke)=mpsc::channel();
        s.waiting.set_waker(Arc::new(move||{let _=wake.send(());}));
        let (entered,began)=mpsc::channel();
        let (release,held)=mpsc::channel();
        let main=std::thread::current().id();
        s.restore_scan_hold=Some(Box::new(move||{
            let worker=std::thread::current().id();
            entered.send(worker).unwrap();
            if worker!=main {held.recv_timeout(Duration::from_secs(30)).expect("release restored folder scan");}
        }));
        let mut rt=Box::new(rune::Runtime::new(s,|s,_|{
            let p=Palette::new(true);
            col().children(crate::home_panel::home_folder_strip(s,&crate::look::controls::Look::of(&p)))
                .children(card(s,&p))
                .child(rune::text_input(&s.draft,type_::BODY).w(300.).key("restore-typing").on_edit(|s:&mut State|&mut s.draft))
        },(1000.,800.),rune::Env::new(true,1.)));
        for _ in 0..8 {rt.frame(0.016);}
        let (x,y)=rt.find("home-choose-folder").expect("actual Home folder choice");
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
        assert_ne!(began.recv_timeout(Duration::from_secs(30)).unwrap(),main);
        assert_eq!(rt.file_dialog().expect("chooser is available before held scan").1.title,"Choose a project folder");
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.016);
        assert!(rt.find("restore-folders").is_some());
        assert_eq!(rt.state.restore_folders,known);
        let (x,y)=rt.find("restore-typing").unwrap();
        rt.pointer_down(x,y);rt.pointer_up(x,y);
        rt.key(rune::Key::Text("The window still types".into()).into());rt.frame(0.016);
        assert_eq!(rt.state.draft.text,"The window still types");
        rt.update(|s,_|s.restore_scan_hold=Some(Box::new(||panic!("duplicate scan"))));
        assert!(ask_scan(&mut rt.state,&home,None));
        assert!(rt.state.restore_scan_hold.is_some(),"one reader for one profile/project");
        rt.update(|s,_|s.restore_scan_hold=None);
        if scenario==1 {
            std::fs::write(store.root().join(locust_core::folders::FOLDERS_FILE),"{broken").unwrap();
        } else {
            std::fs::create_dir_all(&old).unwrap();
        }
        if scenario==2 {rt.update(|s,_|s.home.folder_path=Some(path_text(&top)));rt.frame(0.016);}
        while woke.try_recv().is_ok(){}
        release.send(()).unwrap();
        let until=Instant::now()+Duration::from_secs(30);
        loop {
            rt.update_if(|s,tx|poll_scan(s,tx));rt.frame(0.016);
            if rt.state.restore_scan.is_none(){break;}
            woke.recv_timeout(until.saturating_duration_since(Instant::now())).expect("the scan's own answer wakes the window");
        }
        if scenario==0 {assert!(rt.find("restore-folders").is_none());}
        else {assert_eq!(rt.state.restore_folders,known,"an unreadable or old-project answer never removes a known card");}
        assert_eq!(rt.state.draft.text,"The window still types");
    }
}

// App.tsx:7242–7245: Settings first awaits the same restore-list answer,
// then shows either the missing-folder card or the actual system chooser.
#[test]
fn job217_settings_folder_picker_waits_off_window_and_only_opens_when_no_card_was_found() {
    use std::sync::{mpsc,Arc};
    use std::time::{Duration,Instant};
    for missing in [true,false] {
        let (_dir,store)=crate::org::tests::temp_store();
        let top=store.root().parent().unwrap().to_owned();
        let home=top.join("home");
        std::fs::create_dir_all(&home).unwrap();
        if missing {
            let old=top.join("missing");
            locust_core::folders::learn(&store,&[(locust_core::people::workspace_id(&old),path_text(&old))]).unwrap();
        }
        let mut s=State::default();
        s.data=Some(store);
        s.restore_scan_home=Some(home);
        crate::pages::show_without_draft(&mut s,crate::pages::Page::Settings);
        s.settings_panel.page=Some(crate::settings_pages::SettingsPageId::Workspace);
        let (wake,woke)=mpsc::channel();
        s.waiting.set_waker(Arc::new(move||{let _=wake.send(());}));
        let (entered,began)=mpsc::channel();
        let (release,held)=mpsc::channel();
        let main=std::thread::current().id();
        s.restore_scan_hold=Some(Box::new(move||{
            let worker=std::thread::current().id();entered.send(worker).unwrap();
            if worker!=main {held.recv_timeout(Duration::from_secs(30)).unwrap();}
        }));
        let mut rt=Box::new(rune::Runtime::new(s,|s,_|{
            let p=Palette::new(true);
            col().child(crate::settings_panel::project_folder_settings::folder_row(s,&crate::look::controls::Look::of(&p),None))
                .children(card(s,&p))
                .child(rune::text_input(&s.draft,type_::BODY).w(200.).key("setting-typing").on_edit(|s:&mut State|&mut s.draft))
        },(1000.,800.),rune::Env::new(true,1.)));
        rt.frame(0.016);
        let (x,y)=rt.find("settings-project-choose").unwrap();
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
        assert_ne!(began.recv_timeout(Duration::from_secs(30)).unwrap(),main);
        assert!(rt.file_dialog().is_none());
        let (x,y)=rt.find("setting-typing").unwrap();
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.key(rune::Key::Text("typing while Settings waits".into()).into());rt.frame(0.016);
        assert_eq!(rt.state.draft.text,"typing while Settings waits");
        while woke.try_recv().is_ok(){}
        release.send(()).unwrap();
        let until=Instant::now()+Duration::from_secs(30);
        loop {
            rt.update_if(|s,tx|poll_scan(s,tx));rt.frame(0.016);
            if rt.state.restore_scan.is_none(){break;}
            woke.recv_timeout(until.saturating_duration_since(Instant::now())).expect("the Settings answer wakes the window");
        }
        if missing {assert!(rt.find("restore-folders").is_some()&&rt.file_dialog().is_none());}
        else {assert_eq!(rt.file_dialog().expect("only the empty successful list opens the chooser").1.title,"Choose the folder your teammates work in");}
        assert_eq!(rt.state.draft.text,"typing while Settings waits");
    }
}

// App.tsx:10766–10783, shell.css:1891–1911,10609–10617.
#[test]
fn job233_restored_folders_use_a_card_and_secondary_body() {
    let t = setup(None);
    let l = crate::look::controls::Look::new(true);
    let all = t.rt.elements();
    let get = |key:&str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    let card = get("restore-folders");
    assert_eq!(card.radius, l.t.px("radius-card"));
    assert_eq!(card.border,l.c("border-card"));
    assert_eq!(card.fill,l.c("bg-raised"));
    let rule = get("restore-folders-rule");
    assert_eq!(rule.rect[2],2.0);
    assert_eq!(rule.fill,l.c("border-card"));
    for words in [TITLE, OLD, LATER_NOTE] {
        let w=all.iter().find(|e|e.text.as_deref()==Some(words)).expect("the body says its real words");
        assert_eq!(w.text_color,Some(l.c("text-secondary")));
        assert_eq!(w.text_style.unwrap().size,l.t.px("text-description"));
    }
}

// App.tsx:10787–10792: a status row, not a full raised card; OK dismisses.
#[test]
fn job233_restore_notice_is_a_ruled_status_with_ordinary_ok() {
    let mut s=State::default();
    let outcome=locust_core::profile_backup::RestoreOutcome{
        ok:false,folder:"made-up-backup".into(),at:"2026-11-01T00:00:00Z".into(),
        aside:None,counts:None,reason:Some("Fixture restore refused.".into())
    };
    let words=locust_core::profile_backup::restore_notice_line(&outcome);
    s.last_restore=Some(outcome);
    let mut rt=Box::new(rune::Runtime::new(s,|s,_| col().w_full().children(crate::backup_section::restore_notice_banner(s,&Palette::new(true))),
        (900.0,400.0),rune::Env::new(true,1.0)));
    rt.frame(0.0);let all=rt.elements();let l=crate::look::controls::Look::new(true);
    let banner=all.iter().find(|e|e.key.as_deref()==Some("restore-notice")).unwrap();
    assert_eq!(banner.role,"status");assert_eq!(banner.fill,rune::Color::TRANSPARENT);
    let rule=all.iter().find(|e|e.key.as_deref()==Some("restore-notice-rule")).unwrap();
    assert_eq!(rule.rect[2],2.0);assert_eq!(rule.fill,l.c("border-card"));
    let notice=all.iter().find(|e|e.text.as_deref()==Some(words.as_str())).unwrap();
    assert_eq!(notice.text_color,Some(l.c("amber-text")));
    let ok=all.iter().find(|e|e.key.as_deref()==Some("restore-notice-ok")).unwrap();
    assert_eq!(ok.rect[3],30.0);assert_eq!(ok.border,l.c("border-control"));
    press(&mut rt,"restore-notice-ok");
    assert!(rt.state.last_restore.is_none());
}

// App.tsx:10787–10792; shell.css:686–713. The status action has
// ordinary neutral button geometry, not a special notice-chip inset.
#[test]
fn job236_restoration_receipt_ok_is_a_border_box_with_twelve_inside_and_dismisses() {
    for dark in [true,false] {job236_measure_restoration_ok(dark);}
}

#[inline(never)]
fn job236_measure_restoration_ok(dark:bool) {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let mut s=State::default(); s.appearance=Some(dark);
    s.last_restore=Some(locust_core::profile_backup::RestoreOutcome{
        ok:false,folder:"made-up-backup".into(),at:"2026-11-01T00:00:00Z".into(),
        aside:None,counts:None,reason:Some("Fixture restore refused.".into())
    });
    let mut rt=Box::new(rune::Runtime::with_text(s,|s,_|col().w_full().children(crate::backup_section::restore_notice_banner(s,&Palette::new(s.appearance.unwrap_or(true)))),
        (900.0,400.0),rune::Env::new(dark,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.frame(0.0);
    let all=rt.elements();let l=crate::look::controls::Look::new(dark);
    let b=all.iter().find(|e|e.key.as_deref()==Some("restore-notice-ok")).unwrap();
    let word=all.iter().find(|e|e.text.as_deref()==Some("OK")).unwrap();
    let report=all.iter().find(|e|e.key.as_deref()==Some("restore-notice")).unwrap();
    assert_eq!((b.rect[3],b.radius,b.border_width,b.border,b.fill),(30.0,l.t.px("radius-control"),1.0,l.c("border-control"),l.c("bg-control")));
    assert_eq!(word.text_style,Some(l.ty.body));
    assert_eq!(word.text_color,Some(l.c("text-secondary")));
    let left=word.rect[0]-b.rect[0];let right=b.rect[0]+b.rect[2]-word.rect[0]-word.rect[2];
    assert!((left-13.0).abs()<0.6&&(right-13.0).abs()<0.6,"actual internal offsets {left}/{right}, button {:?}",b.rect);
    assert!((b.rect[1]+b.rect[3]/2.0-word.rect[1]-word.rect[3]/2.0).abs()<0.6);
    assert!((report.rect[0]+report.rect[2]-b.rect[0]-b.rect[2]).abs()<0.6);
    eprintln!("Restoration OK dark={dark} {:?}; label {:?}; inside {left}/{right}",b.rect,word.rect);
    press(&mut rt,"restore-notice-ok");
    assert!(rt.find("restore-notice").is_none());
}
