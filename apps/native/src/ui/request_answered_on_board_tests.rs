//! Electron's `a-request-is-answered-on-the-board.test.tsx`, case by case, on the Board the window draws
//! (`board_view`): a command is shown whole with where it runs, Allow once and Deny; anything else opens the
//! conversation; a conversation with no request is the card it was.
use super::*;

const LONG: &str = r#"python -m pytest -q tests/test_prices.py tests/test_cart.py --maxfail=1 --disable-warnings -k "total and not slow and not network""#;

fn board(asks: &[(&str, &str, &str, Option<&str>, Option<&str>)]) -> rune::Runtime<State> {
    let mut s = State::default();
    s.teammates.push(Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Code & Migrations".into(), runtime: Some("codex".into()),
        model: None, account: None, busy: false, runs_in: "edit".into(), folder: None });
    for (id, title) in [("m_run", "Run the price tests"), ("m_edit", "Fix the cart total")] {
        s.recent.push(ConversationRow { id: id.into(), title: title.into(), teammate: "Wren".into(), started_by: "native".into(),
            state: "running".into(), updated: "2026-10-04T05:58:00.000Z".into() });
    }
    s.home.waiting_for.insert("m_run".into(), "Run a command".into());
    s.home.waiting_for.insert("m_edit".into(), "Change src/cart.py".into());
    for (mission, approval, kind, command, where_) in asks {
        s.home.asks.insert((*mission).into(), BoardAsk { approval_id: (*approval).into(), kind: (*kind).into(),
            command: command.map(Into::into), where_: where_.map(Into::into), shown: std::time::Instant::now() });
    }
    let mut rt = rune::Runtime::new(s, |s, _| board_view(s, &Palette::new(true)), (1100.0, 1400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn said(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text.or(e.label)).collect()
}

fn ask_marks(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with("board-request-")).collect()
}

#[test]
fn a_command_is_shown_whole_with_where_and_allow_once_and_deny() {
    // case: shows a command whole, where it runs, and Allow once and Deny
    let rt = board(&[("m_run", "ap_1", "command", Some(LONG), Some("C:/acme-storefront"))]);
    assert_eq!(ask_marks(&rt), ["board-request-ap_1"]);
    let words = said(&rt);
    // Whole, never the 90-character line the title bar's list uses.
    // Held at its flags with word joiners, but every character of it there.
    assert!(words.iter().any(|w| w.replace('\u{2060}', "") == LONG), "{words:?}");
    assert!(words.iter().any(|w| w == "in C:/acme-storefront"));
    assert!(words.iter().any(|w| w == "Allow once"));
    assert!(words.iter().any(|w| w == "Deny"));
    assert!(words.iter().any(|w| w.contains("wants to run")));
    assert!(!words.iter().any(|w| w.to_lowercase().contains("always")));
}

#[test]
fn anything_it_cannot_show_whole_opens_the_conversation() {
    // case: opens the conversation for anything it cannot show whole
    let mut rt = board(&[("m_edit", "ap_2", "file-change", None, Some("C:/acme-storefront")), ("m_run", "ap_3", "question", None, None)]);
    let words = said(&rt);
    assert!(words.iter().any(|w| w == "Review"));
    assert!(words.iter().any(|w| w == "Answer"));
    assert!(!words.iter().any(|w| w == "Allow once"));
    assert!(words.iter().any(|w| w == "Change src/cart.py"));
    // Review opens that conversation.
    let review = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Review")).unwrap();
    let (x, y) = (review.rect[0] + review.rect[2] / 2.0, review.rect[1] + review.rect[3] / 2.0);
    crate::pages::show(&mut rt.state, crate::pages::Page::Board);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert_eq!(rt.state.open_when_listed.as_ref().map(|(id, _)| id.as_str()), Some("m_edit"));
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Board));
}

#[test]
fn a_conversation_without_a_request_is_the_card_it_was() {
    // case: leaves a conversation without a request as the card it was
    let rt = board(&[]);
    assert!(ask_marks(&rt).is_empty());
    let words = said(&rt);
    assert!(words.iter().any(|w| w == "Run the price tests") && words.iter().any(|w| w == "Fix the cart total"));
    assert!(!words.iter().any(|w| w == "Allow once" || w == "Review" || w == "Answer"));
}

// App.tsx:4082–4105 and BoardScreen.tsx:165–174: the answer goes to the
// host asynchronously, and a refusal keeps the exact card usable.
#[test]
fn job210_board_answer_waits_away_from_the_window_and_keeps_a_refused_card() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;
    use locust_core::engine_api::EngineApi;

    struct HeldAnswer {
        window: std::thread::ThreadId,
        seen: mpsc::Sender<(String, approval::Decision, std::thread::ThreadId)>,
        release: Mutex<mpsc::Receiver<Result<(), String>>>,
        waiting: Mutex<Vec<approval::Request>>,
    }
    impl EngineApi for HeldAnswer {
        fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
            Some(locust_core::engine_api::PresentationReads::from_local(self))
        }
        fn send(&self, _: native::Send, _: native::Origin) -> Result<locust_core::engine::Started, String> { unreachable!() }
        fn stop(&self, _: &str) -> Result<String, String> { unreachable!() }
        fn owns(&self, _: &str) -> bool { false }
        fn running(&self) -> Vec<String> { vec![] }
        fn waiting(&self) -> Vec<approval::Request> { self.waiting.lock().unwrap().clone() }
        fn decide(&self, id: &str, decision: approval::Decision, _: Option<String>) -> Result<(), String> {
            let here = std::thread::current().id();
            self.seen.send((id.to_owned(), decision, here)).unwrap();
            // The old path fails promptly instead of hanging the test harness.
            if here == self.window { return Err("Asked on the window thread.".into()); }
            let result = self.release.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            if result.is_ok() { self.waiting.lock().unwrap().retain(|card| card.approval_id != id); }
            result
        }
        fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
        fn save_rule_and_decide(&self, _: &approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { unreachable!() }
        fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
        fn shut_down(&self) {}
        fn wait_for_shutdown(&self) {}
        fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
    }

    const CHILD: &str = "LOCUST_BOARD_ANSWER_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("{}::job210_board_answer_waits_away_from_the_window_and_keeps_a_refused_card", module_path!());
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(result.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&result.stderr));
        return;
    }

    let (asked, observed) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let (wake, woke) = mpsc::channel();
    let here = std::thread::current().id();
    let mut s = State::default();
    board_scene(&mut s);
    s.home.asks.get_mut("m_ask").unwrap().shown -= Duration::from_secs(1);
    // The test mounts only the Board and a text field. No other agent jobs,
    // but the same setup and data-wake receipt road as an actual window.
    s.demo = true;
    s.engine = Some(Kind::Native);
    s.browser.initialized = true;
    let host = Arc::new(HeldAnswer {
        window: here, seen: asked, release: Mutex::new(held),
        waiting: Mutex::new(s.pending_approvals.clone()),
    });
    locust_core::engine_api::install(host).unwrap();
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
    let mut rt = rune::Runtime::new(s, |s, _| {
        col().w_full().child(rune::text_input(&s.draft, type_::BODY).key("held-board-draft").w(320.0)
            .on_edit(|s: &mut State| &mut s.draft))
            .child(board_view(s, &Palette::new(true)))
    }, (1100.0, 1400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let press = |rt: &mut rune::Runtime<State>, key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on the Board"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..5 { rt.frame(0.05); }
    };
    let enabled = |rt: &rune::Runtime<State>, key: &str| {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap().focusable
    };
    const ALLOW: &str = "board-allow-m_ask";
    const REFUSE: &str = "board-deny-m_ask";
    while woke.try_recv().is_ok() {}
    press(&mut rt, ALLOW);
    let (id, answer, thread) = observed.recv_timeout(Duration::from_secs(30)).expect("the real Allow button sends a request");
    assert_eq!((id.as_str(), answer), ("ask_demo", approval::Decision::ApproveOnce));
    assert_ne!(thread, here, "the answer waits on the worker, not in the window");
    assert!(!enabled(&rt, ALLOW) && !enabled(&rt, REFUSE), "both choices of this card wait");
    press(&mut rt, REFUSE);
    press(&mut rt, ALLOW);
    assert!(observed.try_recv().is_err(), "neither press sends a second answer");
    press(&mut rt, "held-board-draft");
    rt.key(rune::Key::Text("still typing".into()).into());
    rt.frame(0.02);
    assert_eq!(rt.state.draft.text, "still typing");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("still typing")));
    while woke.try_recv().is_ok() {}
    release.send(Err("The answer was refused.".into())).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).expect("the refused answer wakes the window");
    rt.update_if(|s, tx| crate::poll_data(s, 0.2, tx));
    rt.frame(0.05);
    assert!(rt.find("board-request-ask_demo").is_some());
    assert!(enabled(&rt, ALLOW) && enabled(&rt, REFUSE), "refusal leaves the very same card answerable again");
    assert_eq!(rt.state.approval_notice.as_deref(), Some("The answer was refused."));
    press(&mut rt, REFUSE);
    let (id, answer, thread) = observed.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!((id.as_str(), answer), ("ask_demo", approval::Decision::Deny));
    assert_ne!(thread, here);
    while woke.try_recv().is_ok() {}
    release.send(Ok(())).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).expect("the accepted answer wakes the window");
    rt.update_if(|s, tx| crate::poll_data(s, 0.3, tx));
    for _ in 0..5 { rt.frame(0.05); }
    assert!(rt.find("board-request-ask_demo").is_none(), "only a delivered answer retires its card");
    assert!(rt.find("board-card-m_live").is_some(), "an unrelated conversation is not removed");
    assert!(observed.try_recv().is_err());
}
