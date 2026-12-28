//! The real engine-side registered call and window-side session, in separate processes, with fake tabs
//! and a local transport only. The Mac-only split_tests witness also uses the actual private Unix sockets.
use super::*;
use super::super::{Target, call_registered};
use crate::approval::{Answer, Channel, Decision};
use crate::browser::{Host, Command};
use std::{fs, net::{TcpListener, TcpStream}, process::{Child, Command as Process}};

const SIDE: &str = "LOCUST_BROWSER_CALLBACK_FIXTURE_SIDE";
const ROOT: &str = "LOCUST_BROWSER_CALLBACK_FIXTURE_ROOT";
const TEST: &str = "browser_tools::callback::tests::the_engine_and_window_exchange_browser_tools_over_loopback";
const WINDOW_GONE_TEST: &str = "browser_tools::callback::tests::a_window_that_leaves_during_an_ask_is_not_retried";
const POLICY_TEST: &str = "browser_tools::callback::tests::a_window_policy_refusal_is_binding_on_the_engine";

fn eventually<T>(mut check: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(value) = check() { return value; }
        assert!(Instant::now() < until, "fixture state did not arrive");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn store(root: &Path) -> Store {
    Store::new(root.join("native"), root.join("electron")).unwrap()
}
fn child(test: &str, side: &str, root: &Path) -> Process {
    let mut command = Process::new(std::env::current_exe().unwrap());
    command.args(["--exact", test, "--nocapture", "--test-threads=1"]).env(SIDE, side).env(ROOT, root);
    command
}
fn run_both(test: &str) {
    let root = std::env::temp_dir().join(format!("browser-callback-{}", crate::native::uuid_v4().unwrap()));
    fs::create_dir_all(root.join("native")).unwrap();
    fs::create_dir_all(root.join("one")).unwrap();
    fs::create_dir_all(root.join("two")).unwrap();
    let mut window = child(test, "window", &root).spawn().unwrap();
    let guard = KillOnDrop(&mut window);
    eventually(|| {
        assert!(guard.0.try_wait().unwrap().is_none(), "window fixture exited before listening");
        fs::read_to_string(root.join("address")).ok().filter(|r| !r.is_empty())
    });
    let out = child(test, "engine", &root).output().unwrap();
    fs::write(root.join("done"), b"").unwrap();
    let window = guard.0.wait().unwrap();
    fs::remove_dir_all(root).unwrap();
    assert!(out.status.success() && window.success(), "engine: {}\n{}\nwindow: {window}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}
/// A failed assertion in a scoped test must not make scope join an unanswered Ask.
struct CancelOnPanic<'a>(&'a AtomicBool);
impl Drop for CancelOnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() { self.0.store(true, Ordering::Release); }
    }
}
struct KillOnDrop<'a>(&'a mut Child);
impl Drop for KillOnDrop<'_> {
    fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); }
}

/// Only test binaries with the fixture's explicit temp root can use this alternate transport.
pub(super) fn connect_if_fixture(store: &Store, mission: &str, teammate: &str, folder: &Path) -> Option<Option<Remote>> {
    if std::env::var_os(SIDE).as_deref() != Some(std::ffi::OsStr::new("engine")) { return None; }
    let root = PathBuf::from(std::env::var_os(ROOT)?);
    if store.root() != root.join("native").canonicalize().ok()? { return None; }
    Some((|| {
        let address: std::net::SocketAddr = fs::read_to_string(root.join("address")).ok()?.parse().ok()?;
        if !address.ip().is_loopback() { return None; }
        let stream = TcpStream::connect(address).ok()?;
        stream.set_write_timeout(Some(OPEN_WAIT)).ok()?;
        Remote::register(Wire::new(stream), mission, teammate, folder)
    })())
}

fn window(root: &Path, mode: &str) {
    let store = store(root);
    store.save_json("teammates.json", &json!({"schemaVersion":1,"teammates":[
        {"teammateId":"tm_one","name":"One","ownBrowser":true},
        {"teammateId":"tm_two","name":"Two","ownBrowser":true}
    ]})).unwrap();
    let host: Shared = Arc::new(Mutex::new(Host::default()));
    {
        let mut h = host.lock().unwrap();
        h.profiles = vec![("tm_one".into(), "One".into()), ("tm_two".into(), "Two".into())];
        h.add(Profile(Some("tm_one".into()))).unwrap();
        h.add(Profile(Some("tm_two".into()))).unwrap();
        h.add(Profile(None)).unwrap();
        fs::write(root.join("two").join("index.html"), "other folder").unwrap();
        let tab = h.tabs[2].id;
        h.open_page(tab, &root.join("two").join("index.html"), &root.join("two")).unwrap();
        let Some(crate::browser::Command::Load(address)) = h.tabs[2].commands.pop_front() else { panic!("no page") };
        h.tabs[2].url = address;
        h.workspace = Some(root.join("two"));
        if mode == "policy" { h.refusal = Some("The browser panel is off. Set by your organization.".into()); }
    }
    // Same host the window installs. Its process never runs an engine turn.
    super::super::install(host.clone());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    fs::write(root.join("address_tmp"), address.to_string()).unwrap();
    fs::rename(root.join("address_tmp"), root.join("address")).unwrap();
    let stopping = Arc::new(AtomicBool::new(false));
    let worker_stop = stopping.clone();
    let owner = host.clone();
    let worker = std::thread::spawn(move || {
        let mut sessions = Vec::new();
        for stream in listener.incoming() {
            if worker_stop.load(Ordering::Acquire) { break; }
            let Ok(stream) = stream else { continue; };
            let host = owner.clone();
            let stop = worker_stop.clone();
            let store = store.clone();
            sessions.push(std::thread::spawn(move || serve(Wire::new(stream), &store, &host, &stop)));
        }
        for session in sessions { session.join().unwrap(); }
    });
    if mode == "gone" {
        eventually(|| root.join("leave").exists().then_some(()));
        // Exactly what closing a process does, while Ask is still waiting.
        return; // process exit closes all the sockets, not a fake error reply
    }
    eventually(|| root.join("done").exists().then_some(()));
    stopping.store(true, Ordering::Release);
    let _ = TcpStream::connect(address);
    worker.join().unwrap();
    let h = host.lock().unwrap();
    if mode == "normal" {
        // One accepted external open and one loopback in the first profile. Other profile's
        // concurrent Ask was denied; cancelled history never gets onto its command queue.
        let loads: Vec<_> = h.tabs[0].commands.iter().filter_map(|c| match c {
            Command::Load(url) => Some(url.as_str()), _ => None,
        }).collect();
        assert_eq!(loads, ["https://example.invalid/", "http://127.0.0.1:3210/sample"]);
        assert!(h.tabs[1].commands.is_empty());
        assert!(h.tabs[2].commands.is_empty());
        assert!(h.activities.is_empty());
    } else {
        assert!(h.tabs.iter().all(|tab| tab.commands.is_empty()));
    }
}
fn call(target: &Target, mission: &str, teammate: &str, folder: &Path, channel: &Channel,
        name: &str, args: Value, stop: &AtomicBool) -> Result<Value, String> {
    // Malicious top-level overrides and argument fields cannot change a registration's identity.
    call_registered(target, mission, teammate, folder, channel, &json!({
        "name":name,"arguments":args,"mission":"m_other","teammate":"tm_two","folder":"/not-the-run-folder"
    }), &|| stop.load(Ordering::Acquire))
}

#[test]
fn the_engine_and_window_exchange_browser_tools_over_loopback() {
    let Some(side) = std::env::var_os(SIDE) else { run_both(TEST); return; };
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
    if side == "window" { window(&root, "normal"); return; }
    let _hooks = crate::native::hooks::install(store(&root), None);
    let one = root.join("one");
    let two = root.join("two");
    let a = Target::for_turn("m_one", "tm_one", &one).expect("the engine finds the window host; it does not install one");
    let b = Target::for_turn("m_two", "tm_two", &two).expect("another run has its own registration");
    let shared = Target::for_turn("m_shared", "tm_shared", &one).expect("the shared browser has its own registration");
    let channel = Channel::new();
    let stop = AtomicBool::new(false);
    let list = |target, mission, teammate, folder| call(target, mission, teammate, folder, &channel, "browser_tabs",
        json!({"action":"list","profile":"tm_two","teammate":"tm_two"}), &stop).unwrap();
    assert_eq!(list(&a,"m_one","tm_one",&one)[0]["id"], "tab_1");
    assert_eq!(list(&b,"m_two","tm_two",&two)[0]["id"], "tab_2");
    assert!(call(&a,"m_one","tm_one",&one,&channel,"browser_console",json!({"tab_id":"tab_2","profile":"tm_two"}),&stop)
        .unwrap_err().contains("signed in as someone else"));
    assert!(call(&shared,"m_shared","tm_shared",&one,&channel,"browser_console",json!({"tab_id":"tab_3","folder":two}),&stop)
        .unwrap_err().contains("outside this conversation folder"));
    assert!(channel.waiting().is_empty());
    std::thread::scope(|scope| {
        let _cancel_on_panic = CancelOnPanic(&stop);
        let aa = scope.spawn(|| call(&a,"m_one","tm_one",&one,&channel,"browser_open",json!({"tab_id":"tab_1","url":"https://example.invalid/"}),&stop));
        let bb = scope.spawn(|| call(&b,"m_two","tm_two",&two,&channel,"browser_open",json!({"tab_id":"tab_2","url":"https://another.invalid/"}),&stop));
        let cards = eventually(|| { let cards = channel.waiting(); (cards.len() == 2).then_some(cards) });
        let card_a = cards.iter().find(|c| c.mission_id == "m_one").unwrap();
        let card_b = cards.iter().find(|c| c.mission_id == "m_two").unwrap();
        assert!(card_a.summary.contains("example.invalid"));
        assert!(card_b.summary.contains("another.invalid"));
        assert!(cards.iter().all(|c| c.runtime == "browser" && c.always_key.is_none() && c.always_covers.is_none()));
        channel.decide(Answer::Decision { approval_id: card_b.approval_id.clone(), decision: Decision::Deny, reason: None }).unwrap();
        channel.decide(Answer::Decision { approval_id: card_a.approval_id.clone(), decision: Decision::ApproveOnce, reason: None }).unwrap();
        assert_eq!(aa.join().unwrap().unwrap()["opened"], "https://example.invalid/");
        assert!(bb.join().unwrap().unwrap_err().contains("was not approved"));
    });
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::scope(|scope| {
        let _cancel_on_panic = CancelOnPanic(&stop);
        let task = scope.spawn(|| {
            let result = call(&a,"m_one","tm_one",&one,&channel,"browser_open",json!({"tab_id":"tab_1","url":"127.0.0.1:3210/sample"}),&stop);
            let _ = tx.send(result);
        });
        let result = rx.recv_timeout(Duration::from_secs(30));
        if result.is_err() { stop.store(true, Ordering::Release); }
        task.join().unwrap();
        assert_eq!(result.expect("loopback must not wait for an Ask").unwrap()["opened"], "http://127.0.0.1:3210/sample");
        assert!(channel.waiting().is_empty());
    });
    std::thread::scope(|scope| {
        let _cancel_on_panic = CancelOnPanic(&stop);
        let task = scope.spawn(|| call(&b,"m_two","tm_two",&two,&channel,"browser_back",json!({"tab_id":"tab_2"}),&stop));
        let card = eventually(|| channel.waiting_for_mission("m_two").into_iter().next());
        stop.store(true, Ordering::Release);
        assert!(task.join().unwrap().is_err());
        assert!(channel.waiting().is_empty());
        assert!(channel.decide(Answer::Decision { approval_id: card.approval_id, decision: Decision::ApproveOnce, reason: None }).is_err());
    });
}
#[test]
fn a_window_that_leaves_during_an_ask_is_not_retried() {
    let Some(side) = std::env::var_os(SIDE) else { run_both(WINDOW_GONE_TEST); return; };
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
    if side == "window" { window(&root, "gone"); return; }
    let _hooks = crate::native::hooks::install(store(&root), None);
    let folder = root.join("one");
    let target = Target::for_turn("m_one","tm_one",&folder).unwrap();
    let channel = Channel::new();
    let stop = AtomicBool::new(false);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::scope(|scope| {
        let _cancel_on_panic = CancelOnPanic(&stop);
        let task = scope.spawn(|| {
            let result = call(&target,"m_one","tm_one",&folder,&channel,"browser_back",json!({"tab_id":"tab_1"}),&stop);
            let _ = tx.send(result);
        });
        eventually(|| channel.waiting_for_mission("m_one").into_iter().next());
        fs::write(root.join("leave"), b"").unwrap();
        let result = rx.recv_timeout(Duration::from_secs(30));
        if result.is_err() { stop.store(true, Ordering::Release); }
        task.join().unwrap();
        assert_eq!(result.expect("lost window cancels the engine Ask without waiting for a person"), Err(LOST.to_owned()));
        assert!(channel.waiting().is_empty());
    });
    assert_eq!(call(&target,"m_one","tm_one",&folder,&channel,"browser_tabs",json!({"action":"new"}),&stop), Err(LOST.to_owned()));
}
#[test]
fn a_window_policy_refusal_is_binding_on_the_engine() {
    let Some(side) = std::env::var_os(SIDE) else { run_both(POLICY_TEST); return; };
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
    if side == "window" { window(&root, "policy"); return; }
    let _hooks = crate::native::hooks::install(store(&root), None);
    let folder = root.join("one");
    let target = Target::for_turn("m_one","tm_one",&folder).unwrap();
    let channel = Channel::new();
    let stop = AtomicBool::new(false);
    // Listing is also refused, not just opening a new tab (which has its own
    // defensive gate in Host::add). Electron browser-host.ts:773–781 applies
    // organizational refusal before any tool including browser_tabs list.
    for action in ["new", "list"] {
        assert_eq!(call(&target,"m_one","tm_one",&folder,&channel,"browser_tabs",json!({"action":action}),&stop),
            Err("The browser panel is off. Set by your organization.".into()));
    }
    assert!(channel.waiting().is_empty());
}
#[test]
fn an_old_window_cannot_be_mistaken_for_a_browser_owner() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let worker = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut wire = Wire::new(stream);
        let request = wire.read(MAX_REQUEST, &|| false).unwrap();
        assert_eq!(request["op"], "register");
        wire.write(&json!({"unknown":true}), MAX_REPLY).unwrap();
    });
    let stream = TcpStream::connect(address).unwrap();
    assert!(Remote::register(Wire::new(stream), "m_one", "tm_one", Path::new("/tmp")).is_none());
    worker.join().unwrap();
}

#[test]
fn the_browser_callback_does_not_replace_a_file_or_follow_a_lock_symlink() {
    let root = std::env::temp_dir().join(format!("browser-socket-{}", crate::native::uuid_v4().unwrap()));
    fs::create_dir_all(root.join("native")).unwrap();
    let store = store(&root);
    let host: Shared = Arc::default();
    let socket = store.root().join(SOCKET);
    fs::write(&socket, b"not a socket").unwrap();
    assert!(Server::start(store.clone(), host.clone()).err().unwrap().contains("must be its own file"));
    assert_eq!(fs::read(&socket).unwrap(), b"not a socket");
    fs::remove_file(store.root().join(LOCK)).unwrap();
    std::os::unix::fs::symlink(&socket, store.root().join(LOCK)).unwrap();
    assert!(Server::start(store.clone(), host).err().unwrap().contains("must be its own file"));
    assert_eq!(fs::read(&socket).unwrap(), b"not a socket");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_closed_window_offers_no_tools_and_the_in_process_host_still_answers() {
    const LOCAL_TEST: &str = "browser_tools::callback::tests::a_closed_window_offers_no_tools_and_the_in_process_host_still_answers";
    if std::env::var_os(SIDE).as_deref() != Some(std::ffi::OsStr::new("in-process")) {
        let root = std::env::temp_dir().join(format!("browser-no-window-{}", crate::native::uuid_v4().unwrap()));
        fs::create_dir_all(root.join("native")).unwrap();
        let out = child(LOCAL_TEST, "in-process", &root).output().unwrap();
        fs::remove_dir_all(root).unwrap();
        assert!(out.status.success(), "{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        return;
    }
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
    let _hooks = crate::native::hooks::install(store(&root), None);
    let channel = Channel::new();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut command = Process::new("unused");
    assert!(super::super::Registration::prepare(
        &mut command, "claude", "m_without_window", "tm_fixture", &root, channel.clone(), cancel.clone(),
    ).unwrap().is_none(), "an absent owner must not add tools or prevent a turn starting");
    assert!(super::super::config("m_without_window").is_none());
    let host: Shared = Arc::default();
    host.lock().unwrap().add(Profile(None)).unwrap();
    super::super::install(host);
    let target = Target::for_turn("m_local", "tm_fixture", &root).unwrap();
    assert!(matches!(target, Target::Here(_, _)), "a co-located engine uses the installed host, not a callback");
    let tabs = call(&target, "m_local", "tm_fixture", &root, &channel, "browser_tabs",
        json!({"action":"list"}), &cancel).unwrap();
    assert_eq!(tabs[0]["id"], "tab_1");
}

#[test]
fn a_held_approval_does_not_use_the_registered_calls_work_budget() {
    // Each mode advances only the named clock while the person's actual
    // approval card is pending, never a real five-minute sleep.
    for mode in ["local", "split-engine", "split-window"] {
        let root = std::env::temp_dir().join(format!("browser-approval-time-{}", crate::native::uuid_v4().unwrap()));
        fs::create_dir_all(root.join("native")).unwrap();
        let store = store(&root);
        store.save_json("teammates.json", &json!({"schemaVersion":1,"teammates":[]})).unwrap();
        let host: Shared = Arc::new(Mutex::new(Host::default()));
        host.lock().unwrap().add(Profile(None)).unwrap();
        let engine_seconds = std::sync::atomic::AtomicU64::new(0);
        let window_seconds = std::sync::atomic::AtomicU64::new(0);
        let epoch = Instant::now();
        let engine_now = || epoch + Duration::from_secs(engine_seconds.load(Ordering::Acquire));
        let window_now = || epoch + Duration::from_secs(window_seconds.load(Ordering::Acquire));
        let stop = AtomicBool::new(false);
        let pulses = std::sync::atomic::AtomicUsize::new(0);
        let channel = Channel::new();
        std::thread::scope(|scope| {
            let _cancel_on_panic = CancelOnPanic(&stop);
            let (target, window) = if mode == "local" {
                (Target::Here(host.clone(), Profile(None)), None)
            } else {
                let (caller, owner) = UnixStream::pair().unwrap();
                let store_ref = &store;
                let host_ref = &host;
                let stopping = &stop;
                let clock = &window_now;
                let window = scope.spawn(move || serve_with_clock(Wire::new(owner), store_ref, host_ref, stopping, clock));
                (Target::Window(Arc::new(Remote::register(Wire::new(caller), "m_long_ask", "tm_fixture", &root).unwrap())), Some(window))
            };
            let calling = target.clone();
            let folder = &root;
            let approvals = &channel;
            let stopping = &stop;
            let now = &engine_now;
            let pulses = &pulses;
            let task = scope.spawn(move || {
                let clock = super::super::CallBudget::new(now);
                super::super::call_registered_budget(&calling, "m_long_ask", "tm_fixture", folder, approvals,
                    &json!({"name":"browser_open","arguments":{"tab_id":"tab_1","url":"https://example.invalid/"}}),
                    &|| stopping.load(Ordering::Acquire), &clock, Some(&|| {
                        pulses.fetch_add(1, Ordering::Release);
                        Ok(())
                    }))
            });
            let card = eventually(|| channel.waiting_for_mission("m_long_ask").into_iter().next());
            assert_eq!(card.runtime, "browser");
            assert!(card.always_key.is_none() && card.always_covers.is_none());
            if mode == "split-window" { window_seconds.store(301, Ordering::Release); }
            else {
                engine_seconds.store(301, Ordering::Release);
                eventually(|| {
                    assert!(!task.is_finished(), "{mode}: the call ended while the approval was pending");
                    (pulses.load(Ordering::Acquire) >= 2).then_some(())
                });
            }
            assert!(pulses.load(Ordering::Acquire) >= 1, "{mode}: no initial approval progress");
            let decision = channel.decide(Answer::Decision {
                approval_id: card.approval_id, decision: Decision::ApproveOnce, reason: None,
            });
            let result = task.join().unwrap();
            assert!(decision.is_ok(), "{mode}: the pending approval was lost");
            assert_eq!(result.unwrap()["opened"], "https://example.invalid/", "{mode}");
            let tabs = call(&target, "m_long_ask", "tm_fixture", &root, &channel, "browser_tabs",
                json!({"action":"list"}), &stop).unwrap();
            assert_eq!(tabs[0]["id"], "tab_1", "{mode}: the next call no longer works");
            assert!(channel.waiting().is_empty());
            drop(target);
            if let Some(window) = window { window.join().unwrap(); }
        });
        let h = host.lock().unwrap();
        assert_eq!(h.tabs[0].commands.iter().filter(|c| matches!(c, Command::Load(_))).count(), 1, "{mode}");
        drop(h);
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn the_helper_keeps_its_bounded_read_but_skips_only_the_approval_progress_frame() {
    let (caller, mut owner) = UnixStream::pair().unwrap();
    let check = caller.try_clone().unwrap();
    let present = json!({"content":[{"type":"text","text":"done"}]});
    let sent = present.clone();
    let worker = std::thread::spawn(move || {
        writeln!(owner, "{}", json!({"approvalPending":true})).unwrap();
        writeln!(owner, "{}", sent).unwrap();
    });
    assert_eq!(super::super::read_helper_reply(caller).unwrap(), present);
    assert_eq!(check.read_timeout().unwrap(), Some(Duration::from_secs(305)));
    worker.join().unwrap();
    let (caller, owner) = UnixStream::pair().unwrap();
    drop(owner);
    assert!(super::super::read_helper_reply(caller).is_err());
}

#[test]
fn an_expired_ordinary_browser_call_is_still_refused_before_a_command() {
    let host: Shared = Arc::new(Mutex::new(Host::default()));
    host.lock().unwrap().add(Profile(None)).unwrap();
    let target = Target::Here(host.clone(), Profile(None));
    let channel = Channel::new();
    let epoch = Instant::now();
    let elapsed = std::cell::Cell::new(0);
    let now = || epoch + Duration::from_secs(elapsed.get());
    let budget = super::super::CallBudget::new(&now);
    elapsed.set(301);
    let result = super::super::call_registered_budget(&target, "m_fixture", "tm_fixture", Path::new("/tmp"), &channel,
        &json!({"name":"browser_tabs","arguments":{"action":"new"}}), &|| false, &budget,
        Some(&|| panic!("an ordinary call cannot emit approval progress")));
    assert!(result.is_err());
    assert_eq!(host.lock().unwrap().tabs.len(), 1);
    assert!(channel.waiting().is_empty());
}

#[test]
fn the_registered_helper_only_emits_progress_for_the_new_envelope() {
    const NAME: &str = "browser_tools::callback::tests::the_registered_helper_only_emits_progress_for_the_new_envelope";
    if std::env::var_os(SIDE).as_deref() != Some(std::ffi::OsStr::new("helper-progress")) {
        let root = std::env::temp_dir().join(format!("browser-progress-{}", crate::native::uuid_v4().unwrap()));
        fs::create_dir_all(root.join("native")).unwrap();
        let out = child(NAME, "helper-progress", &root).output().unwrap();
        fs::remove_dir_all(root).unwrap();
        assert!(out.status.success(), "{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        return;
    }
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
    let _hooks = crate::native::hooks::install(store(&root), None);
    let host: Shared = Arc::new(Mutex::new(Host::default()));
    host.lock().unwrap().add(Profile(None)).unwrap();
    super::super::install(host.clone());
    let channel = Channel::new();
    let stop = Arc::new(AtomicBool::new(false));
    let mut command = Process::new("unused");
    let _registration = super::super::Registration::prepare(
        &mut command, "claude", "m_progress", "tm_fixture", &root, channel.clone(), stop.clone(),
    ).unwrap().unwrap();
    let cfg = super::super::config("m_progress").unwrap();
    let socket = cfg["args"][1].as_str().unwrap();
    for (modern, url) in [(true, "https://example.invalid/"), (false, "https://another.invalid/")] {
        let mut stream = UnixStream::connect(socket).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let params = json!({"name":"browser_open","arguments":{"tab_id":"tab_1","url":url}});
        let request = if modern { json!({"browserBridge":1,"request":params}) } else { params };
        writeln!(stream, "{}", request).unwrap();
        if modern {
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), json!({"approvalPending":true}));
        }
        let pending = eventually(|| channel.waiting_for_mission("m_progress").into_iter().next());
        assert!(pending.always_key.is_none());
        channel.decide(Answer::Decision {
            approval_id: pending.approval_id, decision: Decision::ApproveOnce, reason: None,
        }).unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        let result: Value = serde_json::from_str(&line).unwrap();
        // Legacy gets a real final result as its first frame, no progress
        // frame that an older helper could mistake for the tool answer.
        assert!(result["content"].is_array());
        assert_ne!(result["isError"], true);
    }
    // Closing the modern helper while its exact card is pending must revoke
    // the question. No second attempt and no page command for that call.
    let mut stream = UnixStream::connect(socket).unwrap();
    writeln!(stream, "{}", json!({"browserBridge":1,"request":{
        "name":"browser_open","arguments":{"tab_id":"tab_1","url":"https://third.invalid/"}
    }})).unwrap();
    let pending = eventually(|| channel.waiting_for_mission("m_progress").into_iter().next());
    drop(stream);
    eventually(|| channel.waiting().is_empty().then_some(()));
    assert!(channel.decide(Answer::Decision {
        approval_id: pending.approval_id, decision: Decision::ApproveOnce, reason: None,
    }).is_err());
    let host = host.lock().unwrap();
    assert_eq!(host.tabs[0].commands.iter().filter(|cmd| matches!(cmd, Command::Load(_))).count(), 2);
}
