//! A fake relay, clock and scheduler registration. No network and no real
//! thirty-second sleeps: drive the exact tick the connection registers.
use super::*;
use crate::phone_host::{PhoneSent, PhoneState, PhoneTurn};
use std::sync::mpsc;
use std::sync::atomic::AtomicI64;

struct Calls;
impl PhoneCalls for Calls {
    fn state(&self) -> PhoneState { PhoneState::default() }
    fn turns(&self, _: &str) -> Option<Vec<PhoneTurn>> { None }
    fn answer_card(&self, _: &str, _: bool) -> bool { false }
    fn send(&self, _: &str, _: &str) -> PhoneSent { panic!("a heartbeat cannot send a message") }
}

#[derive(Default)]
struct Socket {
    callbacks: Mutex<Option<Arc<dyn RelaySocketCallbacks>>>,
    writes: Mutex<Vec<String>>,
    closed: AtomicBool,
    ping_hold: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
}
impl RelaySocket for Socket {
    fn send(&self, text: String) -> Result<(), String> {
        if text == "ping" {
            let held = self.ping_hold.lock().unwrap().take();
            if let Some((entered, release)) = held {
                entered.send(()).unwrap();
                let _ = release.recv();
            }
        }
        self.writes.lock().unwrap().push(text);
        Ok(())
    }
    fn close(&self) { self.closed.store(true, Ordering::SeqCst); }
    fn set_callbacks(&self, callbacks: Arc<dyn RelaySocketCallbacks>) {
        *self.callbacks.lock().unwrap() = Some(callbacks.clone());
        callbacks.on_open();
    }
}

struct Fixture {
    pc: PhoneAnywhere,
    socket: Arc<Socket>,
    now: Arc<AtomicI64>,
    path: PathBuf,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.pc.dispose();
        let _ = fs::remove_dir_all(&self.path);
    }
}
impl Fixture {
    fn new() -> (Self, Box<dyn Fn() -> bool + Send + Sync>) {
        Self::with_mcp(None)
    }

    fn with_mcp(mcp: Option<Arc<dyn McpCallbacks>>) -> (Self, Box<dyn Fn() -> bool + Send + Sync>) {
        let path = std::env::temp_dir().join(format!("locust-f505-{}", crate::native::uuid_v4().unwrap()));
        fs::create_dir_all(&path).unwrap();
        let now = Arc::new(AtomicI64::new(0));
        let clock = now.clone();
        let socket = Arc::new(Socket::default());
        let connected = socket.clone();
        let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
            directory: path.clone(), calls: Arc::new(Calls), relay: Arc::new(|| "https://relay.test".into()),
            refusal: None, changed: None, connect: Arc::new(move |_| Ok(connected.clone())),
            now: Some(Arc::new(move || clock.load(Ordering::SeqCst))),
            protect_file: Some(Arc::new(|_| Ok(()))), retry_ms: Some(Arc::new(|_| 60_000)),
            away: None, hooks: None, desk: None, notes: None, github_user: None, computer_name: None, mcp,
        });
        let keys = new_pc_keys();
        pc.inner.state.lock().unwrap().saved = Some(Saved { relay: "https://relay.test".into(),
            room: random_text(22), token: random_text(43), private_key: Some(keys.private_key), public_key: keys.public_key,
            devices: vec![], pending_removals: Vec::new(), night_approvals: false, notes_taken: vec![], closing: false, github: None });
        let (tx, rx) = mpsc::channel();
        *pc.inner.heartbeat_register.lock().unwrap() = Some(Box::new(move |tick| tx.send(tick).unwrap()));
        pc.inner.connect();
        let callback = socket.callbacks.lock().unwrap().as_ref().unwrap().clone();
        callback.on_message(json!({"t":"ok","as":"pc","devices":[]}).to_string());
        assert!(pc.connected());
        let f = Self { pc, socket, now, path };
        // connect returns after its exact timer registration, so old code
        // fails immediately without asking the OS to wait for an absent tick.
        let tick = rx.try_recv().expect("the actual connection did not register its keep-alive");
        (f, tick)
    }
    fn pong(&self) {
        let callback = self.socket.callbacks.lock().unwrap().as_ref().unwrap().clone();
        callback.on_message("pong".into());
    }
    fn pings(&self) -> usize {
        self.socket.writes.lock().unwrap().iter().filter(|s| *s == "ping").count()
    }
}

#[test]
fn f505_silence_retires_the_exact_socket_and_a_pong_resets_its_age() {
    let (f, tick) = Fixture::new();
    f.now.store(30_000, Ordering::SeqCst);
    assert!(tick());
    f.now.store(60_000, Ordering::SeqCst);
    assert!(tick());
    assert_eq!(f.pings(), 2);
    f.pong();
    f.now.store(90_000, Ordering::SeqCst);
    assert!(tick(), "the pong kept the line");
    f.now.store(135_000, Ordering::SeqCst);
    assert!(tick(), "exactly 75 seconds of silence is not past the limit");
    f.now.store(135_001, Ordering::SeqCst);
    assert!(!tick());
    assert!(f.socket.closed.load(Ordering::SeqCst));
    assert!(f.pc.inner.state.lock().unwrap().socket.is_none());
    assert!(f.pc.inner.state.lock().unwrap().retry_scheduled);
    let pings = f.pings();
    assert!(!tick(), "an old tick cannot touch the replacement");
    assert_eq!(f.pings(), pings);
}

#[test]
fn f505_a_held_ping_does_not_hold_the_receiver() {
    let (f, tick) = Fixture::new();
    let (sent, entered) = mpsc::channel();
    let (release, held) = mpsc::channel();
    *f.socket.ping_hold.lock().unwrap() = Some((sent, held));
    f.now.store(30_000, Ordering::SeqCst);
    let worker = std::thread::spawn(tick);
    entered.recv_timeout(Duration::from_secs(2)).unwrap();
    let callback = f.socket.callbacks.lock().unwrap().as_ref().unwrap().clone();
    let (done, observed) = mpsc::channel();
    let receiver = std::thread::spawn(move || { callback.on_message("pong".into()); let _ = done.send(()); });
    let heard_while_held = observed.recv_timeout(Duration::from_secs(2)).is_ok();
    release.send(()).unwrap();
    receiver.join().unwrap();
    assert!(worker.join().unwrap());
    assert!(heard_while_held, "the ping held the receiver's state lock");
}


struct ShutdownMcp {
    entered: Mutex<Option<mpsc::Sender<()>>>,
    hold: Mutex<bool>,
    changed: Condvar,
}

impl ShutdownMcp {
    fn answer_while(&self, accepting: &dyn Fn() -> bool) -> RemoteMcpReply {
        if let Some(entered) = self.entered.lock().unwrap().take() { entered.send(()).unwrap(); }
        let mut released = self.hold.lock().unwrap();
        while !*released && accepting() {
            released = self.changed.wait(released).unwrap();
        }
        RemoteMcpReply { status: 200, body: "{}".into() }
    }

    fn release(&self) {
        *self.hold.lock().unwrap() = true;
        self.changed.notify_all();
    }
}

impl McpCallbacks for ShutdownMcp {
    fn answer(&self, _: RemoteMcpAsk) -> RemoteMcpReply { self.answer_while(&|| true) }
    fn answer_request(&self, _: RemoteMcpAsk, accepting: &dyn Fn() -> bool) -> RemoteMcpReply { self.answer_while(accepting) }
    fn deny_connections(&self) {
        // Synchronize the wake with a reader about to wait; the owner has
        // already withdrawn its accepting predicate before this callback.
        let _hold = self.hold.lock().unwrap();
        self.changed.notify_all();
    }
    fn sync(&self) {}
}

#[test]
fn f509_quitting_joins_an_ordinary_relay_read_without_waiting_for_its_answer() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let mcp = Arc::new(ShutdownMcp { entered: Mutex::new(Some(entered_tx)), hold: Mutex::new(false), changed: Condvar::new() });
    let (f, _tick) = Fixture::with_mcp(Some(mcp.clone()));
    let conn = f.pc.inner.state.lock().unwrap().socket.as_ref().unwrap().0;
    f.pc.inner.heard_frame(conn, &json!({"t":"mcp-ask", "ask":"fixtureask000001", "kind":"call", "body":"{}"}).to_string());
    entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let pc = f.pc.clone();
    let (done_tx, done_rx) = mpsc::channel();
    let quit = std::thread::spawn(move || { pc.dispose(); let _ = done_tx.send(()); });
    let finished_before_external_release = done_rx.recv_timeout(Duration::from_secs(2)).is_ok();
    // Release even on a fault, so a failing witness cannot hang the suite.
    mcp.release();
    quit.join().unwrap();
    assert!(finished_before_external_release, "the ordinary relay call was not given its shutting-down owner's lifetime");
}

#[test]
fn sleep_reopens_the_phone_room_and_flushes_an_unsubmitted_answer() {
    let (f, _tick) = Fixture::new();
    f.pc.new_code();
    let link = LinkKeys { seal: [0; 32], open: [0; 32] };
    let (message, original_until) = {
        let mut st = f.pc.inner.state.lock().unwrap();
        let connection = st.socket.as_ref().unwrap().0;
        let held = st.saved.as_mut().unwrap();
        held.devices.push(SavedDevice {
            id: "fixture-phone".into(), name: "Phone".into(), key: "fixture".into(),
            added: 0, seen: None, seq: 7, push: None, desk: false,
            desk_seen: HashMap::new(), via: None,
        });
        let room = held.room.clone();
        st.keys.insert("fixture-phone".into(), link);
        let message = DeviceMessage { connection, room, link, n: String::new(), c: String::new() };
        (message, st.pairing.as_ref().unwrap().until)
    };
    let clock = Instant::now();
    let wall = UNIX_EPOCH + Duration::from_secs(1);
    let mut sleep = SleepCheck::new(clock, wall);
    assert!(sleep.observe(clock + Duration::from_secs(1), wall + Duration::from_secs(601)).is_some());
    assert!(f.pc.inner.after_sleep(message.connection));
    f.pc.inner.send_device_reply("fixture-phone", &message, json!({"t":"fixture-reply"}));
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        {
            let st = f.pc.inner.state.lock().unwrap();
            if st.socket.as_ref().is_some_and(|(id, _)| *id != message.connection) {
                break;
            }
        }
        assert!(Instant::now() < deadline, "the next relay call waited out its ordinary 60-second backoff");
        std::thread::yield_now();
    }
    let callback = loop {
        let callback = f.socket.callbacks.lock().unwrap().as_ref().unwrap().clone();
        callback.on_message(json!({"t":"ok","as":"pc","devices":["fixture-phone"]}).to_string());
        if f.pc.connected() {
            break callback;
        }
        assert!(Instant::now() < deadline, "replacement callbacks were never installed");
        std::thread::yield_now();
    };
    callback.on_message("pong".into());
    let expected = json!({"t":"fixture-reply"}).to_string();
    while !f.socket.writes.lock().unwrap().contains(&expected) {
        assert!(Instant::now() < deadline, "the replacement never sent the held reply");
        std::thread::yield_now();
    }
    let st = f.pc.inner.state.lock().unwrap();
    assert_eq!(st.pairing.as_ref().unwrap().until, original_until);
    assert_eq!(st.saved.as_ref().unwrap().devices[0].seq, 7);
    assert!(st.deferred_replies.is_empty());
}

#[test]
fn sleep_leaves_a_phone_room_that_is_being_removed_alone() {
    let (f, _tick) = Fixture::new();
    let connection = {
        let mut st = f.pc.inner.state.lock().unwrap();
        st.saved.as_mut().unwrap().closing = true;
        st.socket.as_ref().unwrap().0
    };
    assert!(!f.pc.inner.after_sleep(connection));
    let st = f.pc.inner.state.lock().unwrap();
    assert!(!st.retry_scheduled);
    assert!(!f.socket.closed.load(Ordering::SeqCst));
}
