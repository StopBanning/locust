use crate::desk::WINDOW_ONLY_SAYS;
use crate::desk_host::{
    DeskAsk, DeskEvent, DeskHandler, DeskHelloInfo, DeskHost, DeskHostDeps, DeskSender, DeskTell,
    DeskValue, DeskWindow, HandlerRegistry, MISSION_APPROVAL_CHANNEL, desk_decode, desk_encode_args,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const CODEX_MISSION_START_CHANNEL: &str = "codex-mission:start";
const CODEX_MISSION_UPDATE_CHANNEL: &str = "codex-mission:update";
const MISSION_HISTORY_CHANNEL: &str = "mission-history:list";
const FOLDER_PULL_REQUEST_CHANNEL: &str = "folder:pull-request";
const GITHUB_SIGN_IN_CODE_CHANNEL: &str = "locust:github-sign-in-code";
const TERMINAL_CREATE: &str = "terminal:create";

struct TestDesk {
    host: DeskHost,
    told: Arc<Mutex<Vec<(String, Vec<DeskTell>)>>>,
    covers: Arc<Mutex<Vec<bool>>>,
    waiting: Arc<Mutex<Vec<Value>>>,
    sender: DeskSender,
}

impl TestDesk {
    fn new(handlers: HashMap<String, DeskHandler>) -> Self {
        let told = Arc::new(Mutex::new(Vec::new()));
        let covers = Arc::new(Mutex::new(Vec::new()));
        let waiting = Arc::new(Mutex::new(Vec::new()));
        let sender = DeskSender {
            id: 101,
            main_frame_id: 202,
            process_id: 7,
            destroyed: false,
        };
        let win = DeskWindow {
            destroyed: false,
            web_contents: sender.clone(),
        };
        let told_c = told.clone();
        let covers_c = covers.clone();
        let waiting_c = waiting.clone();
        let host = DeskHost::new(DeskHostDeps {
            handlers: Arc::new(Mutex::new(handlers)),
            window: Arc::new(move || Some(win.clone())),
            tell: Arc::new(move |device, items| {
                told_c
                    .lock()
                    .unwrap()
                    .push((device.to_owned(), items.to_vec()));
                true
            }),
            cover: Arc::new(move |on| covers_c.lock().unwrap().push(on)),
            hello: Arc::new(|| {
                Ok(DeskHelloInfo {
                    version: "0.830.0".into(),
                    computer: "DESK-PC".into(),
                    theme: "dark".into(),
                })
            }),
            waiting: Arc::new(move || waiting_c.lock().unwrap().clone()),
            changed: None,
        });
        Self {
            host,
            told,
            covers,
            waiting,
            sender,
        }
    }

    fn flush_all(&self) -> Vec<DeskTell> {
        self.host.flush();
        self.told
            .lock()
            .unwrap()
            .iter()
            .flat_map(|(_, items)| items.clone())
            .collect()
    }

    fn to(&self, device: &str) -> Vec<DeskTell> {
        self.told
            .lock()
            .unwrap()
            .iter()
            .filter(|(d, _)| d == device)
            .flat_map(|(_, items)| items.clone())
            .collect()
    }
}

fn call_ask(id: &str, channel: &str, args: &[DeskValue]) -> DeskAsk {
    DeskAsk::Call {
        id: id.into(),
        channel: channel.into(),
        args: desk_encode_args(args),
    }
}

fn find_answer<'a>(items: &'a [DeskTell], id: &str) -> Option<&'a DeskTell> {
    items.iter().find(|item| match item {
        DeskTell::ResOk { id: i, .. } | DeskTell::ResErr { id: i, .. } => i == id,
        _ => false,
    })
}

#[test]
// case: says what the computer is, and who has the window
fn says_what_the_computer_is_and_who_has_the_window() {
    let d = TestDesk::new(HashMap::new());
    d.host.handle("phone1", &[DeskAsk::Hello { id: "h".into() }]);
    let items = d.flush_all();
    let Some(DeskTell::ResOk { value, .. }) = find_answer(&items, "h") else {
        panic!("expected ResOk");
    };
    assert_eq!(
        desk_decode(value).unwrap(),
        DeskValue::Json(json!({
            "version": "0.830.0",
            "computer": "DESK-PC",
            "theme": "dark",
            "active": "computer"
        }))
    );
}

#[test]
// case: answers a call with the window’s own handler, made as from the window, once it has the window
fn answers_a_call_with_the_windows_own_handler_made_as_from_the_window_once_it_has_the_window() {
    let start_calls: Arc<Mutex<Vec<(DeskEvent, Value)>>> = Arc::new(Mutex::new(Vec::new()));
    let sc = start_calls.clone();
    let mut handlers: HashMap<String, DeskHandler> = HashMap::new();
    handlers.insert(
        CODEX_MISSION_START_CHANNEL.into(),
        Arc::new(move |ev, args| {
            let req = args.first().map(DeskValue::to_json_lossy).unwrap_or(Value::Null);
            sc.lock().unwrap().push((ev.clone(), req.clone()));
            Ok(DeskValue::Json(json!({
                "ok": true,
                "missionId": "m1",
                "request": req
            })))
        }),
    );
    handlers.insert(
        MISSION_HISTORY_CHANNEL.into(),
        Arc::new(|_, _| Ok(DeskValue::Json(json!({ "ok": true, "missions": [] })))),
    );
    handlers.insert(
        FOLDER_PULL_REQUEST_CHANNEL.into(),
        Arc::new(|_, _| Ok(DeskValue::Undefined)),
    );

    let d = TestDesk::new(handlers);
    // Reading needs no window of its own; acting does.
    d.host.handle(
        "laptop",
        &[
            call_ask("r1", MISSION_HISTORY_CHANNEL, &[]),
            call_ask("a1", CODEX_MISSION_START_CHANNEL, &[DeskValue::Json(json!({ "prompt": "hi" }))]),
        ],
    );
    let items = d.flush_all();
    assert!(matches!(find_answer(&items, "r1"), Some(DeskTell::ResOk { .. })));
    assert_eq!(
        find_answer(&items, "a1"),
        Some(&DeskTell::ResErr {
            id: "a1".into(),
            message: "Locust is open somewhere else now. Open it here again to do that.".into(),
            refused: true,
        })
    );
    assert!(start_calls.lock().unwrap().is_empty());

    d.host.handle(
        "laptop",
        &[
            DeskAsk::Take { id: "t".into() },
            call_ask("a2", CODEX_MISSION_START_CHANNEL, &[DeskValue::Json(json!({ "prompt": "hi" }))]),
            call_ask("u", FOLDER_PULL_REQUEST_CHANNEL, &[]),
        ],
    );
    let items = d.flush_all();
    assert_eq!(*d.covers.lock().unwrap(), vec![true]);
    {
        let calls = start_calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0.sender_id, d.sender.id);
        assert_eq!(calls[0].0.sender_frame_id, d.sender.main_frame_id);
        assert_eq!(calls[0].0.process_id, d.sender.process_id);
    }
    let Some(DeskTell::ResOk { value, .. }) = find_answer(&items, "a2") else {
        panic!("expected a2 ok");
    };
    assert_eq!(
        desk_decode(value).unwrap(),
        DeskValue::Json(json!({ "ok": true, "missionId": "m1", "request": { "prompt": "hi" } }))
    );
    // An answer of nothing is Undefined, not null.
    let Some(DeskTell::ResOk { value: u_val, .. }) = find_answer(&items, "u") else {
        panic!("expected u ok");
    };
    assert_eq!(desk_decode(u_val).unwrap(), DeskValue::Undefined);
}

#[test]
// case: refuses in words what stays on this computer, a call it does not know, and says a handler’s own failure
fn refuses_in_words_what_stays_on_this_computer_a_call_it_does_not_know_and_says_a_handlers_own_failure()
{
    let term_calls = Arc::new(AtomicUsize::new(0));
    let tc = term_calls.clone();
    let mut handlers: HashMap<String, DeskHandler> = HashMap::new();
    handlers.insert(
        TERMINAL_CREATE.into(),
        Arc::new(move |_, _| {
            tc.fetch_add(1, Ordering::SeqCst);
            Ok(DeskValue::Undefined)
        }),
    );
    handlers.insert(
        MISSION_HISTORY_CHANNEL.into(),
        Arc::new(|_, _| Err("The ledger could not be read.".into())),
    );
    let d = TestDesk::new(handlers);
    d.host.handle(
        "laptop",
        &[
            DeskAsk::Take { id: "t".into() },
            call_ask("w", TERMINAL_CREATE, &[DeskValue::Json(json!({}))]),
            call_ask("x", "no:such-call", &[]),
            call_ask("e", MISSION_HISTORY_CHANNEL, &[]),
        ],
    );
    let items = d.flush_all();
    assert_eq!(
        find_answer(&items, "w"),
        Some(&DeskTell::ResErr {
            id: "w".into(),
            message: WINDOW_ONLY_SAYS.into(),
            refused: true,
        })
    );
    assert_eq!(term_calls.load(Ordering::SeqCst), 0);
    assert!(matches!(
        find_answer(&items, "x"),
        Some(DeskTell::ResErr { refused: true, .. })
    ));
    assert_eq!(
        find_answer(&items, "e"),
        Some(&DeskTell::ResErr {
            id: "e".into(),
            message: "The ledger could not be read.".into(),
            refused: false,
        })
    );
}

#[test]
// case: tells the browser that has the window what the window is told, and nothing it may not hear
fn tells_the_browser_that_has_the_window_what_the_window_is_told_and_nothing_it_may_not_hear() {
    let d = TestDesk::new(HashMap::new());
    d.host.mirror(
        CODEX_MISSION_UPDATE_CHANNEL,
        &[DeskValue::Json(json!({ "kind": "event" }))],
    );
    d.flush_all();
    assert!(d.told.lock().unwrap().is_empty());

    d.host.handle("laptop", &[DeskAsk::Take { id: "t".into() }]);
    d.host.mirror(
        CODEX_MISSION_UPDATE_CHANNEL,
        &[DeskValue::Json(json!({ "kind": "event", "n": 1 }))],
    );
    d.host.mirror(
        GITHUB_SIGN_IN_CODE_CHANNEL,
        &[DeskValue::Json(json!({ "code": "ABCD-1234" }))],
    );
    let items = d.flush_all();
    let events: Vec<&DeskTell> = items
        .iter()
        .filter(|i| matches!(i, DeskTell::Ev { .. }))
        .collect();
    assert_eq!(
        events,
        vec![&DeskTell::Ev {
            channel: CODEX_MISSION_UPDATE_CHANNEL.into(),
            args: desk_encode_args(&[DeskValue::Json(json!({ "kind": "event", "n": 1 }))]),
        }]
    );
    let debug = format!("{items:?}");
    assert!(!debug.contains("ABCD-1234"));
}

#[test]
// case: lets one window act at a time: another browser takes it, this computer takes it back, each is told
fn lets_one_window_act_at_a_time_another_browser_takes_it_this_computer_takes_it_back_each_is_told()
{
    let d = TestDesk::new(HashMap::new());
    d.host.handle("laptop", &[DeskAsk::Take { id: "t1".into() }]);
    d.host.handle("tablet", &[DeskAsk::Take { id: "t2".into() }]);
    d.flush_all();
    assert!(d.to("laptop").contains(&DeskTell::Taken { by: "browser".into() }));
    assert_eq!(d.host.active().as_deref(), Some("tablet"));
    assert_eq!(*d.covers.lock().unwrap(), vec![true]);

    d.host.take_back();
    d.flush_all();
    assert!(d.to("tablet").contains(&DeskTell::Taken { by: "computer".into() }));
    assert_eq!(*d.covers.lock().unwrap(), vec![true, false]);
    assert_eq!(d.host.active(), None);
}

#[test]
// case: lets the window go when the browser that has it may no longer have it
fn lets_the_window_go_when_the_browser_that_has_it_may_no_longer_have_it() {
    let d = TestDesk::new(HashMap::new());
    d.host.handle("laptop", &[DeskAsk::Take { id: "t".into() }]);
    d.host.forget("laptop");
    assert_eq!(d.host.active(), None);
    assert_eq!(*d.covers.lock().unwrap(), vec![true, false]);
}

#[test]
// case: gives a window just opened the approval cards already waiting
fn gives_a_window_just_opened_the_approval_cards_already_waiting() {
    let d = TestDesk::new(HashMap::new());
    d.waiting
        .lock()
        .unwrap()
        .push(json!({ "approvalId": "ap1", "summary": "npm test" }));
    d.host.handle(
        "laptop",
        &[DeskAsk::Replay {
            id: "r0".into(),
            what: "approvals".into(),
        }],
    );
    let first = d.flush_all();
    assert!(!first.iter().any(|i| matches!(i, DeskTell::Ev { .. })));

    d.host.handle(
        "laptop",
        &[
            DeskAsk::Take { id: "t".into() },
            DeskAsk::Replay {
                id: "r1".into(),
                what: "approvals".into(),
            },
        ],
    );
    let items = d.flush_all();
    assert!(items.contains(&DeskTell::Ev {
        channel: MISSION_APPROVAL_CHANNEL.into(),
        args: desk_encode_args(&[DeskValue::Json(
            json!({ "approvalId": "ap1", "summary": "npm test" })
        )]),
    }));
}

#[test]
// case: keeps every handler ipcMain is given, as it is given them
fn keeps_every_handler_ipc_main_is_given_as_it_is_given_them() {
    let ipc = HandlerRegistry::new();
    let kept = ipc.kept();
    let handler: DeskHandler = Arc::new(|_, _| Ok(DeskValue::Json(json!(1))));
    ipc.handle("a:b", handler);
    assert!(ipc.registered_has("a:b"));
    assert!(kept.lock().unwrap().contains_key("a:b"));
    ipc.remove_handler("a:b");
    assert!(!kept.lock().unwrap().contains_key("a:b"));
}

// ---- on the phone link: a browser's ask, read as shared/desk.ts `isDeskAsk` reads it ---------------------------------

#[test]
fn reads_a_browsers_ask_as_isdeskask_does_by_its_id_its_kind_and_a_calls_channel() {
    use crate::desk_host::desk_ask_of;
    let id64 = "a".repeat(64);
    assert_eq!(desk_ask_of(&json!({ "kind": "hello", "id": id64 })), Some(DeskAsk::Hello { id: id64.clone() }));
    assert_eq!(desk_ask_of(&json!({ "kind": "take", "id": "t1" })), Some(DeskAsk::Take { id: "t1".into() }));
    // ask.id.length counts UTF-16 units: 32 emoji are 64, 33 are 66.
    assert!(desk_ask_of(&json!({ "kind": "hello", "id": "\u{1F600}".repeat(32) })).is_some());
    assert_eq!(desk_ask_of(&json!({ "kind": "hello", "id": "\u{1F600}".repeat(33) })), None);
    assert_eq!(desk_ask_of(&json!({ "kind": "hello", "id": "a".repeat(65) })), None);
    assert_eq!(desk_ask_of(&json!({ "kind": "hello", "id": "" })), None);
    assert_eq!(desk_ask_of(&json!({ "kind": "hello", "id": 7 })), None);
    assert_eq!(desk_ask_of(&json!({ "kind": "hello" })), None);
    assert_eq!(desk_ask_of(&json!({ "kind": "nonsense", "id": "x1" })), None);
    assert_eq!(desk_ask_of(&json!("hello")), None);

    // replay: only what is 'approvals'
    assert_eq!(
        desk_ask_of(&json!({ "kind": "replay", "id": "r1", "what": "approvals" })),
        Some(DeskAsk::Replay { id: "r1".into(), what: "approvals".into() })
    );
    assert_eq!(desk_ask_of(&json!({ "kind": "replay", "id": "r1", "what": "everything" })), None);
    assert_eq!(desk_ask_of(&json!({ "kind": "replay", "id": "r1" })), None);

    // call: channel 1 to 120 long, args a string
    let channel120 = "c".repeat(120);
    assert_eq!(
        desk_ask_of(&json!({ "kind": "call", "id": "c1", "channel": channel120, "args": "[]" })),
        Some(DeskAsk::Call { id: "c1".into(), channel: channel120.clone(), args: "[]".into() })
    );
    assert_eq!(desk_ask_of(&json!({ "kind": "call", "id": "c1", "channel": "c".repeat(121), "args": "[]" })), None);
    assert_eq!(desk_ask_of(&json!({ "kind": "call", "id": "c1", "channel": "", "args": "[]" })), None);
    assert_eq!(desk_ask_of(&json!({ "kind": "call", "id": "c1", "channel": "appearance:get" })), None);
    assert_eq!(desk_ask_of(&json!({ "kind": "call", "id": "c1", "channel": "appearance:get", "args": [] })), None);
}

#[test]
fn tells_a_browser_in_the_four_shapes_shared_desk_ts_names() {
    use crate::desk_host::desk_tell_json;
    assert_eq!(
        desk_tell_json(&DeskTell::ResOk { id: "c1".into(), value: "true".into() }),
        json!({ "kind": "res", "id": "c1", "ok": true, "value": "true" })
    );
    assert_eq!(
        desk_tell_json(&DeskTell::ResErr { id: "c2".into(), message: "No such call.".into(), refused: false }),
        json!({ "kind": "res", "id": "c2", "ok": false, "message": "No such call." })
    );
    assert_eq!(
        desk_tell_json(&DeskTell::ResErr { id: "c3".into(), message: "This works in Locust on your computer.".into(), refused: true }),
        json!({ "kind": "res", "id": "c3", "ok": false, "message": "This works in Locust on your computer.", "refused": true })
    );
    assert_eq!(
        desk_tell_json(&DeskTell::Ev { channel: "codex-mission:update".into(), args: "[1]".into() }),
        json!({ "kind": "ev", "channel": "codex-mission:update", "args": "[1]" })
    );
    assert_eq!(desk_tell_json(&DeskTell::Taken { by: "browser".into() }), json!({ "kind": "taken", "by": "browser" }));
}

#[test]
fn job220_desk_flush_drains_queued_work_without_waiting_behind_held_tell() {
    use std::sync::{Condvar,mpsc};
    use std::time::Duration;
    let gate = Arc::new((Mutex::new(false),Condvar::new()));
    let (entered, in_tell) = mpsc::channel();
    let (sent, heard) = mpsc::channel();
    let hold = gate.clone();
    let host = Arc::new(DeskHost::new(DeskHostDeps {
        handlers: Arc::new(Mutex::new(HashMap::new())),
        window: Arc::new(||None),
        tell: Arc::new(move |_,items| {
            if find_answer(items,"one").is_some() {
                entered.send(()).unwrap();
                let (lock,cv)=&*hold;
                let (open,_)=cv.wait_timeout_while(lock.lock().unwrap(),Duration::from_secs(30),|open| !*open).unwrap();
                assert!(*open,"held desk tell was not released");
            }
            sent.send(items.to_vec()).unwrap();
            true
        }),
        cover: Arc::new(|_|{}),
        hello: Arc::new(||Ok(DeskHelloInfo { version:"1".into(),computer:"Desk".into(),theme:"dark".into() })),
        waiting: Arc::new(Vec::new),
        changed: None,
    }));
    host.handle("browser",&[DeskAsk::Hello{id:"one".into()}]);
    let h = host.clone();
    let first = std::thread::spawn(move || h.flush());
    in_tell.recv_timeout(Duration::from_secs(30)).unwrap();
    host.handle("browser",&[DeskAsk::Hello{id:"two".into()}]);
    let (done,returned)=mpsc::channel();
    let h = host.clone();
    let second=std::thread::spawn(move || { h.flush(); done.send(()).unwrap(); });
    returned.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(heard.try_recv().is_err(),"second response must not pass first held response");
    *gate.0.lock().unwrap()=true;
    gate.1.notify_all();
    let one=heard.recv_timeout(Duration::from_secs(30)).unwrap();
    let two=heard.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(find_answer(&one,"one").is_some());
    assert!(find_answer(&two,"two").is_some());
    first.join().unwrap(); second.join().unwrap();
}

// An admitted action can have done its work before a panic. The browser
// must hear one unknown outcome (not an invitation to make a new call),
// and the bounded lane must go on to the next actual press.
#[test]
fn job224_a_an_admitted_panicking_action_answers_unknown_once_and_keeps_its_lane() {
    use crate::phone_anywhere::DeskCallbacks;
    use std::sync::mpsc;
    use std::time::{Duration,Instant};
    let calls=Arc::new(AtomicUsize::new(0));
    let made=calls.clone();
    let (told,heard)=mpsc::channel();
    let host=DeskHost::new(DeskHostDeps {
        handlers:Arc::new(Mutex::new(HashMap::from([
            ("appearance:set".into(),Arc::new(move|_:&DeskEvent,_:&[DeskValue]|{
                if made.fetch_add(1,Ordering::SeqCst)==0 {panic!("fixture after applying the change");}
                Ok(DeskValue::Json(json!(true)))
            }) as DeskHandler),
        ]))),
        window:Arc::new(||Some(DeskWindow{destroyed:false,web_contents:DeskSender{id:1,main_frame_id:1,process_id:1,destroyed:false}})),
        tell:Arc::new(move|_,items|{let _=told.send(items.to_vec());true}),
        cover:Arc::new(|_|{}),hello:Arc::new(||Ok(DeskHelloInfo{version:"1".into(),computer:"Desk".into(),theme:"dark".into()})),
        waiting:Arc::new(Vec::new),changed:None,
    });
    let reply=|id:&str|{
        let deadline=Instant::now()+Duration::from_secs(30);
        loop{
            let items=heard.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("the admitted action must answer");
            if let Some(answer)=find_answer(&items,id){return answer.clone();}
        }
    };
    let ask=|id:&str|json!({"kind":"call","id":id,"channel":"appearance:set","args":r#"["dark"]"#});
    host.frame("browser",vec![json!({"kind":"take","id":"take"}),ask("first")]);
    match reply("first"){
        DeskTell::ResErr{message,refused,..}=>{assert!(!refused);assert!(message.contains("could not be confirmed")&&message.contains("Check"),"{message}");},
        answer=>panic!("wrong terminal answer: {answer:?}"),
    }
    host.frame("browser",vec![ask("first")]);
    assert!(matches!(reply("first"),DeskTell::ResErr{refused:true,..}));
    assert_eq!(calls.load(Ordering::SeqCst),1,"never replay the unknown action");
    host.frame("browser",vec![ask("next")]);
    assert!(matches!(reply("next"),DeskTell::ResOk{..}));
    assert_eq!(calls.load(Ordering::SeqCst),2,"the worker goes on to the next admitted action");
    assert!(heard.try_recv().is_err(),"no duplicate answer from the recovered worker");
}

#[test]
fn job224_a_a_panic_resolving_the_admitted_sender_still_answers_if_current() {
    use crate::phone_anywhere::DeskCallbacks;
    use std::sync::mpsc;
    use std::time::Duration;
    let lookups=Arc::new(AtomicUsize::new(0));
    let called=Arc::new(AtomicUsize::new(0));
    let count=called.clone();
    let (sent,heard)=mpsc::channel();
    let host=DeskHost::new(DeskHostDeps {
        handlers:Arc::new(Mutex::new(HashMap::from([
            ("appearance:set".into(),Arc::new(move|_:&DeskEvent,_:&[DeskValue]|{
                count.fetch_add(1,Ordering::SeqCst);Ok(DeskValue::Json(json!(true)))
            }) as DeskHandler),
        ]))),
        window:Arc::new(move||{
            // The first lookup resolved the real call's sender before
            // admission; the queued worker's lookup failed afterwards.
            if lookups.fetch_add(1,Ordering::SeqCst)==1 {panic!("fixture sender lookup failed");}
            Some(DeskWindow{destroyed:false,web_contents:DeskSender{id:1,main_frame_id:1,process_id:1,destroyed:false}})
        }),
        tell:Arc::new(move|_,items|{let _=sent.send(items.to_vec());true}),
        cover:Arc::new(|_|{}),hello:Arc::new(||Ok(DeskHelloInfo{version:"1".into(),computer:"Desk".into(),theme:"dark".into()})),
        waiting:Arc::new(Vec::new),changed:None,
    });
    host.frame("browser",vec![json!({"kind":"take","id":"take"})]);
    let _=heard.recv_timeout(Duration::from_secs(30)).unwrap();
    host.frame("browser",vec![json!({"kind":"call","id":"first","channel":"appearance:set","args":r#"["dark"]"#})]);
    let reply=heard.recv_timeout(Duration::from_secs(30)).expect("the admitted worker must answer despite sender resolution failure");
    assert!(matches!(find_answer(&reply,"first"),Some(DeskTell::ResErr{message,refused:false,..}) if message.contains("could not be confirmed")));
    assert_eq!(called.load(Ordering::SeqCst),0,"invalid sender never runs the callback");
    host.frame("browser",vec![json!({"kind":"call","id":"next","channel":"appearance:set","args":r#"["dark"]"#})]);
    let reply=heard.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(matches!(find_answer(&reply,"next"),Some(DeskTell::ResOk{..})));
    assert_eq!(called.load(Ordering::SeqCst),1);
}

#[test]
fn job224_a_a_displaced_panicking_action_has_no_late_browser_answer() {
    use std::sync::mpsc;
    use std::time::Duration;
    let (entered,held)=mpsc::channel();
    let (release,waiting)=mpsc::channel::<()>();
    let waiting=Mutex::new(waiting);
    let told=Arc::new(Mutex::new(Vec::<(String,Vec<DeskTell>)>::new()));
    let captured=told.clone();
    let host=Arc::new(DeskHost::new(DeskHostDeps{
        handlers:Arc::new(Mutex::new(HashMap::from([
            ("appearance:set".into(),Arc::new(move|_:&DeskEvent,_:&[DeskValue]| -> Result<DeskValue,String> {
                entered.send(()).unwrap();
                waiting.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
                panic!("fixture lost response after browser displaced")
            }) as DeskHandler),
        ]))),
        window:Arc::new(||Some(DeskWindow{destroyed:false,web_contents:DeskSender{id:1,main_frame_id:1,process_id:1,destroyed:false}})),
        tell:Arc::new(move|device,items|{captured.lock().unwrap().push((device.into(),items.to_vec()));true}),
        cover:Arc::new(|_|{}),hello:Arc::new(||Ok(DeskHelloInfo{version:"1".into(),computer:"Desk".into(),theme:"dark".into()})),
        waiting:Arc::new(Vec::new),changed:None,
    }));
    host.handle("old",&[DeskAsk::Take{id:"take".into()}]);host.flush();
    let copy=host.clone();
    let call=std::thread::spawn(move||{
        copy.handle("old",&[call_ask("late","appearance:set",&[DeskValue::Json(json!("dark"))])]);copy.flush();
    });
    held.recv_timeout(Duration::from_secs(30)).unwrap();
    host.handle("new",&[DeskAsk::Take{id:"take-new".into()}]);host.flush();
    release.send(()).unwrap();call.join().unwrap();
    assert!(told.lock().unwrap().iter().all(|(_,items)|find_answer(items,"late").is_none()));
    assert_eq!(host.active().as_deref(),Some("new"));
}

// Drafting points and judging answer minutes later. A run must still stop, and a message still go, while they wait; and
// a stop must not wait behind an ordinary action either.
#[test]
fn a_stop_and_a_send_are_answered_while_a_browser_waits_for_a_model() {
    for slow in ["compare:draft-points", "compare:judge", "folder:commit-draft"] {
        a_stop_and_a_send_pass(slow);
    }
}

fn a_stop_and_a_send_pass(slow: &str) {
    use crate::phone_anywhere::DeskCallbacks;
    use std::sync::mpsc;
    use std::time::Duration;
    let long = Duration::from_secs(30);
    let (entered, held) = mpsc::channel::<&'static str>();
    let hold = |name: &'static str| {
        let (go, wait) = mpsc::channel::<()>();
        let wait = Mutex::new(wait);
        let entered = Mutex::new(entered.clone());
        let handler: DeskHandler = Arc::new(move |_, _| {
            entered.lock().unwrap().send(name).unwrap();
            wait.lock().unwrap().recv_timeout(Duration::from_secs(60)).unwrap();
            Ok(DeskValue::Json(json!(name)))
        });
        (go, handler)
    };
    let (draft, drafting) = hold("draft");
    let (send, sending) = hold("send");
    let stop: DeskHandler = Arc::new(|_, _| Ok(DeskValue::Json(json!("stopped"))));
    let (told, heard) = mpsc::channel();
    let sender = DeskSender { id: 1, main_frame_id: 1, process_id: 1, destroyed: false };
    let host = Arc::new(DeskHost::new(DeskHostDeps {
        handlers: Arc::new(Mutex::new(HashMap::from([
            (slow.to_owned(), drafting),
            ("codex-mission:start".to_owned(), sending),
            ("codex-mission:cancel".to_owned(), stop),
        ]))),
        window: Arc::new(move || Some(DeskWindow { destroyed: false, web_contents: sender.clone() })),
        tell: Arc::new(move |_, items| { let _ = told.send(items.to_vec()); true }),
        cover: Arc::new(|_| {}),
        hello: Arc::new(|| Ok(DeskHelloInfo { version: "1".into(), computer: "Desk".into(), theme: "dark".into() })),
        waiting: Arc::new(Vec::new),
        changed: None,
    }));
    let until = |id: &str| {
        let end = std::time::Instant::now() + long;
        loop {
            let left = end.saturating_duration_since(std::time::Instant::now());
            let items = heard.recv_timeout(left).unwrap_or_else(|_| panic!("{id} was never answered"));
            if let Some(answer) = find_answer(&items, id) {
                assert!(matches!(answer, DeskTell::ResOk { .. }), "{id}: {answer:?}");
                return;
            }
        }
    };
    let ask = |id: &str, channel: &str| json!({ "kind": "call", "id": id, "channel": channel, "args": "[{}]" });
    let frame = |asks: Vec<Value>| {
        let (host, (done, returned)) = (host.clone(), mpsc::channel());
        std::thread::spawn(move || { host.frame("browser", asks); let _ = done.send(()); });
        returned.recv_timeout(long).expect("the phone link's reader is not kept waiting");
    };
    // The page takes the window and asks for the draft in one frame.
    frame(vec![json!({ "kind": "take", "id": "take" }), ask("draft", slow)]);
    assert_eq!(held.recv_timeout(long), Ok("draft"));
    frame(vec![ask("send", "codex-mission:start")]);
    assert_eq!(held.recv_timeout(long), Ok("send"), "a message waits for no draft");
    frame(vec![ask("stop", "codex-mission:cancel")]);
    until("stop");
    send.send(()).unwrap();
    until("send");
    draft.send(()).unwrap();
    until("draft");
}

#[test]
fn job220_desk_action_rechecks_browser_after_resolving_queued_sender() {
    use std::sync::{Condvar,mpsc};
    use std::time::Duration;
    let gate=Arc::new((Mutex::new(false),Condvar::new()));
    let hold=gate.clone();
    let (entered,waiting)=mpsc::channel();
    let lookups=Arc::new(AtomicUsize::new(0));
    let seen=Arc::new(AtomicUsize::new(0));
    let count=seen.clone();
    let mut handlers=HashMap::<String,DeskHandler>::new();
    handlers.insert("appearance:set".into(),Arc::new(move |_,_| { count.fetch_add(1,Ordering::SeqCst); Ok(DeskValue::Json(json!(true))) }));
    let host=Arc::new(DeskHost::new(DeskHostDeps {
        handlers: Arc::new(Mutex::new(handlers)),
        window: Arc::new(move || {
            if lookups.fetch_add(1,Ordering::SeqCst)==1 {
                entered.send(()).unwrap();
                let (lock,cv)=&*hold;
                let (open,_)=cv.wait_timeout_while(lock.lock().unwrap(),Duration::from_secs(30),|open| !*open).unwrap();
                assert!(*open,"held sender was not released");
            }
            Some(DeskWindow{destroyed:false,web_contents:DeskSender{id:1,main_frame_id:1,process_id:1,destroyed:false}})
        }),
        tell:Arc::new(|_,_|true),
        cover:Arc::new(|_|{}),
        hello:Arc::new(||Ok(DeskHelloInfo{version:"1".into(),computer:"Desk".into(),theme:"dark".into()})),
        waiting:Arc::new(Vec::new),
        changed:None,
    }));
    host.handle("old",&[DeskAsk::Take{id:"take".into()}]);
    let h=host.clone();
    let task=std::thread::spawn(move || h.handle("old",&[call_ask("act","appearance:set",&[])]));
    waiting.recv_timeout(Duration::from_secs(30)).unwrap();
    host.handle("new",&[DeskAsk::Take{id:"take".into()}]);
    *gate.0.lock().unwrap()=true; gate.1.notify_all();
    task.join().unwrap();
    assert_eq!(seen.load(Ordering::SeqCst),0,"the old browser never starts its queued action");
}

#[test]
fn job220_desk_live_frame_drops_refusal_if_browser_revoked_during_preflight() {
    use crate::phone_anywhere::DeskCallbacks;
    use std::sync::{Condvar,mpsc};
    use std::time::Duration;
    let gate=Arc::new((Mutex::new(false),Condvar::new()));
    let hold=gate.clone();
    let (entered,waiting)=mpsc::channel();
    let told=Arc::new(Mutex::new(Vec::<DeskTell>::new()));
    let sent=told.clone();
    let seen=Arc::new(AtomicUsize::new(0));
    let count=seen.clone();
    let mut handlers=HashMap::<String,DeskHandler>::new();
    handlers.insert("appearance:set".into(),Arc::new(move |_,_|{count.fetch_add(1,Ordering::SeqCst);Ok(DeskValue::Json(json!(true)))}));
    let host=Arc::new(DeskHost::new(DeskHostDeps{
        handlers: Arc::new(Mutex::new(handlers)),
        window:Arc::new(move || {
            entered.send(()).unwrap();
            let (lock,cv)=&*hold;
            let (open,_)=cv.wait_timeout_while(lock.lock().unwrap(),Duration::from_secs(30),|open| !*open).unwrap();
            assert!(*open);
            Some(DeskWindow{destroyed:false,web_contents:DeskSender{id:1,main_frame_id:1,process_id:1,destroyed:false}})
        }),
        tell:Arc::new(move |_,items|{sent.lock().unwrap().extend_from_slice(items);true}),
        cover:Arc::new(|_|{}),
        hello:Arc::new(||Ok(DeskHelloInfo{version:"1".into(),computer:"Desk".into(),theme:"dark".into()})),
        waiting: Arc::new(Vec::new),
        changed:None,
    }));
    host.frame("old",vec![json!({"kind":"take","id":"take"})]);
    let h=host.clone();
    let frame=std::thread::spawn(move ||h.frame("old",vec![json!({"kind":"call","id":"revoked","channel":"appearance:set","args":"[]"})]));
    waiting.recv_timeout(Duration::from_secs(30)).unwrap();
    host.frame("new",vec![json!({"kind":"take","id":"new"})]);
    *gate.0.lock().unwrap()=true; gate.1.notify_all();
    frame.join().unwrap();
    host.flush();
    assert_eq!(seen.load(Ordering::SeqCst),0);
    assert!(find_answer(&told.lock().unwrap(),"revoked").is_none());
}

// The paired frame worker, not a lane name, is the witness. Each held
// callback announces entry before waiting on its test-owned release.
mod job223_lanes {
    use super::*;
    use crate::phone_anywhere::DeskCallbacks;
    use std::sync::mpsc;
    use std::time::{Duration,Instant};
    const WAIT: Duration=Duration::from_secs(30);

    struct Rig {
        host: Arc<DeskHost>,
        heard: mpsc::Receiver<Vec<DeskTell>>,
    }
    impl Rig {
        fn new(handlers: HashMap<String,DeskHandler>)->Self {
            let (told,heard)=mpsc::channel();
            let window=DeskWindow{destroyed:false,web_contents:DeskSender{id:1,main_frame_id:1,process_id:1,destroyed:false}};
            let host=Arc::new(DeskHost::new(DeskHostDeps{
                handlers:Arc::new(Mutex::new(handlers)),
                window:Arc::new(move||Some(window.clone())),
                tell:Arc::new(move|_,items|{let _=told.send(items.to_vec());true}),
                cover:Arc::new(|_|{}),hello:Arc::new(||Ok(DeskHelloInfo{version:"1".into(),computer:"Desk".into(),theme:"dark".into()})),
                waiting:Arc::new(Vec::new),changed:None,
            }));
            Self{host,heard}
        }
        fn call(id:&str,channel:&str,args:Value)->Value{
            json!({"kind":"call","id":id,"channel":channel,"args":args.to_string()})
        }
        fn frame(&self,asks:Vec<Value>){
            let host=self.host.clone();
            let (returned,done)=mpsc::channel();
            let worker=std::thread::spawn(move||{host.frame("browser",asks);let _=returned.send(());});
            done.recv_timeout(WAIT).expect("paired frame reader must not wait on a held callback");
            worker.join().unwrap();
        }
        fn answer(&self,id:&str){
            let until=Instant::now()+WAIT;
            loop{
                let items=self.heard.recv_timeout(until.saturating_duration_since(Instant::now()))
                    .unwrap_or_else(|_|panic!("{id} did not answer while the other callback was held"));
                if let Some(answer)=find_answer(&items,id){
                    assert!(matches!(answer,DeskTell::ResOk{..}),"{id} must succeed: {answer:?}");
                    return;
                }
            }
        }
    }
    fn immediate()->DeskHandler{Arc::new(|_,_|Ok(DeskValue::Json(json!(true))))}
    fn held(name:&'static str,entered:mpsc::Sender<&'static str>)->(mpsc::Sender<()>,DeskHandler){
        let (release,wait)=mpsc::channel();
        let wait=Mutex::new(wait);
        let callback=Arc::new(move|_:&DeskEvent,_:&[DeskValue]|{
            let _=entered.send(name);
            // A panicking witness drops release; the stand-in can unwind
            // without leaving a test worker hung for the package lifetime.
            wait.lock().unwrap().recv_timeout(WAIT+WAIT).map_err(|_|"Fixture released".to_owned())?;
            Ok(DeskValue::Json(json!(name)))
        });
        (release,callback)
    }

    // Electron desk-host.ts:152–153 dispatches the frame's calls without
    // holding unrelated replies behind a model. The exact comparison gate
    // must still preserve its own browser's already accepted mutation order.
    #[test]
    fn job223_a1_comparison_calls_keep_their_own_fifo_without_holding_another_comparison() {
        let (entered,heard)=mpsc::channel();
        let (draft,draft_handler)=held("first A",entered.clone());
        let (later,later_handler)=held("second A",entered.clone());
        let (other,other_handler)=held("B",entered.clone());
        let rig=Rig::new(HashMap::from([
            ("compare:draft-points".into(),draft_handler),
            ("compare:keep".into(),later_handler),
            ("compare:add-model".into(),other_handler),
            ("folder:commit-draft".into(),immediate()),
            ("appearance:set".into(),immediate()),
            ("codex-mission:cancel".into(),immediate()),
        ]));
        rig.frame(vec![json!({"kind":"take","id":"take"}),Rig::call("first","compare:draft-points",json!([{"compareId":"cmp_A"}]))]);
        assert_eq!(heard.recv_timeout(WAIT),Ok("first A"));
        // Same comparison first, then a different recorded comparison:
        // the free worker must skip A's pending Keep without running it.
        rig.frame(vec![Rig::call("second","compare:keep",json!(["cmp_A","a"])),
                       Rig::call("other","compare:add-model",json!([{"compareId":"cmp_B"}]))]);
        assert_eq!(heard.recv_timeout(WAIT),Ok("B"));
        rig.frame(vec![Rig::call("commit","folder:commit-draft",json!([{}]))]);
        rig.answer("commit");
        rig.frame(vec![Rig::call("ordinary","appearance:set",json!(["dark"]))]);
        rig.answer("ordinary");
        rig.frame(vec![Rig::call("stop","codex-mission:cancel",json!([{}]))]);
        rig.answer("stop");
        // B has finished, but A's retry still must not leap over A's draft.
        other.send(()).unwrap();
        rig.answer("other");
        assert!(heard.try_recv().is_err(),"the next call of A is still held by the first");
        draft.send(()).unwrap();
        assert_eq!(heard.recv_timeout(WAIT),Ok("second A"));
        later.send(()).unwrap();
        rig.answer("second");
    }

    #[test]
    fn job223_a1_slow_read_flood_does_not_hold_the_window_reads_or_urgent_stop() {
        let (entered,heard)=mpsc::channel();
        let (gh,gh_handler)=held("gh",entered.clone());
        let (pdf,pdf_handler)=held("pdf",entered.clone());
        let (import,import_handler)=held("import",entered.clone());
        let (skill,skill_handler)=held("skill",entered);
        let rig=Rig::new(HashMap::from([
            ("github-issues:list".into(),gh_handler),
            ("pdf:pages".into(),pdf_handler),
            ("session-import:list".into(),import_handler),
            ("skill-library:preview".into(),skill_handler),
            ("appearance:get".into(),immediate()),
            ("codex-mission:cancel".into(),immediate()),
        ]));
        rig.frame(vec![json!({"kind":"take","id":"take"}),
            Rig::call("gh","github-issues:list",json!([])),
            Rig::call("pdf","pdf:pages",json!(["fixture.pdf"])),
            Rig::call("import","session-import:list",json!([])),
            Rig::call("skill","skill-library:preview",json!(["fixture"]))]);
        let mut first=[heard.recv_timeout(WAIT).unwrap(),heard.recv_timeout(WAIT).unwrap()];
        first.sort();
        assert_eq!(first,["gh","pdf"],"the two bounded slow readers take the first work");
        rig.frame(vec![Rig::call("appearance","appearance:get",json!([]))]);
        rig.answer("appearance");
        rig.frame(vec![Rig::call("stop","codex-mission:cancel",json!([{}]))]);
        rig.answer("stop");
        // No read or callback was bypassed or lost.
        gh.send(()).unwrap();pdf.send(()).unwrap();
        let mut second=[heard.recv_timeout(WAIT).unwrap(),heard.recv_timeout(WAIT).unwrap()];
        second.sort();assert_eq!(second,["import","skill"]);
        import.send(()).unwrap();skill.send(()).unwrap();
    }

    #[test]
    fn job223_a1_a_slow_ordered_project_press_does_not_hold_the_paired_frame() {
        let (entered,heard)=mpsc::channel();
        let (git,git_handler)=held("git",entered.clone());
        let (send,send_handler)=held("send",entered);
        let rig=Rig::new(HashMap::from([
            ("folder:commit".into(),git_handler),
            ("codex-mission:start".into(),send_handler),
            ("codex-mission:cancel".into(),immediate()),
        ]));
        // desk_access allows an ordinary commit only, not push/PR.
        rig.frame(vec![json!({"kind":"take","id":"take"}),
            Rig::call("git","folder:commit",json!(["Fixture commit","commit",["file.txt"]]))]);
        assert_eq!(heard.recv_timeout(WAIT),Ok("git"));
        rig.frame(vec![Rig::call("send","codex-mission:start",json!([{}]))]);
        rig.frame(vec![Rig::call("stop","codex-mission:cancel",json!([{}]))]);
        rig.answer("stop");
        // Do not let a Send cross the preceding unbound project mutation.
        assert!(heard.try_recv().is_err());
        git.send(()).unwrap();
        assert_eq!(heard.recv_timeout(WAIT),Ok("send"));
        send.send(()).unwrap();
        rig.answer("send");
    }

    #[test]
    fn job223_a1_the_actual_connector_reader_cannot_fill_the_ordinary_read_pool() {
        use crate::connector_reader::{Reader,Read,READ_TIMEOUT};
        let (entered,heard)=mpsc::channel();
        let (release,wait)=mpsc::channel();
        let wait=Mutex::new(wait);
        let reader=Reader::new(Box::new(move|limit|{
            assert_eq!(limit,READ_TIMEOUT);
            entered.send(()).unwrap();
            wait.lock().unwrap().recv_timeout(WAIT+WAIT).ok()?;
            Some(Read::Text("No MCP servers configured.".into()))
        }),Box::new(||100));
        let handler:DeskHandler=Arc::new(move|_,_|Ok(DeskValue::Json(reader.desk_list())));
        let rig=Rig::new(HashMap::from([
            ("connectors:list".into(),handler),
            ("appearance:get".into(),immediate()),
            ("codex-mission:cancel".into(),immediate()),
        ]));
        let mut asks=vec![json!({"kind":"take","id":"take"})];
        for n in 0..4 {asks.push(Rig::call(&format!("connector-{n}"),"connectors:list",json!([])));}
        rig.frame(asks);
        heard.recv_timeout(WAIT).expect("the real connector reader calls its held CLI port");
        rig.frame(vec![Rig::call("appearance","appearance:get",json!([]))]);
        rig.answer("appearance");
        rig.frame(vec![Rig::call("stop","codex-mission:cancel",json!([{}]))]);
        rig.answer("stop");
        release.send(()).unwrap();
        // The real Reader serializes the port and all deferred callbacks
        // use its same successful receipt.
        let mut ids=std::collections::HashSet::new();
        let deadline=Instant::now()+WAIT;
        while ids.len()<4 {
            for item in rig.heard.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("all connector answers return") {
                if let DeskTell::ResOk{id,value}=item && id.starts_with("connector-") {
                    assert_eq!(serde_json::from_str::<Value>(&value).unwrap()["ok"],true);
                    assert!(ids.insert(id));
                }
            }
        }
        assert!(heard.try_recv().is_err(),"one actual connector CLI reading");
    }

    #[test]
    fn job223_a1_local_ipc_and_large_undo_reads_do_not_fill_the_ordinary_pool() {
        for (channel,args) in [
            ("locust-mcp:get",json!([])),("locust-mcp:claude-app",json!([])),
            ("agent-accounts:call",json!([{"kind":"list"}])),
            ("turn-undo:state",json!([["run_fixture"]])),
        ] {
            let (entered,heard)=mpsc::channel();
            let (release,handler)=held("local",entered);
            let rig=Rig::new(HashMap::from([
                (channel.into(),handler),("appearance:get".into(),immediate()),("codex-mission:cancel".into(),immediate()),
            ]));
            let mut asks=vec![json!({"kind":"take","id":"take"})];
            for n in 0..4 {asks.push(Rig::call(&format!("local-{n}"),channel,args.clone()));}
            rig.frame(asks);
            assert_eq!(heard.recv_timeout(WAIT),Ok("local"));
            assert_eq!(heard.recv_timeout(WAIT),Ok("local"));
            rig.frame(vec![Rig::call("appearance","appearance:get",json!([]))]);
            rig.answer("appearance");
            rig.frame(vec![Rig::call("stop","codex-mission:cancel",json!([{}]))]);
            rig.answer("stop");
            for _ in 0..4 {release.send(()).unwrap();}
        }
    }

    #[test]
    fn job223_a1_a_bundled_side_question_does_not_hold_the_paired_reader() {
        let (entered,heard)=mpsc::channel();
        let (question,handler)=held("side",entered);
        let rig=Rig::new(HashMap::from([
            ("side:ask".into(),handler),("codex-mission:cancel".into(),immediate()),
        ]));
        rig.frame(vec![json!({"kind":"take","id":"take"}),
            Rig::call("side","side:ask",json!(["m_fixture","Question",1]))]);
        assert_eq!(heard.recv_timeout(WAIT),Ok("side"));
        rig.frame(vec![Rig::call("stop","codex-mission:cancel",json!([{}]))]);
        rig.answer("stop");
        question.send(()).unwrap();
        rig.answer("side");
    }

    // The existing maker owners can run CLI/Git or read their stores.
    // Each actual desk callback must use the bounded I/O read lane; the
    // held callback does not retain the frame, ordinary reads or Stop.
    #[test]
    fn job224_b_each_maker_read_uses_the_slow_lane_without_holding_presentation_or_stop(){
        for &channel in crate::desk_maker_cloud::CHANNELS{
            let(entered,heard)=mpsc::channel();let(release,wait)=mpsc::channel();
            let wait=Mutex::new(wait);
            let handler:DeskHandler=Arc::new(move|_,_|{
                entered.send(std::thread::current().name().unwrap_or_default().to_owned()).unwrap();
                wait.lock().unwrap().recv_timeout(WAIT).map_err(|_|"Fixture released".to_owned())?;
                Ok(DeskValue::Json(json!(true)))
            });
            let rig=Rig::new(HashMap::from([
                (channel.into(),handler),("appearance:get".into(),immediate()),("codex-mission:cancel".into(),immediate())
            ]));
            rig.frame(vec![json!({"kind":"take","id":"take"}),Rig::call("maker",channel,json!([]))]);
            let lane=heard.recv_timeout(WAIT).unwrap();
            rig.frame(vec![Rig::call("appearance","appearance:get",json!([]))]);rig.answer("appearance");
            rig.frame(vec![Rig::call("stop","codex-mission:cancel",json!([{}]))]);rig.answer("stop");
            release.send(()).unwrap();rig.answer("maker");
            assert_eq!(lane,"locust-desk-io-read","{channel}");
        }
    }

    /// Each of these asks a program, the network or a big folder, so it takes one of the slow readers, never one of
    /// the four the window's own answers come from.
    #[test]
    fn reads_that_wait_on_something_outside_take_the_slow_readers() {
        for channel in ["voice:ready", "usage:read", "connectors:list", "teammate:setup", "teammates:spend"] {
            let (entered, heard) = mpsc::channel();
            let handler: DeskHandler = Arc::new(move |_, _| {
                entered.send(std::thread::current().name().unwrap_or_default().to_owned()).unwrap();
                Ok(DeskValue::Json(json!(true)))
            });
            let rig = Rig::new(HashMap::from([(channel.into(), handler)]));
            rig.frame(vec![json!({ "kind": "take", "id": "take" }), Rig::call("read", channel, json!([]))]);
            assert_eq!(heard.recv_timeout(WAIT).unwrap(), "locust-desk-io-read", "{channel}");
            rig.answer("read");
        }
    }

    // C registers these two read callbacks through the same Scout owner.
    // Prove each one cannot fill the four ordinary presentation slots.
    #[test]
    fn job223_c_scout_slow_read_does_not_hold_the_browser_window() {
        for channel in ["scout:log","scout:away-status"] {
            let (entered,heard)=mpsc::channel();
            let (release,handler)=held("scout",entered);
            let rig=Rig::new(HashMap::from([
                (channel.into(),handler),
                ("appearance:get".into(),immediate()),
                ("codex-mission:cancel".into(),immediate()),
            ]));
            let mut asks=vec![json!({"kind":"take","id":"take"})];
            for n in 0..4 {
                asks.push(Rig::call(&format!("scout-{n}"),channel,json!([])));
            }
            rig.frame(asks);
            assert_eq!(heard.recv_timeout(WAIT),Ok("scout"));
            assert_eq!(heard.recv_timeout(WAIT),Ok("scout"));
            rig.frame(vec![Rig::call("appearance","appearance:get",json!([]))]);
            rig.answer("appearance");
            rig.frame(vec![Rig::call("stop","codex-mission:cancel",json!([{}]))]);
            rig.answer("stop");
            for _ in 0..4 {release.send(()).unwrap();}
        }
    }

    #[test]
    fn job223_c_a_bundled_scout_post_does_not_hold_the_paired_reader() {
        let (entered,heard)=mpsc::channel();
        let (post,handler)=held("post",entered);
        let rig=Rig::new(HashMap::from([
            ("scout:post".into(),handler),
            ("codex-mission:cancel".into(),immediate()),
        ]));
        rig.frame(vec![json!({"kind":"take","id":"take"}),
            Rig::call("post","scout:post",json!(["card_fixture"]))]);
        assert_eq!(heard.recv_timeout(WAIT),Ok("post"));
        rig.frame(vec![Rig::call("stop","codex-mission:cancel",json!([{}]))]);
        rig.answer("stop");
        post.send(()).unwrap();
        rig.answer("post");
    }

    // Rerun confirmation targets the original comparison, not the new
    // measurement's id. Its Stop remains the exact urgent existing road.
    #[test]
    fn job223_a1_rerun_and_confirmation_share_the_original_comparison_lane() {
        let (entered,heard)=mpsc::channel();
        let (run,run_handler)=held("run",entered.clone());
        let (checked,checked_handler)=held("checked",entered.clone());
        let (other,other_handler)=held("other",entered);
        let rig=Rig::new(HashMap::from([
            ("compare:rerun".into(),run_handler),
            ("compare:rerun-checked".into(),checked_handler),
            ("compare:retry".into(),other_handler),
            ("compare:rerun-stop".into(),immediate()),
        ]));
        rig.frame(vec![json!({"kind":"take","id":"take"}),Rig::call("run","compare:rerun",json!(["cmp_A",2,true]))]);
        assert_eq!(heard.recv_timeout(WAIT),Ok("run"));
        rig.frame(vec![Rig::call("checked","compare:rerun-checked",json!(["cmp_A","cmp_measurement"])),
                       Rig::call("other","compare:retry",json!(["cmp_B","a"]))]);
        assert_eq!(heard.recv_timeout(WAIT),Ok("other"));
        rig.frame(vec![Rig::call("stop","compare:rerun-stop",json!(["cmp_A"]))]);
        rig.answer("stop");
        other.send(()).unwrap();
        rig.answer("other");
        assert!(heard.try_recv().is_err());
        run.send(()).unwrap();
        assert_eq!(heard.recv_timeout(WAIT),Ok("checked"));
        checked.send(()).unwrap();
        rig.answer("checked");
    }
    #[test]
    fn job223_a1_a_held_pr_watch_keeps_its_order_but_not_the_ordinary_actions() {
        let (entered,heard)=mpsc::channel();
        let (on,watch)=held("watch",entered.clone());
        let (off,unwatch)=held("unwatch",entered);
        let watch_handler:DeskHandler=Arc::new(move|event,args|{
            match args.get(1) {
                Some(DeskValue::Json(Value::Bool(true)))=>watch(event,args),
                _=>unwatch(event,args),
            }
        });
        let rig=Rig::new(HashMap::from([
            ("folder:pull-request-watch".into(),watch_handler),
            ("appearance:set".into(),immediate()),
            ("codex-mission:cancel".into(),immediate()),
        ]));
        let url="https://github.com/fixture/project/pull/1"; // public-guard: allow
        rig.frame(vec![json!({"kind":"take","id":"take"}),Rig::call("watch","folder:pull-request-watch",json!([url,true]))]);
        assert_eq!(heard.recv_timeout(WAIT),Ok("watch"));
        rig.frame(vec![Rig::call("unwatch","folder:pull-request-watch",json!([url,false]))]);
        rig.frame(vec![Rig::call("ordinary","appearance:set",json!(["dark"]))]);
        rig.answer("ordinary");
        rig.frame(vec![Rig::call("stop","codex-mission:cancel",json!([{}]))]);
        rig.answer("stop");
        assert!(heard.try_recv().is_err(),"the second watch change cannot cross the first");
        on.send(()).unwrap();
        assert_eq!(heard.recv_timeout(WAIT),Ok("unwatch"));
        off.send(()).unwrap();
        rig.answer("unwatch");
    }

}
