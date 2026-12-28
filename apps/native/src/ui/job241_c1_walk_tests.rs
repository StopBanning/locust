//! Job241 C1: whole tasks in the mounted native window. The fake app-server
//! checks the actual protocol; no callback is invoked as a substitute for
//! a press and never a real provider, account or network.
use super::*;

// Like the existing first-hour and file-attachment walks: any process-wide
// browser/account/engine stand-in installed by an unrelated test must not
// cross a synthetic user's task. The child runs this exact mounted walk.
fn in_child(name: &str) -> bool {
    const CHILD: &str = "LOCUST_TEST_JOB241_C1_CHILD";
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
    let root = std::env::temp_dir().join(format!("locust-walk-c1-{}-{}",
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

// Composer.tsx:1403, 2240; PlusMenu.tsx:186–195; Thread.tsx:1495.
// First use the actual picker (with only its OS response substituted), then
// verify the fake opens the *copied* file, and the ledger/text keep the fact.
fn attachment(keyboard: bool) {
    const CONTENT: &str = "Herons gather by the lock.\n";
    const PATH: &str = ".locust/attachments/notes.txt";
    let (dirs, store, _hook, mut rt) = fixture("ask", "cards-text-attachment");
    let picked = dirs.0.join("notes.txt");
    std::fs::write(&picked, CONTENT).unwrap();
    activate(&mut rt, "plus", keyboard);
    assert!(rt.find("plus-menu").is_some());
    activate(&mut rt, "plus-attach", keyboard);
    let (kind, options) = rt.file_dialog().expect("actual picker request");
    assert_eq!(kind, rune::FileDialogKind::Open);
    assert_eq!(options.directory.as_ref().unwrap().canonicalize().unwrap(), dirs.0.join("work").canonicalize().unwrap());
    rt.resolve_file_dialog(Some(picked.clone())).unwrap();
    rt.frame(0.0);
    pump(&mut rt, "the copied attachment", |s| !s.attaching);
    assert_eq!(rt.state.attached, [PATH]);
    settle(&mut rt);
    seen(&rt, "notes.txt");
    // The system picker answer attaches paths but, unlike external attachIn,
    // does not explicitly refocus (Composer.tsx:1378–1382,1741–1773).
    assert!(rt.find("plus-menu").is_none() && !focused(&rt, "plus-attach"));
    assert_eq!(std::fs::read_to_string(dirs.0.join("work").join(PATH)).unwrap(), CONTENT);
    assert_eq!(std::fs::read_to_string(&picked).unwrap(), CONTENT);
    assert!(!store.ledger_dir().unwrap().exists() || first_records(&store).is_empty(), "attachment selection is not a send");
    enter_message(&mut rt, "Summarize it.", keyboard);
    pump(&mut rt, "the file turn ended", |s| idle(s, 1));
    assert!(has_answer(&rt.state, CONTENT.trim()));
    settle(&mut rt);
    seen(&rt, "Summarize it.");
    seen(&rt, CONTENT.trim());
    seen(&rt, PATH);
    assert!(!rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains("Read this file in the workspace"))));
    let records = first_records(&store);
    assert_eq!(records.len(), 1);
    let prompt = records[0]["metadata"]["prompt"].as_str().unwrap();
    assert!(prompt.contains(PATH) && prompt.ends_with("Summarize it.") && !prompt.contains(CONTENT));
    let sent = std::fs::read_to_string(dirs.0.join("work/sent.txt")).unwrap();
    assert!(sent.contains(PATH) && !sent.contains(CONTENT));
    assert!(rt.state.draft.text.is_empty() && rt.state.attached.is_empty());
}

#[test]
fn job241_c1_message_with_file_pointer() { if in_child("job241_c1_message_with_file_pointer") { return; } attachment(false); }
#[test]
fn job241_c1_message_with_file_keyboard() { if in_child("job241_c1_message_with_file_keyboard") { return; } attachment(true); }

// ApprovalCard.tsx:61–95 and its question form. The fake verifies IDs and
// exact answer strings; inspect the real focus seat after numeric selection.
fn question_through_to_answer(keyboard: bool) {
    let (_dirs, store, _hook, mut rt) = fixture("ask", "cards-question");
    enter_message(&mut rt, "Set up the fixture", keyboard);
    pump(&mut rt, "the question card", |s| s.pending_approvals.first().is_some_and(|c| c.questions.len() == 2));
    settle(&mut rt);
    seen(&rt, "Which database should the fixture use?");
    seen(&rt, "SQLite");
    seen(&rt, "Anything to keep?");
    let id = rt.state.pending_approvals[0].approval_id.clone();
    let mission = rt.state.pending_approvals[0].mission_id.clone();
    assert!(!receipt(&store, &mission).iter().any(|v| v["recordType"] == "mission.approval"));
    assert!(rt.find("approve-once").is_none());
    if keyboard {
        tab_to(&mut rt, "question-database-option-0");
        key(&mut rt, Key::Text("1".into()));
    } else {
        click(&mut rt, "question-database-option-0");
    }
    // ApprovalCard.tsx:86–91 advances to another unanswered option, else
    // Send (which remains disabled until the free answer). Tab to that
    // free field rather than inventing a focus destination.
    assert_eq!(rt.state.approval_forms[&id].answers.chosen.get("database").map(String::as_str), Some("SQLite"));
    if keyboard { tab_to(&mut rt, "question-notes-free"); } else { click(&mut rt, "question-notes-free"); }
    assert!(focused(&rt,"question-notes-free"));
    rt.paste("Keep the migration names.");
    rt.frame(0.016);
    activate(&mut rt, "send-answers", keyboard);
    pump(&mut rt, "the answer turn ended", |s| idle(s, 1));
    assert!(has_answer(&rt.state, "Using SQLite, keeping the migration names."));
    settle(&mut rt);
    seen(&rt, "Using SQLite, keeping the migration names.");
    assert!(rt.find("send-answers").is_none());
    let got: Vec<_> = receipt(&store, &mission).into_iter().filter(|r| r["recordType"] == "mission.approval").collect();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0]["approval"]["approvalId"], id);
    assert_eq!(got[0]["approval"]["answer"], "answered");
    assert_eq!(got[0]["approval"]["words"], "SQLite; Keep the migration names.");
}

#[test]
fn job241_c1_question_keyboard_through_to_durable_answer() { if in_child("job241_c1_question_keyboard_through_to_durable_answer") { return; } question_through_to_answer(true); }
#[test]
fn job241_c1_question_pointer_through_to_durable_answer() { if in_child("job241_c1_question_pointer_through_to_durable_answer") { return; } question_through_to_answer(false); }

// Thread.tsx:1738–1771,1963; carry-on.ts:111–116 says cancelled is not
// a failed-run Carry on offer. A person's ordinary next message resumes.
fn stop_and_continue(keyboard: bool) {
    let (_dirs, store, hook, mut rt) = fixture("ask", "interrupt");
    enter_message(&mut rt, "Synthetic prompt", keyboard);
    pump(&mut rt, "the run is live and recorded", |s| can_stop(s) && s.ledger.as_ref().is_some_and(|p|
        kinds(&store, &p.snapshot.tip).iter().any(|k| k == "run.started")));
    let first = rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
    assert!(receipt(&store, &first).iter().any(|r| r["event"]["type"] == "run.started"));
    activate(&mut rt, "send", keyboard);
    pump(&mut rt, "the turn ended", |s| idle(s, 1));
    settle(&mut rt);
    seen(&rt, "You stopped this run at ");
    assert!(rt.find("carry-on-button").is_none(), "cancelled is not a failed provider run");
    assert!(kinds(&store, &first).iter().any(|k| k == "run.cancelled"));
    let _hook = scenario(&store, hook, "resume");
    enter_message(&mut rt, "Synthetic follow-up", keyboard);
    pump(&mut rt, "the same conversation continued", |s| idle(s, 2));
    assert!(has_answer(&rt.state, "Hello world"));
    settle(&mut rt);
    seen(&rt, "Synthetic follow-up"); seen(&rt, "Hello world");
    let pane = rt.state.ledger.as_ref().unwrap();
    assert_eq!(pane.snapshot.turn_metas[0].mission_id, first);
    assert_eq!(first_records(&store).len(), 2);
    assert!(kinds(&store, &pane.snapshot.tip).iter().any(|k| k == "run.completed"));
}

#[test]
fn job241_c1_stop_and_continue_by_keyboard() { if in_child("job241_c1_stop_and_continue_by_keyboard") { return; } stop_and_continue(true); }
#[test]
fn job241_c1_stop_and_continue_by_pointer() { if in_child("job241_c1_stop_and_continue_by_pointer") { return; } stop_and_continue(false); }

// ApprovalCard.tsx:566–567 and its permission footer; the fake itself writes
// a made-up file only on the accepted file-change protocol answer.
fn edit_permission(allow: bool, keyboard: bool) {
    let (_dirs, store, _hook, mut rt) = fixture("approve-each", if allow { "approve-edit-allow" } else { "approve-edit-deny" });
    let path = store.root().parent().unwrap().join("work/walk-edit.txt");
    std::fs::write(&path, "before\n").unwrap();
    enter_message(&mut rt, "Synthetic prompt", keyboard);
    pump(&mut rt, "the actual file-change question", |s| s.pending_approvals.first().is_some_and(|c| c.kind == approval::Kind::FileChange));
    settle(&mut rt);
    let card = rt.state.pending_approvals[0].clone();
    seen(&rt, "Change 1 file"); seen(&rt, "walk-edit.txt"); seen(&rt, "Allow once"); seen(&rt, "Deny…");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "before\n");
    assert!(!receipt(&store, &card.mission_id).iter().any(|v| v["recordType"] == "mission.approval"));
    if allow {
        // The deliberate fresh-card click guard measures wall time. Wait
        // until this real card has passed it, not merely a synthetic frame.
        pump(&mut rt, "the card can now be approved", |s|
            s.approval_forms.get(&card.approval_id).is_some_and(|f| f.shown.elapsed().as_millis() >= 500));
        activate(&mut rt, "approve-once", keyboard);
    } else {
        activate(&mut rt, "deny", keyboard);
        assert!(rt.find("approval-reason").is_some());
        seen(&rt, "Deny");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "before\n");
        assert!(!receipt(&store, &card.mission_id).iter().any(|v| v["recordType"] == "mission.approval"), "opening denial is not deciding it");
        activate(&mut rt, "approval-confirm-denial", keyboard);
    }
    let expected = if allow { "Edited the fixture." } else { "Left the fixture unchanged." };
    pump(&mut rt, "the fake received the decision and ended", |s| idle(s, 1));
    assert!(has_answer(&rt.state, expected));
    settle(&mut rt);
    seen(&rt, expected);
    assert!(rt.find("approve-once").is_none() && rt.find("approval-confirm-denial").is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), if allow { "after\n" } else { "before\n" });
    let actual: Vec<_> = receipt(&store, &card.mission_id).into_iter().filter(|r| r["recordType"] == "mission.approval").collect();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual[0]["approval"]["approvalId"], card.approval_id);
    assert_eq!(actual[0]["approval"]["answer"], if allow { "allowed" } else { "denied" });
}

#[test]
fn job241_c1_file_edit_allow_pointer() { if in_child("job241_c1_file_edit_allow_pointer") { return; } edit_permission(true, false); }
#[test]
fn job241_c1_file_edit_refuse_pointer() { if in_child("job241_c1_file_edit_refuse_pointer") { return; } edit_permission(false, false); }
#[test]
fn job241_c1_file_edit_allow_keyboard() { if in_child("job241_c1_file_edit_allow_keyboard") { return; } edit_permission(true, true); }
#[test]
fn job241_c1_file_edit_refuse_keyboard() { if in_child("job241_c1_file_edit_refuse_keyboard") { return; } edit_permission(false, true); }

// Composer.tsx:1078 allows one queued follow-up per conversation. Walk two
// distinct queue entries serially, including Edit handing one back and
// Discard taking the other out. The held fake declines a mid-turn write,
// so each goes to the ordinary queue instead of being silently steered.
fn queue_edit_discard(keyboard: bool) {
    let (_dirs, store, _hook, mut rt) = fixture("ask", "queue-hold");
    rt.update(|s, _| crate::composer_wiring::begin_queue_for_test(s));
    pump(&mut rt, "queue initially read", |s| !s.queue_io.reading());
    enter_message(&mut rt, "Synthetic prompt", keyboard);
    pump(&mut rt, "the named run is live", |s| can_stop(s) && s.ledger.as_ref().is_some_and(|p|
        kinds(&store, &p.snapshot.tip).iter().any(|k| k == "run.started")));
    let first = rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
    // Electron Composer.tsx:2274 disables Plus while running. A queue can
    // still take the ordinary message when the runtime declines to steer.
    assert!(rt.accessibility_tree().nodes.into_iter().find(|(_,n)|n.author_id()==Some("plus")).unwrap().1.is_disabled());
    enter_message(&mut rt, "First queued words.", keyboard);
    pump(&mut rt, "first queued receipt", |s| s.queue_rows.len() == 1 && !s.queue_io.blocked()
        && !s.steering.is_pending() && std::fs::read_to_string(store.root().parent().unwrap().join("work/queue-steers.txt")).unwrap_or_default().lines().count() >= 1);
    settle(&mut rt);
    seen(&rt, "First queued words."); seen(&rt, "Sends when Codec finishes");
    let one = composer::read_queue(&store).unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].text, "First queued words.");
    assert!(one[0].attachments.is_empty());
    assert_eq!(first_records(&store).len(), 1, "queued is not admitted");
    let old_id = one[0].id.clone();
    activate(&mut rt, "queued-edit", keyboard);
    pump(&mut rt, "Edit returns the original queue", |s| s.queue_rows.is_empty() && !s.queue_io.blocked());
    settle(&mut rt);
    assert_eq!(rt.state.draft.text, "First queued words.");
    // Edit's promise only restores the draft; it removes the pressed Edit
    // button and doesn't call focus (Composer.tsx:1964–1969).
    assert!(!focused(&rt, "queued-edit"), "a removed action cannot hold focus");
    if keyboard { tab_to(&mut rt, "composer"); } else { click(&mut rt, "composer"); }
    assert!(focused(&rt, "composer"));
    assert!(rt.state.attached.is_empty());
    assert!(composer::read_queue(&store).unwrap().is_empty());
    assert!(rt.find("queued-edit").is_none());
    // Actual Select All in the draft, not direct replacement.
    rt.key(Key::Command('a').into());
    rt.frame(0.016);
    rt.paste("Second queued words.");
    rt.frame(0.016);
    assert_eq!(rt.state.draft.text, "Second queued words.");
    key(&mut rt, Key::Enter);
    pump(&mut rt, "second queued receipt", |s| s.queue_rows.len() == 1 && !s.queue_io.blocked()
        && !s.steering.is_pending() && std::fs::read_to_string(store.root().parent().unwrap().join("work/queue-steers.txt")).unwrap_or_default().lines().count() >= 2);
    settle(&mut rt);
    seen(&rt, "Second queued words.");
    let two = composer::read_queue(&store).unwrap();
    assert_eq!(two.len(), 1);
    assert_eq!(two[0].text, "Second queued words.");
    assert_ne!(two[0].id, old_id);
    activate(&mut rt, "queued-discard", keyboard);
    pump(&mut rt, "discard writes back", |s| s.queue_rows.is_empty() && !s.queue_io.blocked());
    settle(&mut rt);
    assert!(rt.find("queued-edit").is_none());
    assert!(composer::read_queue(&store).unwrap().is_empty());
    assert!(rt.state.draft.text.is_empty() && rt.state.attached.is_empty(), "Discard never returns the discarded words or file");
    assert_eq!(first_records(&store).len(), 1);
    assert!(can_stop(&rt.state), "none of the queue operations stopped the running turn");
    activate(&mut rt, "send", keyboard);
    pump(&mut rt, "the original run stopped", |s| idle(s, 1));
    assert!(kinds(&store, &first).iter().any(|k| k == "run.cancelled"));
}

#[test]
fn job241_c1_queue_edit_discard_pointer() { if in_child("job241_c1_queue_edit_discard_pointer") { return; } queue_edit_discard(false); }
#[test]
fn job241_c1_queue_edit_discard_keyboard() { if in_child("job241_c1_queue_edit_discard_keyboard") { return; } queue_edit_discard(true); }

// App.tsx:1209–1223,1590–1604 and Sidebar.tsx:1044–1056. Electron's
// archive-like action is named Settle, and its inverse Bring back; it does
// not delete the ledger. A conversation currently open stays in the list.
fn organize_conversation(keyboard: bool) {
    let (_dirs, store, _hook, mut rt) = fixture("ask", "success");
    enter_message(&mut rt, "Synthetic prompt", keyboard);
    pump(&mut rt, "the answer and sidebar row", |s| answered(s) && !s.recent.is_empty());
    settle(&mut rt);
    let mission = rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
    let record_path = store.ledger_dir().unwrap().join(format!("{mission}.jsonl"));
    let original = std::fs::read(&record_path).unwrap();
    let row = format!("recent-{mission}");
    let seat = format!("conversation-open-{mission}");
    let choose = |rt: &mut Runtime<State>, _action: &str, words: &str, shortcut: &str| {
        if keyboard {
            tab_to(rt, &seat);
            if shortcut == "r" {
                key(rt, Key::Text("r".into()));
                assert!(rt.find("rename-draft").is_none(), "a letter on a closed Actions menu must do nothing");
            }
            key(rt, Key::ContextMenu);
            settle(rt);
            seen(rt, words);
            if shortcut == "r" {
                rt.repeat_key(Key::Text("r".into()).into()); settle(rt);
                assert!(rt.find("rename-draft").is_none(), "a held shortcut did not rename");
                rt.key(KeyEvent { key: Key::Text("r".into()), mods: rune::Mods { alt: true, ..Default::default() } }); settle(rt);
                assert!(rt.find("rename-draft").is_none(), "a modified shortcut did not rename");
            }
            if shortcut == "t" || shortcut == "k" {
                // Only the offered shortcut is live, not the other operation.
                let before = org::load_org(&store).settled;
                key(rt, Key::Text(if shortcut == "t" { "k" } else { "t" }.into()));
                settle(rt);
                assert_eq!(org::load_org(&store).settled, before);
                seen(rt, words);
            }
            key(rt, Key::Text(shortcut.to_owned()));
            settle(rt);
        } else {
            let (x,y) = rt.find(&row).unwrap();
            rt.secondary_down(x,y); rt.secondary_up(x,y);
            settle(rt);
            seen(rt, words);
            let slug = words.to_ascii_lowercase().replace(' ', "-");
            click(rt, &format!("row-menu-item-{slug}"));
        }
    };
    choose(&mut rt, "rename", "Rename", "r");
    assert!(rt.find("rename-draft").is_some(), "Rename opens the real name field");
    if keyboard { tab_to(&mut rt, "rename-draft"); } else { click(&mut rt, "rename-draft"); }
    assert!(focused(&rt, "rename-draft"));
    key(&mut rt, Key::Command('a'));
    rt.paste("Made-up task title");
    rt.frame(0.016);
    assert_eq!(rt.state.rename_draft.text, "Made-up task title");
    key(&mut rt, Key::Enter);
    settle(&mut rt);
    seen(&rt, "Made-up task title");
    assert_eq!(org::load_org(&store).titles.get(&mission).map(String::as_str), Some("Made-up task title"));
    choose(&mut rt, "pin", "Pin to top", "p");
    assert!(org::load_org(&store).pins.contains(&mission));
    choose(&mut rt, "settle", "Settle", "t");
    assert!(org::load_org(&store).settled.contains_key(&mission));
    assert!(rt.find(&row).is_some(), "the open settled conversation remains reachable");
    choose(&mut rt, "settle", "Bring back", "k");
    assert!(!org::load_org(&store).settled.contains_key(&mission));
    assert!(org::load_org(&store).pins.contains(&mission));
    seen(&rt, "Made-up task title");
    seen(&rt, "Hello world");
    assert_eq!(std::fs::read(&record_path).unwrap(), original, "none of Rename, Pin, Settle or Bring back rewrites the conversation");
}

#[test]
fn job241_c1_rename_pin_settle_and_bring_back_pointer() { if in_child("job241_c1_rename_pin_settle_and_bring_back_pointer") { return; } organize_conversation(false); }
#[test]
fn job241_c1_rename_pin_settle_and_bring_back_keyboard() { if in_child("job241_c1_rename_pin_settle_and_bring_back_keyboard") { return; } organize_conversation(true); }
