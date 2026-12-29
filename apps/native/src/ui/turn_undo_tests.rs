//! The window's half of `an-undone-turn-says-so-on-its-card.test.tsx` and TurnUndo.tsx: a finished turn's foot offers
//! Undo under its files card, asks first, puts the files back off the window's thread, and then its heading says
//! "undone". A real checkpointed turn in a temporary folder, a temporary store, drawn by `message_column`.
use super::*;
use crate::store::Store;
use locust_core::checkpoints::{Turn, UndoState};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn items(paths: &[&str]) -> Vec<ledger::Item> {
    let mut rows: Vec<(&str, Value)> = vec![("run.started", json!({}))];
    for (i, path) in paths.iter().enumerate() {
        let id = format!("w{i}");
        let patch = json!({"text": format!("diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1 @@\n+x\n"), "truncated": false, "added": 1, "removed": 0});
        rows.push(("tool.started", json!({"itemId": id, "toolKind": "file_change", "name": "Write", "command": path, "phase": "started"})));
        rows.push(("tool.completed", json!({"itemId": id, "toolKind": "file_change", "name": "Write", "command": path, "phase": "completed", "patch": patch})));
    }
    rows.push(("run.completed", json!({"process": {"exitCode": 0}})));
    let mut t = locust_core::ledger::Transcript::default();
    t.apply(
        rows.iter()
            .enumerate()
            .map(|(i, (kind, payload))| json!({"recordType": "mission.event", "event": {"type": kind, "sequence": i + 1, "occurredAt": "2026-10-28T05:00:00.000Z", "payload": payload}}))
            .collect(),
    );
    t.items
}

/// A store and a folder in which `mission` wrote `report.md` and `notes.md`, its checkpoint finished.
fn turn_that_wrote(mission: &str) -> (Temp, Store, PathBuf) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!("locust-turn-undo-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(root.join("work")).unwrap();
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let work = root.join("work").canonicalize().unwrap();
    let turn = Turn::begin(&store, &work);
    std::fs::write(work.join("report.md"), "x\n").unwrap();
    std::fs::write(work.join("notes.md"), "x\n").unwrap();
    turn.finish(&store, mission).unwrap();
    (Temp(root), store, work)
}

fn window(folder: &Path, mission: &str, items: Vec<ledger::Item>) -> rune::Runtime<State> {
    let mut s = State::default();
    let header = Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(), model: None, runtime: Some("claude".into()), folder: Some(folder.to_string_lossy().into_owned()), runs_in: "ask".into(), account: None, busy: false };
    s.teammates.push(header.clone());
    s.conversations.insert("tm".into(), Default::default());
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header,
        conversation: Conversation { conversation_id: Some(mission.into()), turns: Vec::new() },
        items,
        dir: PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot { turn_metas: vec![ledger::Metadata { mission_id: mission.into(), ..Default::default() }], ..Default::default() },
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    rune::Runtime::new(s, |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s), (800.0, 2000.0), rune::Env::new(true, 1.0))
}

/// The turn-undo and Changes polls, a frame each time, until `done`.
fn pump(rt: &mut rune::Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(&rt.state) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        rt.update(|s, tx| {
            crate::turn_undo::poll(s, 0.0, tx);
            crate::changes_panel::poll(s, tx);
        });
        rt.frame(0.05);
        std::thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

fn press(rt: &mut rune::Runtime<State>, ending: &str) {
    for _ in 0..10 {
        rt.frame(0.05);
    }
    let key = rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.ends_with(ending)).unwrap_or_else(|| panic!("no {ending}"));
    let (x, y) = rt.find(&key).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
}

fn said(rt: &rune::Runtime<State>) -> String {
    rt.elements().iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n")
}

#[test]
fn is_told_by_the_undo_below_the_card_when_files_were_put_back_not_when_nothing_was() {
    let (_t, store, work) = turn_that_wrote("mission_undo");
    let _hook = locust_core::native::hooks::install(store.clone(), None);
    let mut rt = window(&work, "mission_undo", items(&["report.md", "notes.md"]));
    pump(&mut rt, "the turn's undo state", |s| matches!(s.turn_undo.states.get("mission_undo"), Some(UndoState::Ready { .. })));
    let before = said(&rt);
    assert!(before.contains("Edited 2 files"), "{before}");
    assert!(!before.contains("undone"), "{before}");
    assert!(before.contains("Undo these changes"), "{before}");
    // Asked first, in words: how many files, and that a file changed since is left as it is.
    press(&mut rt, "/undo-ask");
    let asking = said(&rt);
    assert!(asking.contains("Put back the 2 files this turn changed, as they were before it? A file changed since is left as it is."), "{asking}");
    assert!(work.join("report.md").exists(), "nothing changes until Undo is pressed");
    press(&mut rt, "/undo-go");
    pump(&mut rt, "Undo's answer", |s| s.turn_undo.states.get("mission_undo").is_some_and(UndoState::put_back));
    let after = said(&rt);
    assert!(after.contains("Edited 2 files \u{b7} undone"), "{after}");
    assert!(after.contains("Undone: 2 files put back as they were before this turn."), "{after}");
    assert!(!after.contains("Undo these changes"), "{after}");
    assert!(!work.join("report.md").exists() && !work.join("notes.md").exists(), "the files are put back as they were: absent");

    // Undo that put nothing back says so, and the card does not say undone.
    let mut rt = window(&work, "mission_none", items(&["report.md"]));
    rt.update(|s, _| {
        s.turn_undo.states.insert("mission_none".into(), UndoState::from_receipt(&json!({"restored": [], "leftAlone": [{"path": "report.md", "why": "it changed after this turn"}]})));
    });
    rt.frame(0.05);
    let none = said(&rt);
    assert!(none.contains("Nothing was put back."), "{none}");
    assert!(none.contains("left as it is: it changed after this turn"), "{none}");
    assert!(none.contains("Edited 1 file") && !none.contains("undone"), "{none}");
}

#[test]
fn draws_no_undo_for_a_turn_that_shared_its_folder_or_has_no_record() {
    for state in [UndoState::Shared, UndoState::None] {
        let mut rt = window(Path::new("/nowhere"), "mission_x", items(&["report.md"]));
        rt.update(|s, _| {
            s.turn_undo.states.insert("mission_x".into(), state.clone());
        });
        rt.frame(0.05);
        let shown = said(&rt);
        assert!(shown.contains("Edited 1 file"), "{shown}");
        assert!(!shown.contains("Undo these changes") && !shown.contains("Undone"), "{state:?}: {shown}");
    }
}

#[test]
fn undo_press_shows_the_refusal_under_its_files_card_and_keeps_the_files() {
    let (_t, store, work) = turn_that_wrote("mission_refused");
    let _hook = locust_core::native::hooks::install(store.clone(), None);
    let mut rt = window(&work, "mission_refused", items(&["report.md", "notes.md"]));
    pump(&mut rt, "the turn's undo state", |s| matches!(s.turn_undo.states.get("mission_refused"), Some(UndoState::Ready { .. })));
    press(&mut rt, "/undo-ask");
    assert!(!said(&rt).contains("Undo could not finish:"));

    // Another writer enters the folder after the offer was read. The actual Undo press must refuse.
    let active = Turn::begin(&store, &work);
    press(&mut rt, "/undo-go");
    pump(&mut rt, "Undo's refusal", |s| !s.turn_undo.undoing && !s.undo_job.is_pending());
    assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.ends_with("/undo-refusal"))));
    assert!(said(&rt).contains("Undo could not finish: A turn is still running in this folder."));
    assert!(rt.state.changes.result.is_none(), "the Changes panel did not get the thread's answer");
    assert_eq!(std::fs::read(work.join("report.md")).unwrap(), b"x\n");
    assert_eq!(std::fs::read(work.join("notes.md")).unwrap(), b"x\n");
    assert!(locust_core::checkpoints::undone(&store, &work, "mission_refused").is_none());
    drop(active);

    #[cfg(unix)]
    {
        press(&mut rt, "/undo-go");
        pump(&mut rt, "Undo's successful retry", |s| s.turn_undo.states.get("mission_refused").is_some_and(UndoState::put_back));
        assert!(!said(&rt).contains("Undo could not finish:"));
        assert!(!work.join("report.md").exists() && !work.join("notes.md").exists());
    }
}

#[test]
fn job226_unconfirmed_undo_is_drawn_without_a_second_undo_button(){
    let (_t,store,work)=turn_that_wrote("mission_claimed");
    let checkpoint=std::fs::read_dir(store.root().join("checkpoints")).unwrap().next().unwrap().unwrap().path();
    let claims=checkpoint.join("claims");
    std::fs::create_dir_all(&claims).unwrap();
    std::fs::write(claims.join("mission_claimed.json"),b"Undo started; do not retry").unwrap();
    let _hook=locust_core::native::hooks::install(store.clone(),None);
    let mut rt=Box::new(window(&work,"mission_claimed",items(&["report.md","notes.md"])));
    pump(&mut rt,"the actual claimed Undo read",|s|matches!(s.turn_undo.states.get("mission_claimed"),Some(UndoState::Unknown(_))));
    let words=said(&rt);
    assert!(words.contains("Undo was started but its answer was not confirmed. Check the files before asking again."),"{words}");
    assert!(!words.contains("Undo these changes"),"{words}");
    assert_eq!(std::fs::read(work.join("report.md")).unwrap(),b"x\n");
    // The legacy Changes reader receives the same actual checkpoint rows,
    // not an independent guess that an unconfirmed Undo is ready again.
    let mut state=State::default();
    state.changes.records=locust_core::checkpoints::records(&store,&work).unwrap();
    state.changes.folder=work.clone();
    let mut panel=Box::new(rune::Runtime::new(state,|s,_|crate::changes_panel::view(s,&Palette::new(true)),(900.0,900.0),rune::Env::new(true,1.0)));
    panel.frame(0.05);
    let words=said(&panel);
    assert!(words.contains("Undo was started but its answer was not confirmed."),"{words}");
    assert!(!words.contains("Undo these changes"),"{words}");
}

// A check fix Locust sent is a turn of its own and draws no bubble. Counting bubbles put another turn's Undo under every
// foot after it, and folded its files in with the person's own turn before it.
#[test]
fn each_foot_undoes_its_own_turn_when_a_check_fix_ran_between_two_messages(){
    let mut all=vec![ledger::Item::User("Write the report".into())];
    all.extend(items(&["report.md"]));
    let first_foot=all.len()-1;
    all.push(ledger::Item::CheckFix{command:"npm test".into(),fix:1,of:2,prompt:"Fix the check.".into()});
    all.extend(items(&["fixed.md"]));
    let fix_foot=all.len()-1;
    all.push(ledger::Item::User("Now the notes".into()));
    all.extend(items(&["notes.md"]));
    let last_foot=all.len()-1;
    for foot in [first_foot,fix_foot,last_foot]{assert!(matches!(all[foot],ledger::Item::Trace(_)),"a turn ends with its foot");}
    let mut rt=Box::new(window(Path::new("/nowhere"),"first",all));
    rt.update(|s,_|{
        s.ledger.as_mut().unwrap().snapshot.turn_metas=vec![
            ledger::Metadata{mission_id:"first".into(),..Default::default()},
            ledger::Metadata{mission_id:"fix".into(),started_by_kind:Some("check-fix".into()),
                check_fix:Some(locust_core::edit_check::CheckFixStarter{command:"npm test".into(),fix:1,of:2}),..Default::default()},
            ledger::Metadata{mission_id:"last".into(),..Default::default()},
        ];
        for turn in ["first","fix","last"]{
            s.turn_undo.states.insert(turn.into(),UndoState::Unknown(format!("Undo of {turn}")));
        }
    });
    for _ in 0..10{rt.frame(0.05);}
    for (foot,turn) in [(first_foot,"first"),(fix_foot,"fix"),(last_foot,"last")]{
        let key=format!("first/foot/{foot}/undo");
        let drawn=rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key.as_str())).unwrap_or_else(||panic!("no Undo at {key}"));
        assert_eq!(drawn.text.as_deref(),Some(format!("Undo of {turn}").as_str()));
    }
}

// The Windows core process-death witnesses exercise the real pending
// journal. Here the already-read Resume receipt is a stand-in so the
// mounted window's action can also be exercised on Linux with the real
// checkpoint worker. Rendering it must never submit the action itself.
#[test]
fn job251_thread_finish_undo_is_a_deliberate_press_for_its_exact_mission(){
    let (_t,store,work)=turn_that_wrote("mission_resume_foot");
    let _hook=locust_core::native::hooks::install(store.clone(),None);
    let mut rt=Box::new(window(&work,"mission_resume_foot",items(&["report.md","notes.md"])));
    rt.update(|s,_|{
        s.turn_undo.states.insert("mission_resume_foot".into(),UndoState::Resume{path:"report.md".into()});
    });
    for _ in 0..10{rt.frame(0.05);}
    let words=said(&rt);
    assert!(words.contains("Undo was interrupted while putting back report.md. Finish this file only?"),"{words}");
    assert!(words.contains("Finish Undo")&&!words.contains("Undo these changes"),"{words}");
    assert!(!rt.state.turn_undo.undoing&&!rt.state.undo_job.is_pending());
    assert!(locust_core::checkpoints::undone(&store,&work,"mission_resume_foot").is_none());
    assert_eq!(std::fs::read(work.join("report.md")).unwrap(),b"x\n");
    press(&mut rt,"/undo-resume");
    pump(&mut rt,"the deliberate Finish Undo answer",|s|s.turn_undo.states.get("mission_resume_foot").is_some_and(UndoState::put_back));
    let answer=locust_core::checkpoints::undone(&store,&work,"mission_resume_foot").unwrap();
    assert_eq!(answer["restored"],json!(["notes.md","report.md"]),"the stand-in resume receipt used the exact underlying checkpoint");
    assert!(locust_core::checkpoints::undone(&store,&work,"mission_another").is_none());
    assert!(!said(&rt).contains("Finish Undo"));
}

#[inline(never)]
fn job251_changes_resume_window(store:&Store,work:&Path)->Box<rune::Runtime<State>>{
    let mut state=State::default();
    crate::pages::show(&mut state,crate::pages::Page::Changes);
    state.changes.records=locust_core::checkpoints::records(store,work).unwrap();
    let record=&mut state.changes.records.iter_mut().find(|(id,_)|id=="mission_resume_changes").unwrap().1;
    record["undoResume"]=json!("notes.md");
    state.changes.folder=work.to_owned();
    Box::new(rune::Runtime::new(state,|s,_|crate::changes_panel::view(s,&Palette::new(true)),(900.0,900.0),rune::Env::new(true,1.0)))
}

#[test]
fn job251_changes_finish_undo_is_a_deliberate_press_for_its_exact_mission(){
    let (_t,store,work)=turn_that_wrote("mission_resume_changes");
    let _hook=locust_core::native::hooks::install(store.clone(),None);
    let mut rt=job251_changes_resume_window(&store,&work);
    for _ in 0..10{rt.frame(0.05);}
    let words=said(&rt);
    assert!(words.contains("Undo was interrupted while putting back notes.md. Finish this file only?"),"{words}");
    assert!(words.contains("Finish Undo")&&!words.contains("Undo these changes"),"{words}");
    assert!(!rt.state.undo_job.is_pending());
    assert!(locust_core::checkpoints::undone(&store,&work,"mission_resume_changes").is_none());
    assert_eq!(std::fs::read(work.join("notes.md")).unwrap(),b"x\n");
    press(&mut rt,"changes-undo-resume-mission_resume_changes");
    pump(&mut rt,"the deliberate Changes Finish Undo answer",|s|s.changes.result.as_deref().is_some_and(|words|words.contains("Undone:")));
    let result=locust_core::checkpoints::undone(&store,&work,"mission_resume_changes").unwrap();
    assert_eq!(result["restored"],json!(["notes.md","report.md"]));
    assert!(locust_core::checkpoints::undone(&store,&work,"mission_another").is_none());
}

// The foot after a check fix holds only the fix's own files. Counted from the person's last words, it folded in the
// turn before the fix as well (F4203).
#[test]
fn the_foot_after_a_check_fix_counts_only_the_files_the_fix_wrote(){
    let mut all=vec![ledger::Item::User("Write the report".into())];
    all.extend(items(&["report.md"]));
    all.push(ledger::Item::CheckFix{command:"npm test".into(),fix:1,of:2,prompt:"Fix the check.".into()});
    all.extend(items(&["fixed.md"]));
    let fix_foot=all.len()-1;
    let mut rt=Box::new(window(Path::new("/nowhere"),"first",all));
    rt.update(|s,_|{
        s.ledger.as_mut().unwrap().snapshot.turn_metas=vec![
            ledger::Metadata{mission_id:"first".into(),..Default::default()},
            ledger::Metadata{mission_id:"fix".into(),started_by_kind:Some("check-fix".into()),
                check_fix:Some(locust_core::edit_check::CheckFixStarter{command:"npm test".into(),fix:1,of:2}),..Default::default()},
        ];
    });
    for _ in 0..10{rt.frame(0.05);}
    let key=format!("fold/first/foot/{fix_foot}/files");
    let card=rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key.as_str())).unwrap_or_else(||panic!("no files card at {key}"));
    assert_eq!(card.label.as_deref(),Some("Edited 1 file"),"the fix wrote one file; the report was the turn before");
}

/// A card's record is asked for up to twenty times. Each answer that says the same as the last built the window again.
#[test]
fn an_undo_answer_that_says_nothing_new_does_not_build_the_window_again() {
    let (_t, store, work) = turn_that_wrote("mission_same");
    let _hook = locust_core::native::hooks::install(store.clone(), None);
    let mut rt = window(&work, "mission_same", items(&["report.md"]));
    // The clock passes each card's own deadline, so every round asks again and hears one answer.
    let mut now = 0.0;
    let mut answer = |rt: &mut rune::Runtime<State>| {
        let deadline = Instant::now() + Duration::from_secs(30);
        let built = std::rc::Rc::new(std::cell::Cell::new(None));
        now += 1.0;
        while built.get().is_none() {
            assert!(Instant::now() < deadline, "no answer came");
            let built = built.clone();
            rt.update(move |s, tx| {
                let tries = |s: &State| s.turn_undo.retries.get("mission_same").map_or(0, |retry| retry.tries);
                let before = tries(s);
                let changed = crate::turn_undo::poll(s, now, tx);
                if tries(s) > before { built.set(Some(changed)); }
            });
            std::thread::sleep(Duration::from_millis(5));
        }
        built.get().unwrap()
    };
    let kept = store.root().join("checkpoints");
    let aside = store.root().join("checkpoints-aside");
    std::fs::rename(&kept, &aside).unwrap();
    assert!(!answer(&mut rt), "no record yet: drawn as before anything was asked");
    assert!(!answer(&mut rt));
    std::fs::rename(&aside, &kept).unwrap();
    assert!(answer(&mut rt), "the record is there now");
    assert!(matches!(rt.state.turn_undo.states.get("mission_same"), Some(UndoState::Ready { .. })));
    rt.state.turn_undo.retries.get_mut("mission_same").unwrap().due = Some(0.0);
    assert!(!answer(&mut rt), "the same files again");
}
