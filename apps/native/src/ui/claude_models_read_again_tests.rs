//! index.ts:3382-3387 (`adoptClaudeListed`, then `models-changed`): once Claude Code's handshake has listed its models,
//! the catalog is set aside and the window reads the models again, so the picker is given Claude Code's names. The
//! list the composer shows stays on screen until its new reading lands; the others are read when next shown.
use super::*;
use locust_core::engine::{Model, Models};

thread_local! {
    static ASKED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The models read stand-in is the thread's: put back after.
struct PutBack;
impl Drop for PutBack {
    fn drop(&mut self) {
        crate::MODEL_REQUEST.with(|r| r.set(None));
    }
}

fn listing(runtime: &str, id: &str, name: &str) -> Vec<Models> {
    vec![Models {
        runtime: runtime.into(),
        teammate: None,
        model: None,
        effort: None,
        models: vec![Model { id: id.into(), name: name.into(), efforts: vec![] }],
    }]
}

#[test]
fn once_claude_code_lists_its_models_the_window_reads_the_shown_list_again_and_keeps_it_until_then() {
    // What Claude Code lists is the session's: this test keeps it, and the window's read-again count, to its own thread.
    let _own = locust_core::models::own_claude_listed_for_this_thread();
    let _put_back = PutBack;
    crate::MODEL_REQUEST.with(|r| r.set(Some(|_, id| ASKED.with(|a| a.borrow_mut().push(id)))));
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm_wren".into(), name: "Wren".into(), role: "Code".into(), runtime: Some("claude".into()),
        model: Some("haiku".into()), account: None, busy: false, runs_in: "ask".into(), folder: None,
    });
    s.selected = 0;
    s.conversations.insert("tm_wren".into(), Conversation::default());
    s.models.insert("tm_wren".into(), listing("claude", "haiku", "Haiku 5.5"));
    s.models.insert("tm_other".into(), listing("claude", "haiku", "Haiku 5.5"));
    super::poll(&mut s);
    assert!(ASKED.with(|a| a.borrow().is_empty()), "nothing listed yet: nothing read again");
    assert!(locust_core::models::adopt_claude_listed(vec![serde_json::json!(
        {"value": "haiku", "resolvedModel": "claude-haiku-6", "displayName": "Haiku 6"}
    )]));
    super::poll(&mut s);
    assert_eq!(ASKED.with(|a| a.borrow().clone()), ["tm_wren"], "the shown list is read again");
    assert!(s.models.contains_key("tm_wren"), "and stays on screen until its new reading lands");
    assert!(!s.models.contains_key("tm_other"), "the others are read when next shown");
    super::poll(&mut s);
    assert_eq!(ASKED.with(|a| a.borrow().len()), 1, "once for each new list");
}

// main/index.ts:6924–6944 retries the listing when Claude Code becomes ready after the first read.
#[test]
fn window_asks_for_claudes_picker_when_discovery_finishes_after_the_first_read() {
    use locust_core::agents::{Auth, Found, Probe};
    let folder = std::env::temp_dir().join(format!("locust-claude-picker-{}-{}",
        std::process::id(), locust_core::invariants::unique_nanos()));
    let mut s = State::default();
    s.data = Some(locust_core::store::Store::new(folder.join("native"), folder.join("desktop")).unwrap());
    let (sent, heard) = std::sync::mpsc::channel();
    let reader = |sent: std::sync::mpsc::Sender<bool>| {
        move |_: &locust_core::store::Store, _: &std::path::Path, ready, _: Option<rune::Waker>| {
            sent.send(ready).unwrap();
            std::collections::BTreeMap::new()
        }
    };
    poll_with_reader(&mut s, reader(sent.clone()));
    assert!(!heard.recv_timeout(Duration::from_secs(5)).unwrap());
    s.settings_panel.agents = Some(vec![Found {
        id: "claude".into(), display_name: "Claude Code".into(), installed: true, version: None,
        auth: Auth::Authenticated, ready: true, status: Probe::Ready, unsupported_note: None,
        through_cli: false, checking: false,
    }]);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while s.runtime_commands_job.is_pending() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    poll_with_reader(&mut s, reader(sent));
    assert!(heard.recv_timeout(Duration::from_secs(5)).unwrap());
    std::fs::remove_dir_all(folder).unwrap();
}
