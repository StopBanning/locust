use super::*;
use locust_core::ledger::{PeerLink, Summary};
use locust_core::ledger_write::LedgerWriter;
use locust_core::room_store::NewPostInput;
use locust_core::store::Store;
use rune::{Env, Runtime};
use serde_json::json;
use std::path::PathBuf;

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_store() -> (TempDir, Store) {
    let root = std::env::temp_dir().join(format!(
        "locust-room-relayed-{}",
        locust_core::invariants::unique_nanos()
    ));
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    (TempDir(root), store)
}

fn write_reply_ledger(store: &Store, mission_id: &str, answer: &str) {
    let mut writer =
        LedgerWriter::create(store, mission_id, "Tabs or spaces?", "composer-2.5", "cursor")
            .unwrap();
    writer
        .append("run.started", json!({"runtimeThreadId": mission_id}), Some(mission_id))
        .unwrap();
    writer
        .append(
            "message.delta",
            json!({"itemId": "msg_1", "text": answer, "operation": "replace", "final": true}),
            Some(mission_id),
        )
        .unwrap();
    writer
        .append("run.completed", json!({}), Some(mission_id))
        .unwrap();
}

fn teammate(id: &str, name: &str) -> Teammate {
    Teammate {
        id: id.into(),
        name: name.into(),
        role: "Engineer".into(),
        runtime: Some("cursor".into()),
        model: Some("composer-2.5".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    }
}

#[test]
fn room_snapshot_loads_relayed_reply_transcripts_across_peer_links() {
    let (_tmp, store) = temp_store();
    let room = room_store::create(
        &store,
        "Style",
        &["tm_wren".to_owned(), "tm_gem".to_owned()],
    )
    .unwrap();
    room_store::add_post(
        &store,
        &room.room_id,
        NewPostInput {
            text: "Tabs or spaces?".into(),
            missions: BTreeMap::from([
                ("tm_wren".into(), "m_wren1".into()),
                ("tm_gem".into(), "m_gem1".into()),
            ]),
            queued: Vec::new(),
            refused: BTreeMap::new(),
            to: Vec::new(),
        },
    )
    .unwrap();

    write_reply_ledger(&store, "m_wren1", "Tabs.");
    write_reply_ledger(&store, "m_gem1", "Until a line wraps.");
    write_reply_ledger(&store, "m_wren2", "Do not align past the indent.");
    write_reply_ledger(&store, "m_gem2", "Formatters emit spaces.");

    let mut s = State::default();
    s.teammates = vec![teammate("tm_wren", "Wren"), teammate("tm_gem", "Gem")];
    s.relay_hop_cap = 6;
    for (mid, owner, at, hop, links) in [
        ("m_wren1", "tm_wren", "2026-09-11T10:00:01.000Z", None, &["wm_1"][..]),
        ("m_gem1", "tm_gem", "2026-09-11T10:00:02.000Z", None, &["wm_1", "wm_2"][..]),
        ("m_wren2", "tm_wren", "2026-09-11T10:00:03.000Z", Some(3), &["wm_2", "wm_3"][..]),
        ("m_gem2", "tm_gem", "2026-09-11T10:00:04.000Z", Some(4), &["wm_3"][..]),
    ] {
        s.mission_owners.insert(mid.into(), owner.into());
        s.ledger_summaries.insert(
            mid.into(),
            Summary {
                mission_id: mid.into(),
                runtime: "cursor".into(),
                model: "composer-2.5".into(),
                created_at: at.into(),
                started_by_hop: hop,
                peer_links: links
                    .iter()
                    .map(|msg| PeerLink {
                        message_id: (*msg).into(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            },
        );
    }

    let peer_links = peer_links_from_state(&s);
    let snap = load_snapshot_for(&store, &[], &peer_links).unwrap();
    assert_eq!(
        snap.transcripts.get("m_wren2").map(|t| t.answer_text.as_str()),
        Some("Do not align past the indent."),
        "relayed reply reachable by peer_links must have its transcript loaded"
    );
    assert_eq!(
        snap.transcripts.get("m_gem2").map(|t| t.answer_text.as_str()),
        Some("Formatters emit spaces."),
        "multi-hop relayed reply reachable by peer_links must have its transcript loaded"
    );

    s.rooms.rooms = snap.rooms;
    s.rooms.transcripts = snap.transcripts;
    crate::pages::show(&mut s, crate::pages::Page::Rooms);
    s.rooms.active = RoomView::Room(room.room_id);
    let mut rt = Runtime::new(
        s,
        |s, _| view(s, &Palette::new(true)),
        (1100.0, 900.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let words: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect();
    assert!(
        words.iter().any(|w| w.contains("Do not align past the indent.")),
        "rendered exchange must show Wren's relayed reply: {words:?}"
    );
    assert!(
        words.iter().any(|w| w.contains("Formatters emit spaces.")),
        "rendered exchange must show Gem's multi-hop relayed reply: {words:?}"
    );
    assert!(
        !words.iter().any(|w| w.contains("ended without a reply")),
        "relayed replies with loaded transcripts must not render as silent turns: {words:?}"
    );
}

/// Electron App.tsx:4559 and 4608 (`turnText`): "a turn is everything it said". Its first message had been replaced by
/// its last the moment the turn finished (0.89.0).
#[test]
fn a_room_shows_everything_a_teammate_said_in_a_turn_without_the_blocks_shown_elsewhere() {
    let (_tmp, store) = temp_store();
    let room = room_store::create(&store, "Style", &["tm_wren".to_owned()]).unwrap();
    room_store::add_post(&store, &room.room_id, NewPostInput {
        text: "Tabs or spaces?".into(), missions: BTreeMap::from([("tm_wren".into(), "m_wren1".into())]),
        queued: Vec::new(), refused: BTreeMap::new(), to: Vec::new(),
    }).unwrap();
    let mut writer = LedgerWriter::create(&store, "m_wren1", "Tabs or spaces?", "composer-2.5", "cursor").unwrap();
    writer.append("run.started", json!({"runtimeThreadId": "m_wren1"}), Some("m_wren1")).unwrap();
    for (id, text) in [
        ("msg_1", "I read the style guide first."),
        ("msg_2", "Tabs.\n\n<locust-memory>\nThe repo uses tabs.\n</locust-memory>"),
        ("msg_3", "<locust-share to=\"Gem\">\nTabs it is.\n</locust-share>"),
    ] {
        writer.append("message.delta", json!({"itemId": id, "text": text, "operation": "replace", "final": true}), Some("m_wren1")).unwrap();
    }
    writer.append("run.completed", json!({}), Some("m_wren1")).unwrap();

    let mut s = State::default();
    s.teammates = vec![teammate("tm_wren", "Wren")];
    s.mission_owners.insert("m_wren1".into(), "tm_wren".into());
    let snap = load_snapshot_for(&store, &[], &[]).unwrap();
    assert_eq!(snap.transcripts["m_wren1"].answer_text, "I read the style guide first.\n\nTabs.");
    s.rooms.rooms = snap.rooms;
    s.rooms.transcripts = snap.transcripts;
    crate::pages::show(&mut s, crate::pages::Page::Rooms);
    s.rooms.active = RoomView::Room(room.room_id);
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1100.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let words: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    for said in ["I read the style guide first.", "Tabs."] {
        assert!(words.iter().any(|w| w.contains(said)), "{said}: {words:?}");
    }
    assert!(!words.iter().any(|w| w.contains("locust-") || w.contains("Tabs it is.")), "{words:?}");
}

// RoomScreen.tsx:1308–1315: a room lays out the same held thread items,
// without another composer or another member's file authority.
fn room_work_fixture() -> (TempDir,Store,String,String,Vec<Teammate>,RoomsSnapshot,PathBuf) {
    let (temp,store)=temp_store();
    let roster=(0..6).map(|i|teammate(&format!("tm_{i}"),&format!("Teammate {i}"))).collect::<Vec<_>>();
    let ids=roster.iter().map(|t|t.id.clone()).collect::<Vec<_>>();
    let room=room_store::create(&store,"Work",&ids).unwrap();
    let missions=(0..6).map(|i|(format!("tm_{i}"),format!("m_room_{i}"))).collect();
    room_store::add_post(&store,&room.room_id,NewPostInput{
        text:"Compare the designs.".into(),missions,queued:vec![],refused:BTreeMap::new(),to:vec![],
    }).unwrap();
    let mut live=vec![];
    for i in 0..6 {
        let folder=temp.0.join(format!("answer-{i}"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("shared.txt"),format!("Only answer {i} owns this file.")).unwrap();
        let folder=folder.canonicalize().unwrap();
        let mid=format!("m_room_{i}");
        let mut writer=LedgerWriter::create_runtime_with(&store,&mid,"Compare the designs.","gpt","fixture","codex",&[],None,
            &json!({"cwd":folder.to_string_lossy()})).unwrap();
        writer.append("run.started",json!({"runtimeThreadId":mid}),Some(&mid)).unwrap();
        writer.append("message.delta",json!({"itemId":"first","text":format!("Answer {i} begins. [Read the receipt](shared.txt)\n\n<locust-file>\nshared.txt :: receipt\n</locust-file>"),"operation":"replace","final":true}),Some(&mid)).unwrap();
        writer.append("tool.started",json!({"itemId":"read","toolKind":"shell","name":"Bash","command":"printf fixture","phase":"started","arguments":{"command":"printf fixture"}}),Some(&mid)).unwrap();
        writer.append("tool.completed",json!({"itemId":"read","toolKind":"shell","name":"Bash","command":"printf fixture","phase":"completed","output":"fixture output","exitCode":0}),Some(&mid)).unwrap();
        writer.append("plan.updated",json!({"itemId":"plan","plan":[{"content":format!("Review plan {i}"),"status":"completed"},{"content":"One more step","status":"pending"}]}),Some(&mid)).unwrap();
        let last=format!("Answer {i} ends. {}", "This deliberately long paragraph is part of the whole reply. ".repeat(8));
        writer.append("message.delta",json!({"itemId":"last","text":last,"operation":"replace","final":i!=5}),Some(&mid)).unwrap();
        if i==5 {live.push(mid);}else{writer.append("run.completed",json!({}),Some(&mid)).unwrap();}
    }
    let snapshot=load_snapshot_for(&store,&live,&[]).unwrap();
    let post=snapshot.rooms[0].posts[0].post_id.clone();
    let first=temp.0.join("answer-0").canonicalize().unwrap();
    (temp,store,room.room_id,post,roster,snapshot,first)
}

#[inline(never)]
fn room_work_window(store:&Store,id:&str,roster:&[Teammate],snapshot:&RoomsSnapshot,dark:bool,size:(f32,f32),columns:bool)->Box<Runtime<State>>{
    let mut s=State::default();
    s.data=Some(store.clone());
    s.teammates=roster.to_vec();
    crate::pages::show(&mut s,crate::pages::Page::Rooms);
    s.rooms.active=RoomView::Room(id.to_owned());
    s.rooms.side_by_side=columns;
    s.home.folder_path=Some(store.root().to_string_lossy().into_owned()); // NOT the answer folder
    let question=locust_core::approval::Request{
        approval_id:"q_room".into(),mission_id:"m_room_5".into(),runtime:"codex".into(),
        kind:locust_core::approval::Kind::Question,summary:"One room question".into(),detail:String::new(),
        cwd:None,requested_at:String::new(),always_covers:None,always_key:None,data_sent_says:None,
        reversible_says:None,patch:None,claude_input:None,skippable:false,answer_in:None,
        questions:vec![locust_core::approval::Question{id:"room_q".into(),question:"Which design should this member use?".into(),
            options:vec![locust_core::approval::QuestionOption{label:"Design A".into(),description:None}],..Default::default()}],
    };
    let mut other=question.clone();other.mission_id="foreign_mission".into();other.summary="An unrelated question".into();
    let mut presentation=locust_core::engine_api::PresentationReads::default();
    presentation.waiting=vec![question,other];s.engine_presentation=Some(std::sync::Arc::new(presentation));

    apply_snapshot(&mut s,snapshot.clone());
    let mut rt=Box::new(Runtime::with_text(s,|s,cx|view(s,&Palette::new(cx.system_dark())),size,Env::new(dark,1.0),
        rune::text::TextSystem::new(crate::look::BASE_FONTS,crate::look::FAMILIES)));
    rt.frame(0.0);
    rt.update(|_,tx|tx.scroll_to_instant("room-thread-scroll",0.0,0.0));
    rt.frame(0.016);
    rt
}

#[test]
fn job235_room_six_long_answers_draw_shared_work_in_record_order() {
    let (_temp,store,id,post,roster,snapshot,_first)=room_work_fixture();
    assert_eq!(snapshot.records.len(),6,"the existing room reader carries each mission's items");
    for dark in [true,false] {
        for size in [(1120.0,720.0),(1440.0,900.0)] {
            for columns in [false,true] {
                let rt=room_work_window(&store,&id,&roster,&snapshot,dark,size,columns);
                let els=rt.elements();
                for i in 0..6 {
                    let key=format!("room-answer-items-{post}-tm_{i}");
                    let body=els.iter().find(|e|e.key.as_deref()==Some(key.as_str())).expect("each room answer uses its item renderer");
                    let inside=els.iter().filter(|e|e.path.starts_with(&format!("{}/",body.path))).collect::<Vec<_>>();
                    let first=inside.iter().find(|e|e.text.as_deref().is_some_and(|w|w.starts_with(&format!("Answer {i} begins.")))).expect("first speech");
                    let last=inside.iter().find(|e|e.text.as_deref().is_some_and(|w|w.starts_with(&format!("Answer {i} ends.")))).expect("last speech remains separate");
                    let fold=inside.iter().find(|e|e.key.as_deref().is_some_and(|k|k.starts_with("fold/room/")&&k.contains("/group/"))).expect("shared step fold");
                    assert!(first.rect[1]<fold.rect[1]&&fold.rect[1]<last.rect[1],"work is between the two spoken items");
                    assert!(inside.iter().any(|e|e.text.as_deref()==Some(format!("Review plan {i}").as_str())),"actual plan steps are not discarded");
                    assert!(last.rect[3]>first.rect[3],"long prose is not clamped");
                    assert!(last.rect[0]>=body.rect[0]-1.0&&last.rect[0]+last.rect[2]<=body.rect[0]+body.rect[2]+1.0,"the whole reply respects its own answer's width");
                    let actual_question=inside.iter().any(|e|e.text.as_deref()==Some("Which design should this member use?"));
                    assert_eq!(actual_question,i==5,"the waiting question belongs only to its living answer");
                    assert!(!inside.iter().any(|e|e.text.as_deref()==Some("An unrelated question")||e.role=="radio"),"no other question or answer action");
                    assert_eq!(inside.iter().any(|e|e.key.as_deref().is_some_and(|key|key.ends_with("/live"))),i==5,"only the running turn has a live line");

                }
            }
        }
    }
}

#[test]
fn job235_room_steps_and_file_press_use_only_the_answer_owner() {
    let (_temp,store,id,post,roster,snapshot,first)=room_work_fixture();
    let mut rt=room_work_window(&store,&id,&roster,&snapshot,true,(1440.0,900.0),false);
    let scope=format!("room/{id}/{post}/tm_0/m_room_0");
    let group_prefix=format!("fold/{scope}/group/");
    let (sent,received)=std::sync::mpsc::channel();
    let _standin=crate::handed_files::test_file_action(None,std::sync::Arc::new(move |path| {
        sent.send(path.to_owned()).unwrap();
        Err("made up reveal refusal".into())
    }));
    let own=rt.elements().into_iter().find(|e|e.key.as_deref()==Some(format!("room-answer-items-{post}-tm_0").as_str())).unwrap();
    // The fold's real key contains its normalized activity identity, not the
    // raw writer's fixture spelling; press its mounted drawn seat.
    let group=rt.elements().into_iter().find(|e|e.role=="button"&&e.key.as_deref().is_some_and(|k|k.starts_with(&group_prefix))
        && e.path.starts_with(&format!("{}/",own.path))).expect("the actual shared fold in the first answer");
    let group_key=group.key.as_deref().unwrap().strip_prefix("fold/").unwrap().to_owned();
    let pane=rt.elements().into_iter().find(|e|e.key.as_deref()==Some("room-thread-scroll")).unwrap();
    if group.visible[3]+1.0<group.rect[3] || group.rect[1]<pane.rect[1]+38.0 {
        let y=(group.rect[1]-pane.rect[1]-60.0).max(0.0);
        rt.update(|_,tx|tx.scroll_to_instant("room-thread-scroll",0.0,y));rt.frame(0.016);
    }
    let group=rt.elements().into_iter().find(|e|e.key.as_deref()==Some(format!("fold/{group_key}").as_str())).unwrap();
    let [x,y,w,h]=group.rect;
    rt.pointer_down(x+w/2.0,y+h/2.0);rt.pointer_up(x+w/2.0,y+h/2.0);rt.frame(0.016);
    assert!(rt.state.activity_open.get(&group_key).copied().unwrap_or(false));
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|w|w.contains("printf fixture"))),"the actual opened tool appears");
    assert!(!rt.state.activity_open.keys().any(|key|key.contains("/tm_1/")),"the other answer's own disclosure stays closed");
    rt.update(|_,tx|tx.scroll_to_instant("room-thread-scroll",0.0,0.0));rt.frame(0.016);
    let own=rt.elements().into_iter().find(|e|e.key.as_deref()==Some(format!("room-answer-items-{post}-tm_0").as_str())).unwrap();
    let show=rt.elements().into_iter().find(|e|e.role=="button"&&e.label.as_deref()==Some("Show shared.txt in the file manager")&&e.path.starts_with(&format!("{}/",own.path))).expect("actual checked Show, no viewer");
    let [x,y,w,h]=show.rect;
    rt.pointer_down(x+w/2.0,y+h/2.0);rt.pointer_up(x+w/2.0,y+h/2.0);rt.frame(0.016);
    assert_eq!(received.recv_timeout(std::time::Duration::from_secs(30)).unwrap(),first.join("shared.txt"));
    rt.update(|s,tx|crate::handed_files::wait_for_file_actions_test(s,tx));
    rt.frame(0.016);
    assert!(rt.state.file_view.is_none(),"Electron RoomScreen has no OpenFile callback");
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("made up reveal refusal")&&e.path.starts_with(&own.path)),"the actual refused Show says why within its own answer");
    let clipboard=rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let copy=rt.elements().into_iter().find(|e|e.role=="button"&&e.label.as_deref()==Some("Copy shared.txt")&&e.path.starts_with(&format!("{}/",own.path))).expect("the same answer's Copy");
    let [x,y,w,h]=copy.rect;
    rt.pointer_down(x+w/2.0,y+h/2.0);rt.pointer_up(x+w/2.0,y+h/2.0);rt.frame(0.016);
    rt.update(|s,tx|crate::handed_files::wait_for_file_actions_test(s,tx));
    let (send,answer)=std::sync::mpsc::channel();
    rt.update(|_,tx|tx.read_clipboard(move |_:&mut State,content,_|{send.send(content.text().to_owned()).unwrap();}));
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    let copied=loop{
        rt.frame(0.016);
        if let Ok(words)=answer.try_recv(){break words;}
        assert!(std::time::Instant::now()<until,"the ordered clipboard answer never landed");
        std::thread::yield_now();
    };
    assert_eq!(copied,"Only answer 0 owns this file.");
    assert!(received.try_recv().is_err(),"Copy never also calls Show");
}

#[test]
fn job235_room_file_link_with_unknown_receipt_never_falls_back_to_current_folder(){
    let (_temp,store,id,post,roster,mut snapshot,_first)=room_work_fixture();
    snapshot.records.get_mut("m_room_0").unwrap().meta=None;
    std::fs::write(store.root().join("shared.txt"),"unrelated current file").unwrap();
    let mut rt=room_work_window(&store,&id,&roster,&snapshot,true,(1440.0,900.0),false);
    let own=rt.elements().into_iter().find(|e|e.key.as_deref()==Some(format!("room-answer-items-{post}-tm_0").as_str())).unwrap();
    let pill=rt.elements().into_iter().find(|e|e.key.as_deref().is_some_and(|k|k.starts_with("handed-file-room/") && !k.contains("-copy-")&&!k.contains("-save-"))&&e.path.starts_with(&format!("{}/",own.path))).expect("named handed file stays visible");
    assert_ne!(pill.role,"button","an unknown folder grants no Show");
    assert!(!rt.elements().iter().any(|e|e.path.starts_with(&format!("{}/",own.path))&&e.label.as_deref().is_some_and(|l|l.starts_with("Show shared.txt")||l.starts_with("Save a copy of shared.txt")||l.starts_with("Copy shared.txt"))));
    let link=rt.elements().into_iter().find(|e|e.role=="link"&&e.key.as_deref()==Some("shared.txt")&&e.path.starts_with(&format!("{}/",own.path))).unwrap();
    let [x,y,w,h]=link.rect;
    rt.pointer_down(x+w/2.0,y+h/2.0);rt.pointer_up(x+w/2.0,y+h/2.0);rt.frame(0.016);
    assert!(rt.state.file_view.is_none(),"no viewer for a room's file link");
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|w|w.contains(locust_core::published_links::NOT_OPENED))),"the visible inline refusal uses Electron's words");
}

#[test]
fn job235_room_file_read_that_returns_after_leaving_does_not_land(){
    use std::time::Duration;
    let (_temp,store,id,post,roster,snapshot,_)=room_work_fixture();
    let mut rt=room_work_window(&store,&id,&roster,&snapshot,true,(1440.0,900.0),false);
    let (entered,wait_entered)=std::sync::mpsc::channel();
    let (release,wait_release)=std::sync::mpsc::channel();
    let wait_release=std::sync::Mutex::new(wait_release);
    let _standin=crate::handed_files::test_file_action(Some(std::sync::Arc::new(move || {
        entered.send(()).unwrap();
        wait_release.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
    })),std::sync::Arc::new(|_|Err("made up late reveal refusal".into())));
    let own=rt.elements().into_iter().find(|e|e.key.as_deref()==Some(format!("room-answer-items-{post}-tm_0").as_str())).unwrap();
    let show=rt.elements().into_iter().find(|e|e.role=="button"&&e.label.as_deref()==Some("Show shared.txt in the file manager")&&e.path.starts_with(&format!("{}/",own.path))).unwrap();
    let [x,y,w,h]=show.rect;
    rt.pointer_down(x+w/2.0,y+h/2.0);rt.pointer_up(x+w/2.0,y+h/2.0);rt.frame(0.016);
    wait_entered.recv_timeout(Duration::from_secs(30)).expect("the real room Show worker is held");
    // The room list is still present, but this answer is no longer active.
    rt.update(|s,_|s.rooms.active=RoomView::List);
    rt.frame(0.016);
    release.send(()).unwrap();
    rt.update(|s,tx|crate::handed_files::wait_for_file_actions_test(s,tx));
    assert!(rt.state.handed_file_refusal.is_none(),"a refusal from the old room never lands on the new surface");
}

/// Two reads at once: the one that lands last wins by its number, so the higher number must have read the newer file.
#[test]
fn a_later_numbered_read_of_the_rooms_never_holds_an_older_file() {
    let (_tmp, store) = temp_store();
    let room = room_store::create(&store, "0", &["tm_wren".into(), "tm_gem".into()]).unwrap();
    let (order, done) = (std::sync::Mutex::new(0), std::sync::atomic::AtomicBool::new(false));
    let mut read: Vec<(u64, u32)> = std::thread::scope(|scope| {
        let readers: Vec<_> = (0..4).map(|_| scope.spawn(|| {
            let mut read = Vec::new();
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                let snap = load_snapshot_checked_for(&store, &[], Some(&order), || Ok(Vec::new())).unwrap();
                read.push((snap.read_order.unwrap(), snap.rooms[0].name.parse().unwrap()));
            }
            read
        })).collect();
        for n in 1..=150 { room_store::rename(&store, &room.room_id, &n.to_string()).unwrap(); }
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        readers.into_iter().flat_map(|reader| reader.join().unwrap()).collect()
    });
    read.sort();
    assert!(read.len() > 20, "{}", read.len());
    assert!(read.windows(2).all(|two| two[0].1 <= two[1].1), "{read:?}");
}
