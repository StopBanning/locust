//! The window answers a real pending request, over a fake relay and with no tool execution.

use super::*;
use locust_core::{
    door_tools::ToolResult,
    relay_crypto::sha256_b64url,
    remote_mcp::{AskKind, McpRelay, RemoteMcpAsk, RemoteMcpReply},
};
use serde_json::{Value, json};
use std::{cell::RefCell, path::PathBuf, sync::mpsc};

thread_local! {
    static LOCAL: RefCell<Option<Arc<RemoteMcp>>> = const { RefCell::new(None) };
}

pub(super) fn scoped_service() -> Option<Arc<RemoteMcp>> {
    LOCAL.with(|cell| cell.borrow().clone())
}

struct Scope {
    previous: Option<Arc<RemoteMcp>>,
    remote: Arc<RemoteMcp>,
    root: PathBuf,
}

impl Drop for Scope {
    fn drop(&mut self) {
        LOCAL.with(|cell| cell.replace(self.previous.take()));
        self.remote.dispose();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

struct Relay;
impl McpRelay for Relay {
    fn address(&self) -> Option<String> {
        Some("https://relay.test/v1/room/fake/mcp".into())
    }

    fn open(&self, _: bool) -> bool {
        true
    }
}

const VERIFIER: &str = "FixtureVerifierNotAnAccountOrPassword1234567890";
const CLIENT: &str = "fixture-client";
const REDIRECT: &str = "https://fixture-app.test/return";

fn ask(kind: AskKind, data: Value) -> RemoteMcpAsk {
    RemoteMcpAsk {
        ask: "fixture-request".into(),
        kind,
        body: data.to_string(),
        auth: None,
    }
}

fn press_pending_card(on_settings: bool, allow: bool) {
    let root = std::env::temp_dir().join(format!(
        "locust-grant-press-{}-{}",
        std::process::id(),
        locust_core::invariants::unique_nanos(),
    ));
    let (asked, pending) = mpsc::channel();
    let mut options = Options::new(
        root.join(REMOTE_MCP_FILE),
        Arc::new(Relay),
        Arc::new(|_: &str, _: &Value| ToolResult::refused("No tools in this fixture.")),
    );
    options.asked = Arc::new(move |name| {
        let _ = asked.send(name.to_owned());
    });
    let remote = Arc::new(RemoteMcp::new(options));
    let _scope = Scope {
        previous: LOCAL.with(|cell| cell.replace(Some(remote.clone()))),
        remote: remote.clone(),
        root,
    };
    assert!(remote.set_enabled(&json!(true)).enabled);

    let (settled, reply) = mpsc::channel::<RemoteMcpReply>();
    let remote_worker = remote.clone();
    let worker = std::thread::spawn(move || {
        let result = remote_worker.answer(&ask(
            AskKind::Connect,
            json!({
                "client_id": CLIENT,
                "client": "Fixture app",
                "redirect": REDIRECT,
                "challenge": sha256_b64url(VERIFIER),
                "match": "482913",
            }),
        ));
        let _ = settled.send(result);
    });
    let wait = std::time::Duration::from_secs(10);
    assert_eq!(pending.recv_timeout(wait).unwrap(), "Fixture app");

    let mut state = State::default();
    if on_settings {
        state.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    }
    assert!(poll_landed(&mut state));
    let mut window = rune::Runtime::new(
        state,
        crate::view,
        (1280.0, 900.0),
        rune::Env::new(true, 1.0),
    );
    window.frame(0.05);
    let said = window
        .elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        said.contains("Fixture app")
            && said.contains("482 913")
            && said.contains("fixture-app.test"),
        "{said}"
    );
    assert!(matches!(reply.try_recv(), Err(mpsc::TryRecvError::Empty)));
    assert!(remote.look().apps.is_empty());

    let control = if allow {
        "remote-connect-allow"
    } else {
        "remote-connect-deny"
    };
    let (x, y) = window.find(control).expect("the card's decision button");
    window.pointer_down(x, y);
    window.pointer_up(x, y);
    window.frame(0.05);
    assert!(
        remote.look().asking.is_empty(),
        "the press must clear its own pending card"
    );
    assert!(window.find("remote-connect").is_none());
    let result = reply
        .recv_timeout(wait)
        .expect("press must answer the relay request");
    worker.join().unwrap();
    let body: Value = serde_json::from_str(&result.body).unwrap();
    if allow {
        assert_eq!(result.status, 200);
        let code = body["code"].as_str().expect("Allow makes a code");
        let trade = remote.answer(&ask(
            AskKind::Token,
            json!({
                "grant_type": "authorization_code", "client_id": CLIENT, "redirect_uri": REDIRECT,
                "code": code, "code_verifier": VERIFIER,
            }),
        ));
        assert_eq!(trade.status, 200, "the fake app must get its grant");
        let apps = remote.look().apps;
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "Fixture app");
    } else {
        assert_eq!((result.status, body), (403, json!({"error":"denied"})));
        assert!(remote.look().apps.is_empty());
    }
}

#[test]
fn pressing_allow_on_home_completes_the_waiting_apps_grant() {
    press_pending_card(false, true);
}

#[test]
fn pressing_deny_in_settings_ends_the_request_without_a_grant() {
    press_pending_card(true, false);
}

/// Two apps wait. The second press of a double click on Allow lands on the next app's card, which nobody has read.
#[test]
fn a_double_click_on_allow_lets_only_the_first_app_in() {
    let root = std::env::temp_dir().join(format!(
        "locust-grant-double-{}-{}",
        std::process::id(),
        locust_core::invariants::unique_nanos(),
    ));
    let (asked, pending) = mpsc::channel();
    let mut options = Options::new(
        root.join(REMOTE_MCP_FILE),
        Arc::new(Relay),
        Arc::new(|_: &str, _: &Value| ToolResult::refused("No tools in this fixture.")),
    );
    options.asked = Arc::new(move |name| {
        let _ = asked.send(name.to_owned());
    });
    let remote = Arc::new(RemoteMcp::new(options));
    let _scope = Scope {
        previous: LOCAL.with(|cell| cell.replace(Some(remote.clone()))),
        remote: remote.clone(),
        root,
    };
    assert!(remote.set_enabled(&json!(true)).enabled);
    let wait = std::time::Duration::from_secs(10);
    let mut workers = Vec::new();
    for name in ["First app", "Second app"] {
        let remote_worker = remote.clone();
        workers.push(std::thread::spawn(move || {
            remote_worker.answer(&ask(
                AskKind::Connect,
                json!({
                    "client_id": CLIENT,
                    "client": name,
                    "redirect": REDIRECT,
                    "challenge": sha256_b64url(VERIFIER),
                    "match": "482913",
                }),
            ))
        }));
        assert_eq!(pending.recv_timeout(wait).unwrap(), name);
    }

    let mut state = State::default();
    assert!(poll_landed(&mut state));
    let mut window = rune::Runtime::new(state, crate::view, (1280.0, 900.0), rune::Env::new(true, 1.0));
    window.frame(0.05);
    for press in 0..2 {
        if press == 1 {
            // Straight after the first, however slow this computer draws.
            assert!(window.state.remote_mcp_read.allowed_at.is_some());
            window.state.remote_mcp_read.allowed_at = Some(std::time::Instant::now());
        }
        let (x, y) = window.find("remote-connect-allow").expect("an app still waits");
        window.pointer_down(x, y);
        window.pointer_up(x, y);
        window.frame(0.05);
    }
    let waiting = remote.look().asking;
    assert_eq!(waiting.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["Second app"]);
    // A press of its own, later, is taken.
    window.state.remote_mcp_read.allowed_at = std::time::Instant::now().checked_sub(DOUBLE_CLICK);
    let (x, y) = window.find("remote-connect-allow").expect("the second app's card");
    window.pointer_down(x, y);
    window.pointer_up(x, y);
    window.frame(0.05);
    assert!(remote.look().asking.is_empty());
    for worker in workers {
        assert_eq!(worker.join().unwrap().status, 200);
    }
}

// RemoteMcpSettings.tsx:47–64,80–87 and remote-mcp.ts:324–335.
// The fake relay never sends anything away. The actual mounted switch,
// Allow/Deny card, OAuth code/token exchange and persisted-grant reader do.
#[derive(Default)]
struct Job248Relay {
    opened: std::sync::Mutex<Vec<bool>>,
    shared: std::sync::Mutex<Vec<Value>>,
}
impl McpRelay for Job248Relay {
    fn address(&self) -> Option<String> { Some("https://fixture.invalid/relay/mcp".into()) }
    fn open(&self, on: bool) -> bool { self.opened.lock().unwrap().push(on); true }
    fn share(&self, keys: Value) { self.shared.lock().unwrap().push(keys); }
}
struct Job248Profile(PathBuf);
impl Drop for Job248Profile { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

#[inline(never)]
fn job248_remote_window(data: &locust_core::store::Store, relay: Arc<Job248Relay>) ->
    (Box<rune::Runtime<State>>, mpsc::Receiver<()>) {
    let mut s = State::default();
    s.demo = true;
    s.engine = Some(Kind::Native);
    s.data = Some(data.clone());
    s.browser.initialized = true;
    s.remote_mcp_read.relay = Some(relay);
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    s.reduced_motion.set(true);
    let (wake, heard) = mpsc::channel();
    set_waker(&mut s, Arc::new(move || { let _ = wake.send(()); }));
    let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1280.0, 3600.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    job248_remote_until(&mut rt, &heard, |s| s.remote_mcp.is_some());
    (rt, heard)
}
fn job248_remote_until(rt: &mut rune::Runtime<State>, wake: &mpsc::Receiver<()>, done: impl Fn(&State)->bool) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !done(&rt.state) {
        rt.update_if(|s, _| poll(s));
        if !done(&rt.state) {
            assert!(std::time::Instant::now() < until, "Remote MCP receipt never landed");
            let _ = wake.recv_timeout(std::time::Duration::from_millis(20));
        }
    }
    rt.invalidate(); rt.settle_all(); rt.frame(0.016);
}
fn job248_remote_press(rt: &mut rune::Runtime<State>, key: &str) {
    rt.update(|_, tx| tx.scroll_into_view(key));
    rt.settle_all(); rt.frame(0.016);
    let (x,y) = rt.find(key).expect(key);
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.016);
}
fn job248_fake_sign_in(rt: &mut rune::Runtime<State>, wake: &mpsc::Receiver<()>,
    remote: Arc<RemoteMcp>, allow: bool) -> RemoteMcpReply {
    let (sent, received) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let result = remote.answer(&ask(AskKind::Connect, json!({
            "client_id":CLIENT,"client":"Fixture app","redirect":REDIRECT,
            "challenge":sha256_b64url(VERIFIER),"match":"482913"
        })));
        let _ = sent.send(result);
    });
    job248_remote_until(rt, wake, |s| s.remote_mcp.as_ref().is_some_and(|s|!s.asking.is_empty()));
    assert!(rt.find("remote-connect").is_some());
    job248_remote_press(rt, if allow {"remote-connect-allow"} else {"remote-connect-deny"});
    let result = received.recv_timeout(std::time::Duration::from_secs(30)).expect("the real card answered its own request");
    worker.join().unwrap();
    assert!(rt.find("remote-connect").is_none());
    result
}
fn job248_list_status(remote: &RemoteMcp, access: &str) -> u16 {
    remote.answer(&RemoteMcpAsk {
        ask:"fixture-list".into(),kind:AskKind::Call,
        body:json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}).to_string(),
        auth:Some(access.into()),
    }).status
}

#[test]
fn job248_remote_allow_deny_fresh_grant_failed_remove_retry_even_off() {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = Job248Profile(std::env::temp_dir().join(format!("locust-job248-remote-{}-{}",
        std::process::id(), NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed))));
    let data = locust_core::store::Store::new(root.0.join("native"),root.0.join("electron")).unwrap();
    std::fs::create_dir_all(data.root()).unwrap();
    let relay = Arc::new(Job248Relay::default());
    let (mut rt,wake) = job248_remote_window(&data, relay.clone());
    assert!(!rt.state.remote_mcp.as_ref().unwrap().enabled);
    job248_remote_press(&mut rt,"remote-mcp-switch");
    job248_remote_until(&mut rt,&wake,|s|s.remote_mcp.as_ref().is_some_and(|s|s.enabled));
    assert!(rt.find("remote-mcp-address").is_some());
    assert_eq!(*relay.opened.lock().unwrap(),[true]);
    let remote = service(&rt.state).unwrap();
    let denied = job248_fake_sign_in(&mut rt,&wake,remote.clone(),false);
    assert_eq!(denied.status,403);
    assert!(remote.look().apps.is_empty());
    let allowed = job248_fake_sign_in(&mut rt,&wake,remote.clone(),true);
    assert_eq!(allowed.status,200);
    let answer:Value=serde_json::from_str(&allowed.body).unwrap();
    let code=answer["code"].as_str().unwrap();
    let traded=remote.answer(&ask(AskKind::Token,json!({
        "grant_type":"authorization_code","client_id":CLIENT,"redirect_uri":REDIRECT,
        "code":code,"code_verifier":VERIFIER,
    })));
    assert_eq!(traded.status,200);
    let keys:Value=serde_json::from_str(&traded.body).unwrap();
    let access=keys["access_token"].as_str().unwrap();
    job248_remote_until(&mut rt,&wake,|s|s.remote_mcp.as_ref().is_some_and(|s|s.apps.len()==1));
    let id=rt.state.remote_mcp.as_ref().unwrap().apps[0].id.clone();
    let remove=format!("remote-mcp-remove-{id}");
    assert!(rt.find(&remove).is_some());
    drop(rt); drop(remote);
    let (mut fresh,wake)=job248_remote_window(&data,relay.clone());
    let owner=service(&fresh.state).unwrap();
    assert!(fresh.find(&remove).is_some());
    assert_eq!(job248_list_status(&owner,access),200);

    let obstruction=data.root().join(format!("{REMOTE_MCP_FILE}.tmp"));
    std::fs::create_dir(&obstruction).unwrap();
    job248_remote_press(&mut fresh,&remove);
    job248_remote_until(&mut fresh,&wake,|s|s.phone_anywhere_link.remote_mcp_change.is_none());
    assert!(fresh.find("remote-mcp-apps").is_none(),"revoked app is never drawn as authorized");
    assert!(fresh.find("remote-mcp-revocations").is_some());
    assert!(fresh.find(&remove).is_some(),"retry remains a real pressable");
    assert!(fresh.elements().iter().any(|e|!e.exiting && e.text.as_deref()==Some(locust_core::remote_mcp::REMOVAL_NOT_SAVED)));
    assert_eq!(job248_list_status(&owner,access),401);
    assert_eq!(relay.shared.lock().unwrap().last(),Some(&json!([])));

    // Off may itself fail to reach disk. The already-revoked app still
    // must not look active, and its retry is available while off.
    job248_remote_press(&mut fresh,"remote-mcp-switch");
    job248_remote_until(&mut fresh,&wake,|s|s.phone_anywhere_link.remote_mcp_change.is_none());
    assert!(!fresh.state.remote_mcp.as_ref().unwrap().enabled);
    assert!(fresh.find(&remove).is_some());
    std::fs::remove_dir(&obstruction).unwrap();
    job248_remote_press(&mut fresh,&remove);
    job248_remote_until(&mut fresh,&wake,|s|s.phone_anywhere_link.remote_mcp_change.is_none());
    assert!(fresh.find("remote-mcp-revocations").is_none());
    assert!(fresh.find(&remove).is_none());
    assert!(fresh.find("remote-mcp-message").is_none(), "the successful retry saved the off setting and the removal");
    drop(fresh);drop(owner);
    let (after,_)=job248_remote_window(&data,relay);
    assert!(after.find(&remove).is_none());
    assert!(after.state.remote_mcp.as_ref().unwrap().apps.is_empty());
    assert!(!after.state.remote_mcp.as_ref().unwrap().enabled);
    assert_eq!(job248_list_status(&service(&after.state).unwrap(),access),401);
}
