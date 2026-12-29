//! A local stand-in socket. Deliver sealed messages in the socket's real
//! receive entry point, with the first worker held before the device lock.
use super::*;
use crate::phone_host::{PhoneSent, PhoneState, PhoneTurn};
use std::sync::mpsc;

#[derive(Default)]
struct Calls { sent: Mutex<Vec<String>> }

impl PhoneCalls for Calls {
    fn state(&self) -> PhoneState { PhoneState { waiting: vec![], conversations: vec![], scout: None } }
    fn turns(&self, _: &str) -> Option<Vec<PhoneTurn>> { None }
    fn answer_card(&self, _: &str, _: bool) -> bool { false }
    fn send(&self, _: &str, text: &str) -> PhoneSent {
        self.sent.lock().unwrap().push(text.to_owned());
        if text == "panic after admission" { panic!("made-up handler failure"); }
        PhoneSent::Ok
    }
}

#[derive(Default)]
struct Desk { received: Mutex<Vec<String>> }

impl DeskCallbacks for Desk {
    fn frame(&self, _: &str, asks: Vec<Value>) {
        self.received.lock().unwrap().extend(asks.iter().map(|a| a["id"].as_str().unwrap().to_owned()));
    }
    fn forget(&self, _: &str) {}
}

#[derive(Default)]
struct Socket { replies: Mutex<Vec<Value>> }

impl RelaySocket for Socket {
    fn send(&self, text: String) -> Result<(), String> {
        self.replies.lock().unwrap().push(serde_json::from_str(&text).unwrap());
        Ok(())
    }
    fn close(&self) {}
    fn set_callbacks(&self, _: Arc<dyn RelaySocketCallbacks>) {}
}

struct Fixture {
    pc: PhoneAnywhere,
    calls: Arc<Calls>,
    desk: Arc<Desk>,
    socket: Arc<Socket>,
    room: String,
    path: PathBuf,
    keys: HashMap<String, LinkKeys>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.pc.dispose();
        let _ = fs::remove_dir_all(&self.path);
    }
}

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("locust-f502-{}", crate::native::uuid_v4().unwrap()));
        fs::create_dir_all(&path).unwrap();
        let calls = Arc::new(Calls::default());
        let socket = Arc::new(Socket::default());
        let desk = Arc::new(Desk::default());
        let now = 1_800_000_000_000;
        let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
            directory: path.clone(), calls: calls.clone(), relay: Arc::new(|| "https://relay.test".into()),
            refusal: None, changed: None, connect: Arc::new(|_| Err("no connection in this fixture".into())),
            now: Some(Arc::new(move || now)), protect_file: Some(Arc::new(|_| Ok(()))), retry_ms: None,
            away: None, hooks: None, desk: Some(desk.clone()), notes: None, github_user: None, computer_name: None, mcp: None,
        });
        let room = "fixture-room".to_owned();
        let pc_key = new_pc_keys();
        let mut keys = HashMap::new();
        let mut devices = Vec::new();
        let mut remote_keys = HashMap::new();
        for _ in 0..2 {
            let peer = new_pc_keys();
            let id = device_id_of(&peer.public_key);
            keys.insert(id.clone(), link_keys(&pc_key.private_key, &peer.public_key, &room, LinkSide::Pc).unwrap());
            remote_keys.insert(id.clone(), link_keys(&peer.private_key, &pc_key.public_key, &room, LinkSide::Device).unwrap());
            devices.push(SavedDevice { id, name: "Fixture".into(), key: peer.public_key, added: now, seen: None, seq: 0,
                push: None, desk: true, desk_seen: HashMap::new(), via: None });
        }
        {
            let mut state = pc.inner.state.lock().unwrap();
            state.saved = Some(Saved { relay: "https://relay.test".into(), room: room.clone(),
                token: random_text(32), private_key: Some(pc_key.private_key), public_key: pc_key.public_key,
                devices, pending_removals: Vec::new(), night_approvals: false, notes_taken: vec![], closing: false, github: None });
            state.keys = keys;
            state.socket = Some((9, socket.clone()));
            state.connected = true;
        }
        Self { pc, calls, desk, socket, room, path, keys: remote_keys }
    }

    fn desk_frame(&self, device: &str, seq: u64, id: &str) -> String {
        let frame = json!({"v": 1, "kind": "desk", "s": "fixturesession", "q": seq, "t": self.pc.inner.now(),
            "items": [{"kind": "hello", "id": id}]});
        let boxed = seal_json(&self.keys[device].seal, &frame, &aad_of(&self.room, device, Direction::DeviceToPc)).unwrap();
        json!({"t": "msg", "from": device, "n": boxed.n, "c": boxed.c}).to_string()
    }

    fn frame(&self, device: &str, seq: u64, text: &str) -> String {
        let request = json!({"v": 1, "kind": "req", "id": format!("q{seq}"), "seq": seq, "t": self.pc.inner.now(),
            "path": "/api/send", "body": {"missionId": "m1", "text": text}});
        let boxed = seal_json(&self.keys[device].seal, &request, &aad_of(&self.room, device, Direction::DeviceToPc)).unwrap();
        json!({"t": "msg", "from": device, "n": boxed.n, "c": boxed.c}).to_string()
    }
}

#[test]
fn f502_a_held_first_message_cannot_be_overtaken_and_other_device_is_independent() {
    let f = Fixture::new();
    let devices: Vec<_> = f.keys.keys().cloned().collect();
    let (one, other) = (&devices[0], &devices[1]);
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    *f.pc.inner.before_device_message.lock().unwrap() = Some(Box::new(move || {
        entered_tx.send(()).unwrap();
        let _ = release_rx.recv();
    }));
    let first = f.frame(one, 1, "first");
    f.pc.inner.heard_frame(9, &first);
    entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    // The socket receives the next request, then another device sends.
    // No sleep or assumption about the scheduler's lock fairness.
    f.pc.inner.heard_frame(9, &f.frame(one, 2, "second"));
    f.pc.inner.heard_frame(9, &f.frame(other, 1, "other"));
    // Let any separately scheduled workers finish before releasing the
    // first. Old code has a second worker for device one: it advances seq,
    // permanently excluding first. FIFO code only has the other device's
    // worker here. No join can wait for the held first worker.
    let extra = f.pc.inner.in_flight.lock().unwrap().split_off(1);
    for work in extra { work.join().unwrap(); }
    let before = f.calls.sent.lock().unwrap().clone();
    release_tx.send(()).unwrap();
    let workers = std::mem::take(&mut *f.pc.inner.in_flight.lock().unwrap());
    for work in workers { work.join().unwrap(); }
    assert_eq!(before, ["other"], "another device can finish, but the second request cannot overtake the first");
    assert_eq!(*f.calls.sent.lock().unwrap(), ["other", "first", "second"]);
    assert_eq!(f.socket.replies.lock().unwrap().iter().filter(|v| v["t"] == "send").count(), 3);
    // The same encrypted receipt after completion never performs an action again.
    f.pc.inner.heard_frame(9, &first);
    let workers = std::mem::take(&mut *f.pc.inner.in_flight.lock().unwrap());
    for work in workers { work.join().unwrap(); }
    assert_eq!(*f.calls.sent.lock().unwrap(), ["other", "first", "second"]);
}


#[test]
fn f502_the_full_browser_frames_are_also_in_the_order_received() {
    let f = Fixture::new();
    let device = f.keys.keys().next().unwrap();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    *f.pc.inner.before_device_message.lock().unwrap() = Some(Box::new(move || {
        entered_tx.send(()).unwrap();
        let _ = release_rx.recv();
    }));
    let first = f.desk_frame(device, 1, "first");
    f.pc.inner.heard_frame(9, &first);
    entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    f.pc.inner.heard_frame(9, &f.desk_frame(device, 2, "second"));
    let extra = f.pc.inner.in_flight.lock().unwrap().split_off(1);
    for work in extra { work.join().unwrap(); }
    release_tx.send(()).unwrap();
    let workers = std::mem::take(&mut *f.pc.inner.in_flight.lock().unwrap());
    for work in workers { work.join().unwrap(); }
    assert_eq!(*f.desk.received.lock().unwrap(), ["first", "second"]);
    // Replay neither frame to its host.
    f.pc.inner.heard_frame(9, &first);
    let workers = std::mem::take(&mut *f.pc.inner.in_flight.lock().unwrap());
    for work in workers { work.join().unwrap(); }
    assert_eq!(*f.desk.received.lock().unwrap(), ["first", "second"]);
}

#[test]
fn f502_work_not_yet_admitted_on_an_old_socket_cannot_run_on_a_replacement() {
    let f = Fixture::new();
    let device = f.keys.keys().next().unwrap();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    *f.pc.inner.before_device_message.lock().unwrap() = Some(Box::new(move || {
        entered_tx.send(()).unwrap();
        let _ = release_rx.recv();
    }));
    f.pc.inner.heard_frame(9, &f.frame(device, 1, "old"));
    entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    // A replacement connection, paired with the same device. The old
    // request had not advanced the user's sequence or reached a caller.
    f.pc.inner.state.lock().unwrap().socket = Some((10, f.socket.clone()));
    release_tx.send(()).unwrap();
    let workers = std::mem::take(&mut *f.pc.inner.in_flight.lock().unwrap());
    for work in workers { work.join().unwrap(); }
    assert!(f.calls.sent.lock().unwrap().is_empty());
    f.pc.inner.heard_frame(10, &f.frame(device, 1, "new"));
    let workers = std::mem::take(&mut *f.pc.inner.in_flight.lock().unwrap());
    for work in workers { work.join().unwrap(); }
    assert_eq!(*f.calls.sent.lock().unwrap(), ["new"]);
}


#[test]
fn f502_a_panicking_handler_is_not_retried_and_cannot_strand_the_line() {
    let f = Fixture::new();
    let device = f.keys.keys().next().unwrap();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    *f.pc.inner.before_device_message.lock().unwrap() = Some(Box::new(move || {
        entered_tx.send(()).unwrap();
        let _ = release_rx.recv();
    }));
    let first = f.frame(device, 1, "panic after admission");
    f.pc.inner.heard_frame(9, &first);
    entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    f.pc.inner.heard_frame(9, &f.frame(device, 2, "next"));
    release_tx.send(()).unwrap();
    let workers = std::mem::take(&mut *f.pc.inner.in_flight.lock().unwrap());
    for work in workers { work.join().unwrap(); }
    assert_eq!(*f.calls.sent.lock().unwrap(), ["panic after admission", "next"]);
    f.pc.inner.heard_frame(9, &first);
    let workers = std::mem::take(&mut *f.pc.inner.in_flight.lock().unwrap());
    for work in workers { work.join().unwrap(); }
    assert_eq!(*f.calls.sent.lock().unwrap(), ["panic after admission", "next"]);
}
