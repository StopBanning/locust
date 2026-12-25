//! The conversation beside is the conversation itself (BesideConversation.tsx:77-103 draws the middle's own `Thread`): its
//! replies as formatted text, its steps as lines, and kept up with while it runs. Read from a record on disk, as the
//! window reads it.
use super::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;

const ID: &str = "m_beside_live";

struct Record {
    dir: PathBuf,
    lines: Vec<Value>,
}

impl Record {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("locust-beside-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&dir).unwrap();
        let mut record = Self { dir, lines: vec![json!({
            "schemaVersion": 27, "recordType": "mission.created",
            "metadata": { "missionId": ID, "runtime": "codex", "model": "test", "createdAt": "2026-12-10T20:00:00Z", "prompt": "Tidy the notes." }
        })] };
        record.event("run.started", json!({}));
        record
    }

    fn event(&mut self, name: &str, payload: Value) {
        let n = self.lines.len();
        self.lines.push(json!({
            "schemaVersion": 27, "recordType": "mission.event", "event": {
                "sequence": n, "type": name, "sourceAdapter": "codex", "payload": payload, "occurredAt": format!("2026-12-10T20:00:{n:02}Z"),
            }
        }));
        let bytes: String = self.lines.iter().map(|line| format!("{line}\n")).collect();
        std::fs::write(self.dir.join(format!("{ID}.jsonl")), bytes).unwrap();
        // An old folder: a reader that scans one within 100 ms of its last change scans it once more (ledger.rs
        // `folders_unchanged`), and these reads follow each other faster than a person's.
        let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        std::fs::File::open(&self.dir).unwrap().set_modified(old).unwrap();
    }

    fn says(&mut self, words: &str, whole: bool) {
        self.event("message.delta", json!({"itemId": "said", "operation": "replace", "text": words, "final": whole}));
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A window with `record`'s conversation beside, and what tells that a read of it landed.
fn window(record: &Record) -> (rune::Runtime<State>, Receiver<()>) {
    let mut s = State { demo: true, ..Default::default() };
    s.teammates.push(Teammate { id: "tm_sable".into(), name: "Sable".into(), role: String::new(), runtime: Some("codex".into()), model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
    if crate::pages::is(&s, crate::pages::Page::Home) {
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
    }
    s.beside = Some(BesideState {
        mission_id: ID.into(),
        title: "Tidy the notes.".into(),
        owner_name: Some("Sable".into()),
        reader: Some(ledger::Session::new(record.dir.clone(), ID.into()).with_headless_replay(None, true)),
        ..Default::default()
    });
    let (wake, woke) = std::sync::mpsc::channel();
    s.beside_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    let mut rt = rune::Runtime::new(
        s,
        |s, _| row().w_full().h_full().child(el().key("middle").grow(1.).h_full()).child(beside_panel(s, &Palette::new(true)).unwrap_or_else(col)),
        (1200.0, 900.0),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(poll);
    rt.frame(0.0);
    (rt, woke)
}

fn landed(rt: &mut rune::Runtime<State>, woke: &Receiver<()>) {
    woke.recv_timeout(Duration::from_secs(20)).expect("a read of the conversation beside lands");
    rt.frame(0.0);
}

fn words(rt: &rune::Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

fn away(rt: &rune::Runtime<State>) -> bool {
    rt.state.beside.as_ref().unwrap().reader.is_none()
}

// case: draws the conversation itself -- what was asked and what has come back so far
#[test]
fn it_opens_at_once_and_draws_the_reply_as_formatted_text_under_the_owners_face() {
    let mut record = Record::new();
    record.says("Two notes are **out of date**:\n\n- `plan.md`\n- `todo.md`", true);
    record.event("run.completed", json!({}));
    let (mut rt, woke) = window(&record);
    assert!(rt.find("beside-panel").is_some(), "the panel is there before its first read lands");
    landed(&mut rt, &woke);
    let drawn = words(&rt);
    for said in ["Tidy the notes.", "out of date", "plan.md", "todo.md"] {
        assert!(drawn.contains(said), "{said:?} in {drawn:?}");
    }
    assert!(!drawn.contains("**") && !drawn.contains('`') && !drawn.contains("- "), "the marks are formatting, not words: {drawn:?}");
    let faces = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("beside-said-face-"))).count();
    assert_eq!(faces, 1, "one face for the one run of speech");
}

#[test]
fn it_keeps_up_while_the_conversation_runs_and_rests_when_it_is_over() {
    let mut record = Record::new();
    record.says("Reading the", false);
    let (mut rt, woke) = window(&record);
    landed(&mut rt, &woke);
    assert!(words(&rt).contains("Reading the"));
    assert!(rt.state.beside.as_ref().unwrap().running);
    let next = rt.wake_deadline().expect("a running conversation is read again");
    assert!(next <= READ_AGAIN + 0.01, "in a quarter of a second, not {next}");
    rt.frame(0.1);
    assert!(!away(&rt), "not read again before that");

    record.says("Reading the notes now.", false);
    rt.frame(READ_AGAIN);
    landed(&mut rt, &woke);
    assert!(words(&rt).contains("Reading the notes now."), "{:?}", words(&rt));

    record.says("All tidy.", true);
    record.event("run.completed", json!({}));
    rt.frame(READ_AGAIN);
    landed(&mut rt, &woke);
    assert!(words(&rt).contains("All tidy."));
    assert!(!rt.state.beside.as_ref().unwrap().running);
    // Over: its record is only looked at, at most once a second, and nothing is read while it stays the same.
    rt.frame(5.0);
    assert!(!away(&rt), "an unchanged record is not read again");
    // Something more was written to it (a follow-up, a note the host adds): read again.
    record.says("All tidy. One more thing.", true);
    rt.frame(1.1);
    landed(&mut rt, &woke);
    assert!(words(&rt).contains("One more thing."), "{:?}", words(&rt));
}

#[test]
fn nothing_is_read_while_it_is_not_drawn_and_a_late_answer_for_another_is_dropped() {
    let mut record = Record::new();
    record.says("Reading the", false);
    let (mut rt, woke) = window(&record);
    landed(&mut rt, &woke);
    // The middle now holds it, so the panel draws nothing.
    rt.update(|s, _| { s.conversations.insert("tm_sable".into(), Conversation { conversation_id: Some(ID.into()), turns: vec![] }); });
    rt.frame(1.0);
    assert!(rt.find("beside-panel").is_none() && !away(&rt));
    rt.update(|s, _| s.conversations.clear());
    rt.frame(0.0);
    assert!(away(&rt), "drawn again, and read at once");
    // Opened on another conversation while that read was under way.
    rt.state.beside = Some(BesideState { mission_id: "m_other".into(), title: "Another".into(), ..Default::default() });
    landed(&mut rt, &woke);
    let beside = rt.state.beside.as_ref().unwrap();
    assert!(beside.items.is_empty() && beside.reader.is_none(), "the other conversation keeps to itself");
}

/// BesideConversation.tsx:77–103 mounts Thread; ActivityCard.tsx:501 opens its step group.
#[test]
fn its_steps_open_without_changing_the_middle_fold() {
    let mut record = Record::new();
    record.event("tool.started", json!({"itemId": "look", "name": "shell", "toolKind": "command", "command": "git status", "title": "git status"}));
    record.event("tool.completed", json!({"itemId": "look", "name": "shell", "toolKind": "command", "exitCode": 0}));
    record.says("Nothing to tidy.", true);
    record.event("run.completed", json!({}));
    let (mut rt, woke) = window(&record);
    landed(&mut rt, &woke);
    rt.settle_all();rt.frame(0.016);
    let els = rt.elements();
    let line = els.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with(&format!("fold/beside/{ID}/group/")))).expect("the steps line");
    assert!(els.iter().any(|e| e.path.starts_with(&line.path) && e.text.as_deref().is_some_and(|t| !t.is_empty())), "the line says what was done");
    assert_eq!(line.role, "button");
    let key = line.key.clone().unwrap();
    let middle_key=key.strip_prefix("fold/beside/").unwrap().to_owned();
    rt.state.activity_open.insert(middle_key.clone(),false);
    let [x,y,w,h]=line.visible;
    assert!(w>0.&&h>0.,"the step disclosure is visible");
    let (x,y)=(x+w/2.,y+h/2.);
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.016);
    assert!(rt.state.activity_open.get(key.strip_prefix("fold/").unwrap()).copied().unwrap_or(false));
    assert_eq!(rt.state.activity_open.get(&middle_key),Some(&false));
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|t|t.contains("git status"))),"the real command is shown under the step");
}

/// The same spelling in two folders is two files. A press beside reads
/// that turn's own command.cwd, not the currently selected conversation.
#[test]
fn beside_reply_link_reads_only_its_recorded_folder() {
    let mut record=Record::new();
    let side=record.dir.join("side");
    let middle=record.dir.join("middle");
    std::fs::create_dir(&side).unwrap();
    std::fs::create_dir(&middle).unwrap();
    std::fs::write(side.join("notes.md"),"Words in the side conversation.").unwrap();
    std::fs::write(middle.join("notes.md"),"Words in the middle conversation.").unwrap();
    record.lines[0]["metadata"]["command"]=json!({"cwd":side});
    record.says("[Read the note](notes.md)",true);
    record.event("run.completed",json!({}));
    let (mut rt,woke)=window(&record);
    rt.state.teammates[0].folder=Some(middle.to_string_lossy().into_owned());
    landed(&mut rt,&woke);
    rt.settle_all();rt.frame(0.016);
    let _link=rt.elements().into_iter().find(|e|!e.exiting&&e.text.as_deref()==Some("Read the note")).expect("drawn reply link");
    let (x,y)=rt.find("notes.md").expect("the drawn link hit box");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);rt.frame(0.016);
    crate::reply_actions::wait_for_file_open_test(&mut rt.state);
    let (target,words)=rt.state.file_view.as_ref().expect("the actual reply link opens a viewer");
    assert_eq!(target.path,"notes.md");
    assert_eq!(words.as_ref().unwrap(),"Words in the side conversation.");
    assert_eq!(rt.state.file_view_folder.as_ref().unwrap().canonicalize().unwrap(),side.canonicalize().unwrap());
}

/// A closed surface must never install its held file answer into a newly
/// opened surface, even with the exact same mission and folder.
#[test]
fn beside_closed_and_reopened_drops_its_old_file_answer() {
    let mut record=Record::new();
    let folder=record.dir.join("folder");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("notes.md"),"The old requested words.").unwrap();
    record.lines[0]["metadata"]["command"]=json!({"cwd":folder});
    record.says("[Read the note](notes.md)",true);
    record.event("run.completed",json!({}));
    let (mut rt,woke)=window(&record);
    landed(&mut rt,&woke);
    rt.settle_all();rt.frame(0.016);
    let (entered,started)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    rt.state.file_open_hold=Some(Box::new(move||{
        entered.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    let _link=rt.elements().into_iter().find(|e|!e.exiting&&e.text.as_deref()==Some("Read the note")).expect("drawn link");
    let (x,y)=rt.find("notes.md").expect("the drawn link hit box");
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    started.recv_timeout(Duration::from_secs(30)).expect("the actual link's read is held");
    let old=rt.state.beside.as_ref().unwrap();
    let new=BesideState {mission_id:old.mission_id.clone(),title:old.title.clone(),owner_name:old.owner_name.clone(),
        items:old.items.clone(),metas:old.metas.clone(),..Default::default()};
    let (x,y)=rt.find("beside-close").expect("real close button");
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    assert!(rt.state.beside.is_none());
    rt.update(|s,_|s.beside=Some(new));
    release.send(()).unwrap();
    crate::reply_actions::wait_for_file_open_test(&mut rt.state);
    assert!(rt.state.file_view.is_none(),"the previous visit's file answer never takes the new pane");
    assert!(rt.state.beside.is_some());
}

/// Native cloud headers intentionally record the local source workspace,
/// not the remote disk. A missing carry receipt gives no authority to read it.
#[test]
fn beside_cloud_source_is_not_a_local_file_without_a_carry_receipt() {
    let mut record=Record::new();
    let folder=record.dir.join("source");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("notes.md"),"Local source, not the cloud result.").unwrap();
    record.lines[0]["metadata"]["command"]=json!({"cwd":folder});
    record.lines[0]["metadata"]["cloudComputer"]=json!(true);
    record.says("[Read the note](notes.md)",true);
    record.event("run.completed",json!({}));
    let (mut rt,woke)=window(&record);
    landed(&mut rt,&woke);
    rt.settle_all();rt.frame(0.016);
    let _link=rt.elements().into_iter().find(|e|!e.exiting&&e.text.as_deref()==Some("Read the note")).expect("drawn link");
    rt.state.file_open_hold=Some(Box::new(|| panic!("a missing cloud carry receipt cannot start a local read")));
    let (x,y)=rt.find("notes.md").expect("the drawn link hit box");
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    assert!(rt.state.file_open_hold.is_some(),"no read was requested");
    assert!(rt.state.file_view.is_none());
}

#[test]
fn beside_finished_files_card_opens_its_own_working_copy() {
    let mut record=Record::new();
    let folder=record.dir.join("copy");
    let middle=record.dir.join("middle");
    std::fs::create_dir(&folder).unwrap();std::fs::create_dir(&middle).unwrap();
    std::fs::write(folder.join("notes.md"),"Only the side copy.").unwrap();
    std::fs::write(middle.join("notes.md"),"Not the side copy.").unwrap();
    record.lines[0]["metadata"]["command"]=json!({"cwd":folder});
    record.event("tool.started",json!({"itemId":"edit","name":"Edit","command":"notes.md","toolKind":"file_change"}));
    record.event("tool.completed",json!({"itemId":"edit","name":"Edit","command":"notes.md","toolKind":"file_change",
        "patch":{"text":"diff --git a/notes.md b/notes.md\n--- a/notes.md\n+++ b/notes.md\n@@ -1 +1 @@\n-before\n+after\n","truncated":false,"added":1,"removed":1}}));
    record.says("Changed the note.",true);
    record.event("run.completed",json!({}));
    let (mut rt,woke)=window(&record);
    rt.state.teammates[0].folder=Some(middle.to_string_lossy().into_owned());
    landed(&mut rt,&woke);
    rt.settle_all();rt.frame(0.016);
    let open=rt.elements().into_iter().find(|e|!e.exiting&&e.role=="button"&&e.label.as_deref()==Some("Open notes.md")
        && e.key.as_deref().is_some_and(|key|key.contains("/foot/"))).expect("actual finished file card's Open");
    let [x,y,w,h]=open.visible;
    assert!(w>0.&&h>0.,"the named Open is visible");
    let (x,y)=(x+w/2.,y+h/2.);
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    crate::reply_actions::wait_for_file_open_test(&mut rt.state);
    let (target,body)=rt.state.file_view.as_ref().expect("the file card opened its viewer");
    assert_eq!(target.path,"notes.md");
    assert_eq!(body.as_deref(),Ok("Only the side copy."));
    assert_eq!(rt.state.file_view_folder.as_ref().unwrap().canonicalize().unwrap(),folder.canonicalize().unwrap());
}

#[test]
fn beside_finished_files_card_cannot_act_after_its_exact_receipt_changed() {
    let mut record=Record::new();
    let folder=record.dir.join("copy");
    let middle=record.dir.join("middle");
    std::fs::create_dir(&folder).unwrap();std::fs::create_dir(&middle).unwrap();
    std::fs::write(folder.join("notes.md"),"Only the side copy.").unwrap();
    std::fs::write(middle.join("notes.md"),"Not the side copy.").unwrap();
    record.lines[0]["metadata"]["command"]=json!({"cwd":folder});
    record.event("tool.started",json!({"itemId":"edit","name":"Edit","command":"notes.md","toolKind":"file_change"}));
    record.event("tool.completed",json!({"itemId":"edit","name":"Edit","command":"notes.md","toolKind":"file_change",
        "patch":{"text":"diff --git a/notes.md b/notes.md\n--- a/notes.md\n+++ b/notes.md\n@@ -1 +1 @@\n-before\n+after\n","truncated":false,"added":1,"removed":1}}));
    record.says("Changed the note.",true);
    record.event("run.completed",json!({}));
    let (mut rt,woke)=window(&record);
    rt.state.teammates[0].folder=Some(middle.to_string_lossy().into_owned());
    landed(&mut rt,&woke);
    rt.settle_all();rt.frame(0.016);
    let open=rt.elements().into_iter().find(|e|!e.exiting&&e.role=="button"&&e.label.as_deref()==Some("Open notes.md")
        && e.key.as_deref().is_some_and(|key|key.contains("/foot/"))).expect("actual finished file card's Open");
    let [x,y,w,h]=open.visible;
    assert!(w>0.&&h>0.,"the named Open is visible");
    let (x,y)=(x+w/2.,y+h/2.);
    // The pointer's held surface still has the old file row, but its
    // authoritative ledger slice was replaced by a newly landed read.
    rt.pointer_down(x,y);
    rt.state.beside.as_mut().unwrap().items.retain(|i|!matches!(i,ledger::Item::Tool{..}));
    rt.state.file_open_hold=Some(Box::new(||panic!("stale file card started a read")));
    rt.pointer_up(x,y);rt.frame(0.016);
    assert!(rt.state.file_open_hold.is_some(),"the held old file row must not start a worker");
    assert!(rt.state.file_view.is_none());
}

#[test]
fn beside_live_plan_opens_its_own_steps_without_a_middle_plan_change() {
    let mut record=Record::new();
    record.event("plan.updated",json!({"plan":{"plan":[{"step":"Find the cause","status":"completed"},{"step":"Fix the note","status":"in_progress"},{"step":"Check the result","status":"pending"}]}}));
    let (mut rt,woke)=window(&record);
    landed(&mut rt,&woke);
    rt.settle_all();rt.frame(0.016);
    let button=rt.elements().into_iter().find(|e|!e.exiting&&e.label.as_deref()==Some("Show the plan, step 2 of 3")).expect("side live plan button");
    let [x,y,w,h]=button.visible;
    assert!(w>0.&&h>0.,"the plan control is visible");
    let (x,y)=(x+w/2.,y+h/2.);
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.02);
    let card=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some("live-plan-card")).expect("actual plan card");
    assert!(rt.elements().iter().any(|e|e.path.starts_with(&card.path)&&e.label.as_deref()==Some("Fix the note")));
    assert!(!rt.state.activity_open.keys().any(|key|key.starts_with("live-plan/")),"main's live-plan state is untouched");
}

#[test]
fn beside_reads_its_own_peer_links_and_opens_only_its_peer_fold() {
    let mut record=Record::new();
    for n in 0..3{
        record.lines.push(json!({"schemaVersion":27,"recordType":"mission.peer","ledgerSequence":n+3,"link":{"direction":"received","messageId":format!("made-up-{n}"),
            "peerTeammateId":"tm_peer","occurredAt":"2026-12-10T20:00:00Z"}}));
    }
    record.says("A note for them.",true);
    record.event("run.completed",json!({}));
    let (mut rt,woke)=window(&record);
    landed(&mut rt,&woke);
    rt.settle_all();rt.frame(0.016);
    let toggle=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref().is_some_and(|key|key.starts_with("peer-toggle-beside/"))).expect("peer card from the side record");
    assert_eq!(toggle.expanded,Some(false));
    rt.state.peer_thread_open.insert(format!("{ID}:tm_peer"),false);
    let [x,y,w,h]=toggle.visible;
    assert!(w>0.&&h>0.,"the peer fold is visible");
    let (x,y)=(x+w/2.,y+h/2.);
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some("This message is no longer in the workroom.")));
    assert_eq!(rt.state.peer_thread_open.get(&format!("{ID}:tm_peer")),Some(&false));
}
