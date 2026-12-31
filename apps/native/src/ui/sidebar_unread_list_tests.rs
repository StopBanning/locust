//! A read of the conversation list that fails leaves the list on screen (Electron App.tsx:1536–1541: "A failed read is
//! not an empty ledger … replacing known missions with [] on a transient read failure would erase the record").
use super::*;

const ERROR: &str = "Local conversations could not be read.";

fn drawn(rt: &rune::Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn window(mut s: State) -> rune::Runtime<State> {
    s.demo = true;
    let mut rt = rune::Runtime::new(s, |s, _| sidebar(s, &Palette::new(true)), (280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn a_read_fails(rt: &mut rune::Runtime<State>) {
    let (wake, woke) = std::sync::mpsc::channel();
    rt.update(|s, _| {
        s.recents.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
        s.recents.request_staged((), |(), _| Err(ERROR.to_owned()));
    });
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while rt.state.recent_error.is_none() {
        assert!(std::time::Instant::now() < until, "the failed read lands");
        let _ = woke.recv_timeout(std::time::Duration::from_millis(50));
        rt.update(|s, tx| { crate::land_recent(s, tx, 0.0); });
    }
    rt.frame(0.0);
}

#[test]
fn a_failed_read_of_the_list_leaves_the_conversations_that_were_there() {
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    s.ledger_available = true;
    let summaries = s.ledger_summaries.len();
    let mut rt = window(s);
    assert!(drawn(&rt, "conversation-open-sample-1"));
    let walked = drawn_missions(&rt.state).len();
    a_read_fails(&mut rt);
    assert_eq!(rt.elements().iter().find(|e| e.key.as_deref() == Some("sidebar-list-unread")).and_then(|e| e.text.clone()).as_deref(), Some(ERROR));
    assert!(drawn(&rt, "conversation-open-sample-1"), "the list is still there to use");
    assert_eq!(drawn_missions(&rt.state).len(), walked, "and the keys still walk it");
    assert!(rt.state.ledger_available, "a row still opens from its own record");
    assert_eq!(rt.state.ledger_summaries.len(), summaries);
}

#[test]
fn a_failed_first_read_says_so_and_nothing_else() {
    let mut rt = window(State { ledger_available: true, ..State::default() });
    a_read_fails(&mut rt);
    let words: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    assert!(words.iter().any(|w| w == ERROR), "{words:?}");
    assert!(!words.iter().any(|w| w == "No recent conversations." || w == "Loading…"), "{words:?}");
    // The list's empty line ("No conversations yet. …") is not drawn beside it: nothing is known to be empty.
    assert!(!drawn(&rt, "sidebar-empty-list"), "a failed read is not also an empty list: {words:?}");
    assert!(!rt.state.ledger_available);
}
