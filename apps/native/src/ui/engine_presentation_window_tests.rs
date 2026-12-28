use super::*;
use locust_core::engine_api::{EngineApi, PresentationReads};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

struct Held {
    current: Mutex<Option<Arc<PresentationReads>>>,
}
impl EngineApi for Held {
    fn presentation_snapshot(&self) -> Option<Arc<PresentationReads>> { self.current.lock().unwrap().clone() }
    fn send(&self, _: native::Send, _: native::Origin) -> Result<locust_core::engine::Started, String> { panic!("no send") }
    fn stop(&self, _: &str) -> Result<String, String> { panic!("no stop") }
    fn running(&self) -> Vec<String> { panic!("a synchronous engine read on the window thread") }
    fn owns(&self, _: &str) -> bool { panic!("a synchronous ownership read on the window thread") }
    fn waiting(&self) -> Vec<approval::Request> { panic!("a synchronous card read on the window thread") }
    fn running_checks(&self) -> Vec<(String, String)> { panic!("a synchronous check read on the window thread") }
    fn taking_mid_turn(&self) -> Vec<String> { panic!("a synchronous steer read on the window thread") }
    fn decide(&self, _: &str, _: approval::Decision, _: Option<String>) -> Result<(), String> { panic!("no decision") }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { panic!("no answer") }
    fn save_rule_and_decide(&self, _: &approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { panic!("no rule") }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { panic!("no carry") }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { panic!("a synchronous notices read on the window thread") }
}

const ID: &str = "mission_presentation_fixture";
fn card() -> approval::Request {
    approval::Request {
        approval_id: "approval_presentation_fixture".into(), mission_id: ID.into(),
        runtime: "codex".into(), kind: approval::Kind::Command,
        summary: "A held command".into(), detail: "The command from the last answer".into(),
        cwd: None, requested_at: "2026-01-01T00:00:00Z".into(), always_covers: None,
        always_key: None, data_sent_says: None, reversible_says: None, patch: None,
        claude_input: None, skippable: false, answer_in: None, questions: vec![],
    }
}
fn known(live: bool) -> Arc<PresentationReads> {
    let mut answer = PresentationReads::default();
    if live {
        answer.running.push(ID.into());
        answer.waiting.push(card());
        answer.checks.push((ID.into(), "A held check".into()));
    }
    answer.end_attention = Some((vec![], vec![]));
    Arc::new(answer)
}
fn hold_answer(host: Arc<Held>, answer: Arc<PresentationReads>) -> mpsc::Sender<()> {
    let (release, held) = mpsc::channel();
    std::thread::spawn(move || {
        held.recv_timeout(Duration::from_secs(30)).expect("the test releases the reply");
        *host.current.lock().unwrap() = Some(answer);
        locust_core::engine_api::changed();
    });
    release
}
fn drawn(rt: &rune::Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}
fn say(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}
fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..10 { rt.frame(0.05); }
}
fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect("the real control is drawn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

// App.tsx:4082–4105, 9062, 9335–9349 (3f8b2e0b2): the live
// register holds cards until a delivered reply/withdrawal, not a missing read.
#[test]
fn job211_held_cold_engine_keeps_the_window_typable_and_the_last_real_cards_until_recovery() {
    const CHILD: &str = "LOCUST_HELD_PRESENTATION_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("{}::job211_held_cold_engine_keeps_the_window_typable_and_the_last_real_cards_until_recovery", module_path!());
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(result.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&result.stderr));
        return;
    }
    let (_dir, store) = crate::org::tests::temp_store();
    let _hooks = native::hooks::install(store.clone(), None);
    let host = Arc::new(Held { current: Mutex::new(None) });
    locust_core::engine_api::install(host.clone()).unwrap();
    let (wake, woke) = mpsc::channel();
    let waker: Waker = Arc::new(move || { let _ = wake.send(()); });
    locust_core::engine_api::on_change(waker.clone());

    let mut s = State::default();
    s.data = Some(store);
    s.engine = Some(Kind::Native);
    s.browser.initialized = true;
    s.settings_panel.agents = Some(vec![]);
    let mut pane = LedgerPane {
        header: Teammate {
            id: "tm_wren".into(), name: "Wren".into(), role: "Writer".into(), runtime: Some("codex".into()),
            model: None, account: None, busy: false, runs_in: "local".into(), folder: None,
        },
        conversation: Conversation { conversation_id: Some(ID.into()), ..Default::default() },
        items: vec![ledger::Item::User("Wren's request".into())],
        dir: std::env::temp_dir(), worker: None,
        snapshot: ledger::Snapshot { tip: ID.into(), ..Default::default() },
        cold_tip: None, due: 0.0, loading: false, after_tip: None,
        after_tip_deadline: None, backoff: 0.0,
    };
    for n in 0..60 {
        pane.items.push(ledger::Item::User(format!("Earlier question {n}")));
    }
    pane.snapshot.running = true;
    pane.due = f64::INFINITY;
    s.ledger = Some(pane);
    s.reduced_motion.set(true);
    crate::setup_presentation(&mut s, waker, false);
    let release = hold_answer(host.clone(), known(true));
    let mut rt = rune::Runtime::new(s, crate::view, (1440.0, 1500.0), rune::Env::new(true, 1.0));
    // This is the full real data poll, not a call to the snapshot accessor only.
    rt.update_if(|s, tx| crate::poll_data(s, 0.0, tx));
    settle(&mut rt);
    assert!(rt.find("composer").is_some());
    press(&mut rt, "composer");
    rt.key(rune::Key::Text("Cold but typing".into()).into());
    settle(&mut rt);
    assert!(say(&rt, "Cold but typing"));
    assert!(!drawn(&rt, "approval-approval_presentation_fixture"));

    // No input, only the reply's wake.
    while woke.try_recv().is_ok() {}
    release.send(()).unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    while !drawn(&rt, "approval-approval_presentation_fixture") {
        woke.recv_timeout(until.saturating_duration_since(Instant::now())).expect("the engine answer wakes a data poll");
        rt.update_if(|s, tx| crate::poll_data(s, 1.0, tx));
        settle(&mut rt);
    }
    assert!(say(&rt, "The command from the last answer"));
    assert!(say(&rt, "A held check"));
    // A later read is unknown, not a withdrawal. Hold it until after the
    // person presses the existing denial field and types.
    *host.current.lock().unwrap() = None;
    locust_core::engine_api::changed();
    let release = hold_answer(host, known(false));
    rt.update_if(|s, tx| crate::poll_data(s, 2.0, tx));
    settle(&mut rt);
    assert!(drawn(&rt, "approval-approval_presentation_fixture"));
    assert!(say(&rt, "The command from the last answer"));
    assert!(say(&rt, "A held check"));
    assert!(rt.state.live_turns.contains(ID), "an unknown cannot end attention's live run");
    assert!(rt.state.finish_ids.is_empty());
    press(&mut rt, "deny");
    press(&mut rt, "approval-reason");
    rt.key(rune::Key::Text("A reason while held".into()).into());
    settle(&mut rt);
    assert!(say(&rt, "A reason while held"));

    while woke.try_recv().is_ok() {}
    release.send(()).unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    while drawn(&rt, "approval-approval_presentation_fixture") {
        woke.recv_timeout(until.saturating_duration_since(Instant::now())).expect("the true withdrawal wakes the window");
        rt.update_if(|s, tx| crate::poll_data(s, 3.0, tx));
        settle(&mut rt);
    }
    assert!(!say(&rt, "A held check"));
    assert!(say(&rt, "Cold but typing"), "the person's draft remains");
}

// BoardScreen.tsx:165–174 and App.tsx:4082–4105: the exact waiting card
// remains actionable until a real new waiting-list answer or delivered reply.
#[test]
fn job211_unknown_board_keeps_the_same_waiting_card_and_the_real_conversation() {
    const CHILD: &str = "LOCUST_HELD_BOARD_PRESENTATION_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("{}::job211_unknown_board_keeps_the_same_waiting_card_and_the_real_conversation", module_path!());
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(result.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&result.stderr));
        return;
    }
    let host = Arc::new(Held { current: Mutex::new(Some(known(true))) });
    locust_core::engine_api::install(host.clone()).unwrap();
    let (wake,woke) = mpsc::channel();
    locust_core::engine_api::on_change(Arc::new(move || { let _ = wake.send(()); }));
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.teammates.push(Teammate { id:"tm_wren".into(), name:"Wren".into(), role:"Writer".into(), runtime:Some("codex".into()),
        model:None,account:None,busy:false,runs_in:"edit".into(),folder:None });
    s.recent.push(ConversationRow { id:ID.into(), teammate:"Wren".into(), title:"The same conversation".into(), started_by:"native".into(),state:"running".into(), updated:"2026-01-01T00:00:00Z".into() });
    home_panel::sync_board_asks(&mut s);
    let mut rt = rune::Runtime::new(s, |s,_| col().child(
        rune::text_input(&s.draft,type_::BODY).key("board-reader-draft").w(320.0).on_edit(|s: &mut State| &mut s.draft)
    ).child(home_panel::board_view(s,&Palette::new(true))), (1100.,1400.),rune::Env::new(true,1.));
    settle(&mut rt);
    assert!(drawn(&rt,"board-request-approval_presentation_fixture"));
    assert!(say(&rt,"The command from the last answer"));
    *host.current.lock().unwrap() = None;
    let release=hold_answer(host,known(false));
    rt.update_if(|s,_| home_panel::sync_board_asks(s));
    settle(&mut rt);
    assert!(drawn(&rt,"board-request-approval_presentation_fixture"));
    assert!(say(&rt,"The command from the last answer"));
    press(&mut rt,"board-reader-draft");
    rt.key(rune::Key::Text("Still reading".into()).into());
    settle(&mut rt);
    assert!(say(&rt,"Still reading"));
    while woke.try_recv().is_ok() {}
    release.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).expect("the Board's answer wakes it");
    rt.update_if(|s,_| home_panel::sync_board_asks(s));
    settle(&mut rt);
    assert!(!drawn(&rt,"board-request-approval_presentation_fixture"));
    assert!(say(&rt,"The same conversation"));
}

// SideChat.tsx:115–128: the side thread's own waiting request, including its
// choices, cannot be cleared because the shared reader has no answer yet.
#[test]
fn job211_unknown_side_reader_keeps_the_request_on_the_side_turn() {
    const CHILD: &str = "LOCUST_HELD_SIDE_PRESENTATION_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name=format!("{}::job211_unknown_side_reader_keeps_the_request_on_the_side_turn",module_path!());
        let result=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact",name.split_once("::").unwrap().1,"--nocapture","--test-threads=1"])
            .env(CHILD,"1").output().unwrap();
        let stdout=String::from_utf8_lossy(&result.stdout);
        assert!(result.status.success() && stdout.contains("1 passed"),"{stdout}\n{}",String::from_utf8_lossy(&result.stderr));
        return;
    }
    let host=Arc::new(Held{current:Mutex::new(Some(known(true)))});
    locust_core::engine_api::install(host.clone()).unwrap();
    let (wake,woke)=mpsc::channel();
    locust_core::engine_api::on_change(Arc::new(move || {let _=wake.send(());}));
    let mut s=State::default();
    s.side_chat=Some(side_chat::presentation_side_fixture(ID));
    side_chat::poll(&mut s);
    let mut rt=rune::Runtime::new(s,|s,_| side_chat::panel(s,&Palette::new(true)).unwrap_or_else(el),(600.,900.),rune::Env::new(true,1.));
    settle(&mut rt);
    assert!(say(&rt,"The command from the last answer"));
    *host.current.lock().unwrap()=None;
    let release=hold_answer(host,known(false));
    rt.update_if(|s,_| side_chat::poll(s));
    settle(&mut rt);
    assert!(say(&rt,"The command from the last answer"));
    press(&mut rt,"side-chat-input");
    rt.key(rune::Key::Text("Reading while held".into()).into());
    settle(&mut rt);
    assert!(say(&rt,"Reading while held"));
    while woke.try_recv().is_ok(){}
    release.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).expect("the side request's true withdrawal wakes");
    rt.update_if(|s,_| side_chat::poll(s));
    settle(&mut rt);
    assert!(!say(&rt,"The command from the last answer"));
    assert!(say(&rt,"Reading while held"));
}

// A reader whose answer cannot wake the window leaves the page on its last picture until the person does something.
// Each slot's sibling takes that slot's own waker, so a slot the window forgot to wire shows here by name.
#[test]
fn every_reader_moved_off_the_window_wakes_it_when_it_answers() {
    let (wake, woke) = mpsc::channel();
    let mut s = State::default();
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
    let mut readers = vec![
        ("a teammate's lessons", s.people_panel.lesson_job.sibling::<()>()),
        ("a teammate's skills", s.people_panel.skill_job.sibling()),
        ("the routines shelf", s.routines.shelf_job.sibling()),
        ("a tune's draft", s.tune_ledger.beside_for_test()),
        ("an idle teammate's folder", s.folder_empty_read.job.sibling()),
        ("other apps' keys", s.remote_mcp_read.beside_for_test()),
    ];
    readers.extend(crate::compare_view::readers_for_test(&s));
    while woke.try_recv().is_ok() {}
    let silent: Vec<_> = readers.iter().filter(|(_, reader)| {
        reader.request((), |()| ());
        let until = Instant::now() + Duration::from_secs(30);
        while reader.is_pending() {
            assert!(Instant::now() < until, "a reader never answered");
            std::thread::yield_now();
        }
        woke.recv_timeout(Duration::from_secs(2)).is_err()
    }).map(|(name, _)| *name).collect();
    assert_eq!(silent, Vec::<&str>::new(), "these answers wake nobody");
}
