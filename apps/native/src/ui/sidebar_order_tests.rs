//! Electron's `the-flat-sidebar.test.ts`, case by case, on the sidebar the window draws: the order the list claims
//! (newest first, a live one above, no age last, the rail flyout's order, uncapped, the given rows left alone, a
//! comparator that does not reshuffle), who a row belongs to (`row_owner`), and the sentence above a narrowed list.
use super::*;
use rune::{Env, Runtime};

fn mate(id: &str, name: &str) -> Teammate {
    Teammate { id: id.into(), name: name.into(), role: "Custom".into(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: None }
}

fn conv(id: &str, phase: &str, at: Option<&str>, teammate: &str) -> ConversationRow {
    ConversationRow {
        id: id.into(),
        title: format!("Conversation {id}"),
        teammate: teammate.into(),
        started_by: "native".into(),
        state: phase.into(),
        updated: at.unwrap_or_default().into(),
    }
}

fn state(teammates: Vec<Teammate>, recent: Vec<ConversationRow>) -> State {
    let mut s = State::default();
    s.demo = true;
    s.teammates = teammates;
    s.recent = recent;
    s
}

fn draw(s: State) -> Box<Runtime<State>> {
    let mut rt = Box::new(Runtime::new(s, |s, _| sidebar(s, &Palette::new(true)), (crate::window_glass::SIDEBAR_WIDTH, 8000.0), Env::new(true, 1.0)));
    rt.frame(0.0);
    rt
}

/// The ids of the rows with this key prefix, top to bottom.
fn order(rt: &Runtime<State>, prefix: &str) -> Vec<String> {
    let mut found: Vec<(f32, String)> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key.and_then(|k| k.strip_prefix(prefix).map(str::to_owned)).map(|id| (e.rect[1], id)))
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.dedup_by(|a, b| a.1 == b.1);
    found.into_iter().map(|(_, id)| id).collect()
}

fn listed(recent: Vec<ConversationRow>) -> Vec<String> {
    order(&draw(state(vec![], recent)), "recent-")
}

// --- the order the list claims ----------------------------------------------------------------------------------

#[test]
fn puts_the_newest_first() {
    // case: puts the newest first
    let shown = listed(vec![
        conv("old", "completed", Some("2026-09-10T00:00:00.000Z"), ""),
        conv("new", "completed", Some("2026-09-15T00:00:00.000Z"), ""),
        conv("mid", "completed", Some("2026-09-12T00:00:00.000Z"), ""),
    ]);
    assert_eq!(shown, ["new", "mid", "old"]);
}

#[test]
fn puts_a_live_conversation_above_a_newer_finished_one() {
    // case: puts a live conversation above a newer finished one
    let shown = listed(vec![
        conv("newer", "completed", Some("2026-09-15T12:00:00.000Z"), ""),
        conv("live", "running", Some("2026-09-15T09:00:00.000Z"), ""),
    ]);
    assert_eq!(shown, ["live", "newer"]);
}

#[test]
fn sorts_a_row_with_no_timestamp_last_not_first() {
    // case: sorts a row with no timestamp last, not first
    let shown = listed(vec![conv("unknown", "completed", None, ""), conv("known", "completed", Some("2026-09-01T00:00:00.000Z"), "")]);
    assert_eq!(shown, ["known", "unknown"]);
}

#[test]
fn is_the_same_order_the_rail_flyout_uses() {
    // case: is the same order the rail flyout uses
    let recent = vec![
        conv("a", "completed", Some("2026-09-11T00:00:00.000Z"), "Wren"),
        conv("b", "running", Some("2026-09-01T00:00:00.000Z"), "Wren"),
        conv("c", "completed", Some("2026-09-14T00:00:00.000Z"), "Wren"),
    ];
    let sidebar_order = order(&draw(state(vec![mate("tm_wren", "Wren")], recent.clone())), "recent-");
    let mut s = state(vec![mate("tm_wren", "Wren")], recent);
    s.rail_open = Some("tm_wren".into());
    let mut rt = Runtime::new(s, |s, _| crate::rail::flyout(s, &Palette::new(true), 0.0).expect("the flyout is open"), (360.0, 1200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let rail_order = order(&rt, "rail-row-");
    assert_eq!(rail_order, ["b", "c", "a"]);
    assert_eq!(rail_order, sidebar_order);
}

#[test]
fn does_not_cap_the_list_because_the_sidebar_is_not_a_popover() {
    // case: does not cap the list, because the sidebar is not a popover
    let many = (0..40).map(|i| conv(&format!("m{i}"), "completed", None, "")).collect();
    assert_eq!(listed(many).len(), 40);
}

#[test]
fn leaves_the_rows_it_was_given_alone() {
    // case: leaves the rows it was given alone
    let rt = draw(state(vec![], vec![conv("b", "completed", None, ""), conv("a", "completed", Some("2026-09-14T00:00:00.000Z"), "")]));
    assert_eq!(order(&rt, "recent-"), ["a", "b"], "the list is ordered");
    assert_eq!(rt.state.recent[0].id, "b", "the rows the window holds are not");
}

#[test]
fn is_antisymmetric_so_the_list_does_not_reshuffle_between_renders() {
    // case: is antisymmetric, so the list does not reshuffle between renders
    use std::cmp::Ordering;
    let s = state(vec![], vec![conv("x", "completed", Some("2026-09-14T00:00:00.000Z"), ""), conv("y", "completed", Some("2026-09-10T00:00:00.000Z"), "")]);
    let rows = recent_as_missions(&s);
    let newer = rows.iter().find(|m| m.mission_id == "x").unwrap();
    let older = rows.iter().find(|m| m.mission_id == "y").unwrap();
    assert_eq!(crate::conversation_list::by_live_then_recent(newer, older), Ordering::Less);
    assert_eq!(crate::conversation_list::by_live_then_recent(older, newer), Ordering::Greater);
    assert_eq!(crate::conversation_list::by_live_then_recent(newer, newer), Ordering::Equal);
    // Two rows it cannot separate keep their places from one render to the next.
    let mut rt = draw(state(vec![], vec![conv("p", "completed", None, ""), conv("q", "completed", None, ""), conv("r", "completed", Some("2026-09-14T00:00:00.000Z"), "")]));
    let first = order(&rt, "recent-");
    rt.frame(0.5);
    assert_eq!(order(&rt, "recent-"), first);
    assert_eq!(first, ["r", "p", "q"]);
}

// --- who a conversation belongs to ------------------------------------------------------------------------------

#[test]
fn asks_the_shell_first_and_the_host_second() {
    // case: asks the shell first and the host second
    let temp = std::env::temp_dir().join(format!("locust-sb-owner-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(temp.join("electron")).unwrap();
    std::fs::create_dir_all(temp.join("native")).unwrap();
    let store = crate::store::Store::new(temp.join("native"), temp.join("electron")).unwrap();
    store
        .save_json("teammates.json", &serde_json::json!({"schemaVersion": 1, "teammates": [], "missionOwners": {"m": "tm_host"}, "settings": {}}))
        .unwrap();
    let mut s = state(vec![], vec![conv("m", "completed", None, ""), conv("n", "completed", None, "")]);
    // The host supplied the owner snapshot when the list was read.
    s.mission_owners = locust_core::people::presentation_owners(&store).unwrap().0;
    s.data = Some(store);
    let rows = recent_as_missions(&s);
    let mut m = rows.iter().find(|r| r.mission_id == "m").unwrap().clone();
    // The host's record, when the shell knows nothing.
    assert_eq!(row_owner(&s, &m).as_deref(), Some("tm_host"));
    // The shell's own owner wins over it.
    m.owner_id = Some("tm_live".into());
    assert_eq!(row_owner(&s, &m).as_deref(), Some("tm_live"));
    // Neither knows: nobody.
    let n = rows.iter().find(|r| r.mission_id == "n").unwrap();
    assert_eq!(row_owner(&s, n), None);
    let _ = std::fs::remove_dir_all(&temp);
}

// --- the sentence above a narrowed list -------------------------------------------------------------------------

#[test]
fn counts_against_the_face_when_a_face_is_on_and_against_the_folder_when_only_search_is() {
    // case: counts against the face when a face is on, and against the folder when only search is
    let mut recent = vec![conv("a0", "completed", None, "Atlas")];
    recent[0].title = "Invoice totals".into();
    recent.extend((1..5).map(|i| conv(&format!("a{i}"), "completed", None, "Atlas")));
    recent.extend((0..15).map(|i| conv(&format!("o{i}"), "completed", None, "Sable")));
    recent[5].title = "Chase the invoice".into();
    recent[6].title = "invoice numbers".into();
    let said = |face: Option<&str>, query: &str| {
        let mut s = state(vec![mate("tm_atlas", "Atlas"), mate("tm_sable", "Sable")], recent.clone());
        s.sidebar_face_filter = face.map(Into::into);
        s.sidebar_query = TextEdit::new(query);
        let rt = draw(s);
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("sidebar-faces-clearsaid")).and_then(|e| e.text)
    };
    assert_eq!(said(Some("tm_atlas"), "").as_deref(), Some("Atlas — 5 of 5"));
    assert_eq!(said(Some("tm_atlas"), "invoice").as_deref(), Some("Atlas · \"invoice\" — 1 of 5"));
    assert_eq!(said(None, "invoice").as_deref(), Some("\"invoice\" — 3 of 20"));
    assert_eq!(said(None, "  "), None);
}


// App.tsx:1579–1586,8092–8095: the renderer draws from the last owner
// receipt even when another profile read is outstanding or refused.
#[test]
fn job216_sidebar_keeps_the_landed_owner_face_until_a_new_roster_receipt() {
    let (_dir, store) = crate::org::tests::temp_store();
    let root = serde_json::json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren"}],
        "missionOwners":{"m_held_owner":"tm_wren"}});
    store.save_json("teammates.json", &root).unwrap();
    let mut s = state(vec![mate("tm_wren", "Wren")], vec![conv("m_held_owner","completed",None,"")]);
    s.data = Some(store.clone());
    let (first, known) = crate::recent_owner_answer(Some(&store), Default::default());
    assert!(known);
    assert_eq!(first.1.get("m_held_owner").map(String::as_str), Some("Wren"));
    s.mission_owners = first.0.clone();
    let mut rt = draw(s);
    assert!(rt.find("conversation-owner-m_held_owner").is_some());
    std::fs::write(store.root().join("teammates.json"), b"not json").unwrap();
    let previous = first.clone();
    let (owner_answer, known) = crate::recent_owner_answer(Some(&store), previous);
    assert!(!known);
    assert_eq!(owner_answer, first, "unknown does not become empty");
    rt.update(move |s,_| s.mission_owners = owner_answer.0.clone());
    rt.frame(0.1);
    assert!(rt.find("conversation-owner-m_held_owner").is_some(),
        "the owner is not replaced with nobody when the disk is unreadable");
    let mut no_owner = root.clone();
    no_owner["missionOwners"] = serde_json::json!({});
    store.save_json("teammates.json", &no_owner).unwrap();
    let (cleared, known) = crate::recent_owner_answer(Some(&store), first);
    assert!(known);
    rt.update(move |s,_| { s.people_panel.team = root.clone(); s.mission_owners_known = true; s.mission_owners = cleared.0.clone(); });
    rt.frame(0.1);
    assert!(rt.find("conversation-nobody-m_held_owner").is_some(),
        "a real new answer with no owner can remove the face");
}


#[test]
fn job216_routine_step_words_use_the_landed_owner_instead_of_the_profile_file() {
    let (_dir, store) = crate::org::tests::temp_store();
    let profile = serde_json::json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren"}],
        "missionOwners":{"m_step_held":"tm_wren"}});
    store.save_json("teammates.json", &profile).unwrap();
    let mut s = state(vec![mate("tm_wren","Wren")], vec![conv("m_step_held","running",None,"")]);
    s.data = Some(store.clone());
    // A roster answer may know a newly assigned run before the history list does.
    s.people_panel.team = profile;
    s.org.routines.push(crate::org::RoutineName { id:"rt_held".into(),name:"Morning".into(),steps:3,..Default::default() });
    s.ledger_summaries.insert("m_step_held".into(), ledger::Summary { mission_id:"m_step_held".into(),
        running:true,started_by_kind:Some("routine".into()),started_by_routine:Some("rt_held".into()),
        started_by_step:Some(2),..Default::default() });
    std::fs::write(store.root().join("teammates.json"), b"not json").unwrap();
    let rt = draw(s);
    let text = rt.elements().into_iter().find(|e| e.key.as_deref()==Some("conversation-age-m_step_held")).and_then(|e|e.text);
    assert_eq!(text.as_deref(), Some("step 2 of 3"),
        "Sidebar.tsx runningStep reads the renderer's roster, not a second file read");
}

#[test]
fn job216_a_missing_import_is_empty_but_an_unreadable_import_is_unknown() {
    let (_dir, store)=crate::org::tests::temp_store();
    let own=serde_json::json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren"}],
        "missionOwners":{"m_own":"tm_wren","m_both":"tm_wren"}});
    store.save_json("teammates.json",&own).unwrap();
    let (without,known)=crate::recent_owner_answer(Some(&store),Default::default());
    assert!(known);
    assert_eq!(without.0.get("m_own").map(String::as_str),Some("tm_wren"));
    std::fs::create_dir_all(store.electron()).unwrap();
    let path=store.electron().join("teammates.json");
    std::fs::write(&path,serde_json::json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_else","name":"Else"}],
        "missionOwners":{"m_imported":"tm_else","m_both":"tm_else"}}).to_string()).unwrap();
    let (merged,known)=crate::recent_owner_answer(Some(&store),without);
    assert!(known);
    assert_eq!(merged.0.get("m_both").map(String::as_str),Some("tm_wren"));
    assert_eq!(merged.1.get("m_imported").map(String::as_str),Some("Else"));
    std::fs::write(&path,b"{bad source").unwrap();
    let (held,known)=crate::recent_owner_answer(Some(&store),merged.clone());
    assert!(!known);
    assert_eq!(held,merged,"a damaged import is not evidence its owners vanished");
    // A syntactically readable file from another schema, or a broken
    // owner map, is also unknown rather than an authoritative empty list.
    for invalid in [
        serde_json::json!({"schemaVersion":99,"teammates":[],"missionOwners":{}}),
        serde_json::json!({"schemaVersion":1,"teammates":[],"missionOwners":null}),
    ] {
        std::fs::write(&path,invalid.to_string()).unwrap();
        let (answer,known)=crate::recent_owner_answer(Some(&store),merged.clone());
        assert!(!known);
        assert_eq!(answer,merged);
    }
    let mut oversized = br#"{"schemaVersion":1,"teammates":[],"missionOwners":{}}"#.to_vec();
    oversized.resize(2 * 1024 * 1024 + 1,b' ');
    std::fs::write(&path,oversized).unwrap();
    assert_eq!(crate::recent_owner_answer(Some(&store),merged.clone()),(merged.clone(),false));
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert_eq!(crate::recent_owner_answer(Some(&store),merged.clone()),(merged.clone(),false));
    let mut s=state(vec![mate("tm_else","Else")],vec![conv("m_imported","completed",None,"")]);
    s.data=Some(store);
    s.mission_owners=held.0;
    let rt=draw(s);
    assert!(rt.find("conversation-owner-m_imported").is_some());
}


// An owner read refused after the person assigned its row cannot restore
// the old map captured by the read. The actual list-land path decides.
#[test]
fn job216_an_unknown_late_owner_read_keeps_the_newer_assignment() {
    let mut s=state(vec![mate("tm_wren","Wren"),mate("tm_else","Else")],vec![conv("m_owner","completed",None,"Wren")]);
    s.mission_owners.insert("m_owner".into(),"tm_else".into());
    s.mission_owners_known=true;
    s.recents.request_staged((), |(),_| Ok((RecentBatch {
        rows:vec![conv("m_owner","completed",None,"Wren")],summaries:HashMap::new(),
        workroom_messages:HashMap::new(),mission_owners:HashMap::from([("m_owner".into(),"tm_wren".into())]),
        relay_hop_cap:locust_core::workspace_settings::DEFAULT_RELAY_HOP_CAP,
        local:false,total:None,damage:Default::default()
    },false)));
    let deadline=std::time::Instant::now()+Duration::from_secs(30);
    while s.recents.is_pending() {assert!(std::time::Instant::now()<deadline);std::thread::yield_now();}
    let mut tx=Tx::default();
    assert!(crate::land_recent(&mut s,&mut tx,0.0));
    let rt=draw(s);
    let mark=rt.elements().into_iter().find(|n|!n.exiting&&n.key.as_deref()==Some("conversation-owner-m_owner")).unwrap();
    assert_eq!(mark.label.as_deref(),Some("Else"));
}

// A read that knew no owner yet, finished but not landed when the person moves the row, is never the answer.
#[test]
fn a_list_read_before_a_move_cannot_undo_it() {
    let (_dir, store) = crate::org::tests::temp_store();
    store.save_json("teammates.json", &serde_json::json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren"}]})).unwrap();
    let mut s = state(vec![mate("tm_wren", "Wren")], vec![conv("m_moved", "completed", None, "")]);
    s.data = Some(store);
    s.demo = false;
    s.mission_owners_known = true;
    s.recents.request((), |()| Ok(RecentBatch {
        rows: vec![conv("m_moved", "completed", None, "")], summaries: HashMap::new(), workroom_messages: HashMap::new(),
        mission_owners: HashMap::new(), relay_hop_cap: locust_core::workspace_settings::DEFAULT_RELAY_HOP_CAP,
        local: false, total: None, damage: Default::default(),
    }));
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let wait = |s: &State| while s.recents.is_pending() { assert!(std::time::Instant::now() < deadline); std::thread::yield_now(); };
    wait(&s);
    crate::context_menu::assign_conversation(&mut s, "m_moved", "tm_wren", &mut Tx::default());
    assert_eq!(s.mission_owners.get("m_moved").map(String::as_str), Some("tm_wren"));
    wait(&s);
    assert!(!matches!(s.recents.take(), Some(Ok(old)) if old.rows.iter().any(|row| row.id == "m_moved")), "the read from before the move landed");
}

// Sidebar.tsx: the search's owner name must follow the roster's already
// known assignment. A refused late owner read cannot bring back an old
// searchable name merely because the list rows themselves were readable.
#[test]
fn job218_0c_a_refused_owner_read_cannot_hide_the_row_from_its_new_names_search() {
    let mut s=state(vec![mate("tm_wren","Wren"),mate("tm_else","Else")],
        vec![conv("m_owner_name","completed",None,"Else")]);
    s.mission_owners.insert("m_owner_name".into(),"tm_else".into());
    s.mission_owners_known=true;
    let (wake,woke)=std::sync::mpsc::channel();
    s.recents.set_waker(std::sync::Arc::new(move||{let _=wake.send(());}));
    let (entered,began)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    s.recents.request_staged((entered,std::sync::Arc::new(std::sync::Mutex::new(held))),|(entered,held),first| {
        // The worker can be asked for a first and a full answer. Hold the
        // first; both return the refused owner's old row name.
        if first {
            entered.send(()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).expect("release the held owner read");
        }
        Ok((RecentBatch {
            rows:vec![conv("m_owner_name","completed",None,"Wren")],
            summaries:HashMap::new(),workroom_messages:HashMap::new(),
            mission_owners:HashMap::from([("m_owner_name".into(),"tm_wren".into())]),
            relay_hop_cap:locust_core::workspace_settings::DEFAULT_RELAY_HOP_CAP,
            local:false,total:None,damage:Default::default()
        },false))
    });
    let mut rt=draw(s);
    began.recv_timeout(Duration::from_secs(30)).unwrap();
    let (x,y)=rt.find("sidebar-search").expect("the real conversation search");
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.paste("Else");
    rt.frame(0.05);
    assert!(rt.find("conversation-open-m_owner_name").is_some(),"the known owner's search finds this conversation");
    release.send(()).unwrap();
    let limit=std::time::Instant::now()+Duration::from_secs(30);
    loop {
        rt.update_if(|s,tx|crate::land_recent(s,tx,0.0));
        rt.frame(0.05);
        if !rt.state.recents.is_pending(){break;}
        woke.recv_timeout(limit.saturating_duration_since(std::time::Instant::now())).expect("the refused owner read answers by wake");
    }
    rt.update_if(|s,tx|crate::land_recent(s,tx,0.0));
    rt.frame(0.05);
    for _ in 0..8 { rt.frame(0.05); }
    assert!(rt.elements().iter().any(|row|!row.exiting && row.key.as_deref()==Some("conversation-open-m_owner_name")),"the refused read cannot hide this row when searching for its known owner");
}
