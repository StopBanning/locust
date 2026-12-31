//! Crash-guard tests for `phone_anywhere.rs`: verifies each `catch_unwind` and drop-guard handoff keeps the relay
//! connection, MCP request handler, and note collector running after a single panic.

use super::*;
use crate::phone_host::{PhoneCalls, PhoneSent, PhoneState, PhoneTurn};
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;

const CURRENT: u64 = 7;

struct NoCalls;
impl PhoneCalls for NoCalls {
    fn state(&self) -> PhoneState {
        PhoneState { waiting: Vec::new(), conversations: Vec::new(), scout: None }
    }
    fn turns(&self, _: &str) -> Option<Vec<PhoneTurn>> {
        None
    }
    fn answer_card(&self, _: &str, _: bool) -> bool {
        false
    }
    fn send(&self, _: &str, _: &str) -> PhoneSent {
        PhoneSent::Ok
    }
}

struct TempDir(PathBuf);
impl TempDir {
    fn new(label: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!(
            "locust-phone-guard-{label}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn path(&self) -> &PathBuf {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct AckSocket {
    callbacks: Mutex<Option<Arc<dyn RelaySocketCallbacks>>>,
    connected_tx: Option<Mutex<Option<mpsc::Sender<()>>>>,
}

impl AckSocket {
    fn signaling(tx: mpsc::Sender<()>) -> Arc<Self> {
        Arc::new(Self {
            callbacks: Mutex::new(None),
            connected_tx: Some(Mutex::new(Some(tx))),
        })
    }
}

impl RelaySocket for AckSocket {
    fn send(&self, text: String) -> Result<(), String> {
        let val: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let kind = val.get("t").and_then(Value::as_str).unwrap_or("");
        let id = val.get("id").and_then(Value::as_str).map(str::to_owned);
        let reply = match kind {
            "auth" => Some(json!({ "t": "ok", "as": "pc", "devices": [] })),
            "pair-open" | "reset" => id.map(|id| json!({ "t": "done", "id": id })),
            _ => None,
        };
        if let Some(reply) = reply
            && let Some(cb) = self.callbacks.lock().unwrap().clone()
        {
            let signal = if kind == "auth" {
                self.connected_tx.as_ref().and_then(|slot| slot.lock().unwrap().take())
            } else {
                None
            };
            std::thread::spawn(move || {
                cb.on_message(reply.to_string());
                if let Some(tx) = signal {
                    let _ = tx.send(());
                }
            });
        }
        Ok(())
    }

    fn close(&self) {}

    fn set_callbacks(&self, callbacks: Arc<dyn RelaySocketCallbacks>) {
        *self.callbacks.lock().unwrap() = Some(callbacks.clone());
        std::thread::spawn(move || callbacks.on_open());
    }
}

struct PanickingSetCallbacksSocket {
    closed_tx: Mutex<Option<mpsc::Sender<()>>>,
}

impl RelaySocket for PanickingSetCallbacksSocket {
    fn send(&self, _text: String) -> Result<(), String> {
        Ok(())
    }
    fn close(&self) {
        if let Some(tx) = self.closed_tx.lock().unwrap().take() {
            let _ = tx.send(());
        }
    }
    fn set_callbacks(&self, _callbacks: Arc<dyn RelaySocketCallbacks>) {
        panic!("boom registering socket callbacks");
    }
}

#[test]
fn connect_guard_retries_and_handles_work_after_connector_panics() {
    let dir = TempDir::new("connect-panic");
    let (connected_tx, connected_rx) = mpsc::channel();
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_in = Arc::clone(&attempts);
    let connected_slot = Arc::new(Mutex::new(Some(connected_tx)));

    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: Arc::new(NoCalls),
        relay: Arc::new(|| "https://relay.test".to_owned()),
        refusal: None,
        changed: None,
        connect: Arc::new(move |_| match attempts_in.fetch_add(1, Ordering::SeqCst) {
            0 => panic!("boom in connector"),
            _ => {
                let tx = connected_slot.lock().unwrap().take().unwrap();
                Ok(AckSocket::signaling(tx) as Arc<dyn RelaySocket>)
            }
        }),
        now: None,
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: Some(Arc::new(|_| 10)),
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: None,
        computer_name: None,
        mcp: None,
    });

    pc.set_enabled(true);
    connected_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("connector panic should schedule retry and connect");
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert!(pc.connected());
    assert!(pc.desk_code().is_some(), "reconnected phone link should complete pair-open");
    pc.dispose();
}

#[test]
fn set_callbacks_guard_closes_broken_socket_retries_and_handles_work() {
    let dir = TempDir::new("set-callbacks-panic");
    let (closed_tx, closed_rx) = mpsc::channel();
    let (connected_tx, connected_rx) = mpsc::channel();
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_in = Arc::clone(&attempts);
    let closed_slot = Arc::new(Mutex::new(Some(closed_tx)));
    let connected_slot = Arc::new(Mutex::new(Some(connected_tx)));

    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: Arc::new(NoCalls),
        relay: Arc::new(|| "https://relay.test".to_owned()),
        refusal: None,
        changed: None,
        connect: Arc::new(move |_| match attempts_in.fetch_add(1, Ordering::SeqCst) {
            0 => Ok(Arc::new(PanickingSetCallbacksSocket {
                closed_tx: Mutex::new(closed_slot.lock().unwrap().take()),
            }) as Arc<dyn RelaySocket>),
            _ => {
                let tx = connected_slot.lock().unwrap().take().unwrap();
                Ok(AckSocket::signaling(tx) as Arc<dyn RelaySocket>)
            }
        }),
        now: None,
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: Some(Arc::new(|_| 10)),
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: None,
        computer_name: None,
        mcp: None,
    });

    pc.set_enabled(true);
    closed_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("socket whose set_callbacks panicked should be closed");
    connected_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("phone link should retry and connect after set_callbacks panics");
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert!(pc.connected());
    assert!(pc.desk_code().is_some(), "recovered phone link should answer commands");
    pc.dispose();
}

#[test]
fn retry_guard_keeps_retry_scheduled_while_waiting_and_blocks_duplicate_retries() {
    let dir = TempDir::new("retry-guard-live");
    let (connected_tx, connected_rx) = mpsc::channel();
    let connected_slot = Arc::new(Mutex::new(Some(connected_tx)));
    let connect_calls = Arc::new(AtomicUsize::new(0));
    let connect_calls_in = Arc::clone(&connect_calls);
    let retry_calls = Arc::new(AtomicUsize::new(0));
    let retry_calls_in = Arc::clone(&retry_calls);

    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: Arc::new(NoCalls),
        relay: Arc::new(|| "https://relay.test".to_owned()),
        refusal: None,
        changed: None,
        connect: Arc::new(move |_| match connect_calls_in.fetch_add(1, Ordering::SeqCst) {
            0 => Err("offline".into()),
            _ => {
                let tx = connected_slot.lock().unwrap().take().unwrap();
                Ok(AckSocket::signaling(tx) as Arc<dyn RelaySocket>)
            }
        }),
        now: None,
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: Some(Arc::new(move |_| {
            retry_calls_in.fetch_add(1, Ordering::SeqCst);
            80
        })),
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: None,
        computer_name: None,
        mcp: None,
    });

    pc.set_enabled(true);
    // While the retry worker is waiting, the guard must still be alive inside it.
    assert!(
        pc.inner.state.lock().unwrap().retry_scheduled,
        "retry_scheduled must remain true while the retry thread is waiting"
    );
    pc.inner.reconnect_later();
    assert_eq!(
        retry_calls.load(Ordering::SeqCst),
        1,
        "a second reconnect_later while one is waiting must not schedule a duplicate retry"
    );

    connected_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("scheduled retry should connect once delay elapses");
    assert_eq!(connect_calls.load(Ordering::SeqCst), 2);
    assert!(pc.desk_code().is_some());
    pc.dispose();
}

struct RecordingWire {
    tx: Mutex<mpsc::Sender<Value>>,
}

impl RelaySocket for RecordingWire {
    fn send(&self, text: String) -> Result<(), String> {
        let frame: Value = serde_json::from_str(&text).unwrap();
        let _ = self.tx.lock().unwrap().send(frame);
        Ok(())
    }
    fn close(&self) {}
    fn set_callbacks(&self, _: Arc<dyn RelaySocketCallbacks>) {}
}

struct PanicOnceMcp {
    panic_call: AtomicBool,
    panic_connect: AtomicBool,
}

impl McpCallbacks for PanicOnceMcp {
    fn answer(&self, asked: RemoteMcpAsk) -> RemoteMcpReply {
        if self.panic_call.swap(false, Ordering::SeqCst) {
            panic!("boom in mcp.answer");
        }
        RemoteMcpReply {
            status: 200,
            body: json!({ "handled": asked.ask }).to_string(),
        }
    }

    fn answer_connection(&self, asked: RemoteMcpAsk, _accepting: &dyn Fn() -> bool) -> RemoteMcpReply {
        if self.panic_connect.swap(false, Ordering::SeqCst) {
            panic!("boom in mcp.answer_connection");
        }
        RemoteMcpReply {
            status: 200,
            body: json!({ "connected": asked.ask }).to_string(),
        }
    }

    fn sync(&self) {}
}

#[test]
fn mcp_ask_guard_replies_500_on_panic_and_answers_next_ask() {
    let dir = TempDir::new("mcp-ask-panic");
    let (sent_tx, sent_rx) = mpsc::channel();
    let mcp = Arc::new(PanicOnceMcp {
        panic_call: AtomicBool::new(true),
        panic_connect: AtomicBool::new(true),
    });

    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: Arc::new(NoCalls),
        relay: Arc::new(|| "https://relay.invalid".to_owned()),
        refusal: None,
        changed: None,
        connect: Arc::new(|_| panic!("socket is already installed")),
        now: None,
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: None,
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: None,
        computer_name: None,
        mcp: Some(mcp),
    });

    let wire = Arc::new(RecordingWire { tx: Mutex::new(sent_tx) });
    {
        let mut st = pc.inner.state.lock().unwrap();
        st.socket = Some((CURRENT, wire));
        st.connected = true;
        st.saved = Some(Saved {
            relay: "https://relay.invalid".into(),
            room: "room_mcp_guard01".into(),
            token: "tok".into(),
            private_key: None,
            public_key: String::new(),
            devices: Vec::new(),
            pending_removals: Vec::new(),
            night_approvals: false,
            notes_taken: Vec::new(),
            closing: false,
            github: None,
        });
    }

    // Regular MCP call panics once -> must still send 500 locust-failed, then answer the next call.
    pc.inner.heard_frame(
        CURRENT,
        &json!({ "t": "mcp-ask", "ask": "ask_call_0000001", "kind": "call", "body": "{}" }).to_string(),
    );
    let first = sent_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("panicking mcp call should still send a 500 mcp-answer");
    assert_eq!(first["t"], "mcp-answer");
    assert_eq!(first["ask"], "ask_call_0000001");
    assert_eq!(first["status"], 500);
    assert_eq!(
        serde_json::from_str::<Value>(first["body"].as_str().unwrap()).unwrap(),
        json!({ "error": "locust-failed" })
    );

    pc.inner.heard_frame(
        CURRENT,
        &json!({ "t": "mcp-ask", "ask": "ask_call_0000002", "kind": "call", "body": "{}" }).to_string(),
    );
    let second = sent_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("next mcp call should be answered normally");
    assert_eq!(second["t"], "mcp-answer");
    assert_eq!(second["ask"], "ask_call_0000002");
    assert_eq!(second["status"], 200);
    assert_eq!(
        serde_json::from_str::<Value>(second["body"].as_str().unwrap()).unwrap(),
        json!({ "handled": "ask_call_0000002" })
    );

    // Connect MCP ask panics once -> must send 500 locust-failed, then answer the next connect ask.
    pc.inner.heard_frame(
        CURRENT,
        &json!({ "t": "mcp-ask", "ask": "ask_conn_0000001", "kind": "connect", "body": "{}" }).to_string(),
    );
    let third = sent_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("panicking mcp connect should still send a 500 mcp-answer");
    assert_eq!(third["t"], "mcp-answer");
    assert_eq!(third["ask"], "ask_conn_0000001");
    assert_eq!(third["status"], 500);
    assert_eq!(
        serde_json::from_str::<Value>(third["body"].as_str().unwrap()).unwrap(),
        json!({ "error": "locust-failed" })
    );

    pc.inner.heard_frame(
        CURRENT,
        &json!({ "t": "mcp-ask", "ask": "ask_conn_0000002", "kind": "connect", "body": "{}" }).to_string(),
    );
    let fourth = sent_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("next mcp connect should be answered normally");
    assert_eq!(fourth["t"], "mcp-answer");
    assert_eq!(fourth["ask"], "ask_conn_0000002");
    assert_eq!(fourth["status"], 200);
    assert_eq!(
        serde_json::from_str::<Value>(fourth["body"].as_str().unwrap()).unwrap(),
        json!({ "connected": "ask_conn_0000002" })
    );

    pc.dispose();
}

struct NotesWire {
    owner: std::sync::Weak<PhoneAnywhereInner>,
    batches: Mutex<Vec<Vec<Value>>>,
    collected_tx: Mutex<mpsc::Sender<Value>>,
    list_tx: Option<Mutex<mpsc::Sender<()>>>,
}

impl RelaySocket for NotesWire {
    fn send(&self, text: String) -> Result<(), String> {
        let frame: Value = serde_json::from_str(&text).unwrap();
        let kind = frame.get("t").and_then(Value::as_str).unwrap_or("");
        let id = frame.get("id").and_then(Value::as_str).map(str::to_owned);
        match kind {
            "notes" => {
                if let Some(tx) = &self.list_tx {
                    let _ = tx.lock().unwrap().send(());
                }
                let items = {
                    let mut batches = self.batches.lock().unwrap();
                    if batches.is_empty() { Vec::new() } else { batches.remove(0) }
                };
                if let (Some(id), Some(owner)) = (id, self.owner.upgrade()) {
                    let reply = json!({ "t": "notes", "id": id, "items": items });
                    std::thread::spawn(move || owner.heard_frame(CURRENT, &reply.to_string()));
                }
            }
            "notes-collected" => {
                let _ = self.collected_tx.lock().unwrap().send(frame.clone());
                if let (Some(id), Some(owner)) = (id, self.owner.upgrade()) {
                    let reply = json!({ "t": "done", "id": id });
                    std::thread::spawn(move || owner.heard_frame(CURRENT, &reply.to_string()));
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn close(&self) {}
    fn set_callbacks(&self, _: Arc<dyn RelaySocketCallbacks>) {}
}

fn sealed_note_box(
    room: &str,
    device_id: &str,
    dev_keys: &LinkKeys,
    box_id: &str,
    nid: &str,
    text: &str,
    now: i64,
) -> Value {
    let payload = json!({
        "v": 1,
        "kind": "note",
        "nid": nid,
        "missionId": "m1",
        "text": text,
        "t": now,
    });
    let sealed = seal_json(
        &dev_keys.seal,
        &payload,
        &aad_of(room, device_id, Direction::DeviceToPc),
    )
    .unwrap();
    json!({
        "id": box_id,
        "at": now,
        "device": device_id,
        "n": sealed.n,
        "c": sealed.c,
    })
}

fn install_paired_device(
    pc: &PhoneAnywhere,
    wire: Arc<dyn RelaySocket>,
    room: &str,
    now: i64,
) -> (String, LinkKeys) {
    let pc_keys = new_pc_keys();
    let dev_keys_raw = new_pc_keys();
    let device_id = device_id_of(&dev_keys_raw.public_key);
    let pc_link = link_keys(&pc_keys.private_key, &dev_keys_raw.public_key, room, LinkSide::Pc).unwrap();
    let dev_link = link_keys(&dev_keys_raw.private_key, &pc_keys.public_key, room, LinkSide::Device).unwrap();
    {
        let mut st = pc.inner.state.lock().unwrap();
        st.socket = Some((CURRENT, wire));
        st.connected = true;
        st.keys.insert(device_id.clone(), pc_link);
        st.saved = Some(Saved {
            relay: "https://relay.invalid".into(),
            room: room.into(),
            token: "tok".into(),
            private_key: Some(pc_keys.private_key),
            public_key: pc_keys.public_key,
            devices: vec![SavedDevice {
                id: device_id.clone(),
                name: "Phone".into(),
                key: dev_keys_raw.public_key,
                added: now,
                seen: None,
                seq: 0,
                push: None,
                desk: false,
                desk_seen: HashMap::new(),
                via: None,
            }],
            pending_removals: Vec::new(),
            night_approvals: false,
            notes_taken: Vec::new(),
            closing: false,
            github: None,
        });
    }
    (device_id, dev_link)
}

struct FnNotes {
    f: Box<dyn Fn(&str, &str) -> NoteDelivery + Send + Sync>,
}

impl NotesCallbacks for FnNotes {
    fn deliver(&self, mission_id: &str, text: &str) -> NoteDelivery {
        (self.f)(mission_id, text)
    }
}

#[test]
fn collect_notes_loop_guard_drains_queued_pass_after_outer_panic() {
    let dir = TempDir::new("collect-notes-outer-panic");
    let now = 1_790_000_000_000i64;
    let room = "room_notes_outer1";
    let (delivered_tx, delivered_rx) = mpsc::channel();
    let (collected_tx, collected_rx) = mpsc::channel();
    let owner_slot: Arc<Mutex<Option<std::sync::Weak<PhoneAnywhereInner>>>> = Arc::new(Mutex::new(None));
    let owner_for_refusal = Arc::clone(&owner_slot);
    let panic_refusal = Arc::new(AtomicBool::new(true));

    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: Arc::new(NoCalls),
        relay: Arc::new(|| "https://relay.invalid".to_owned()),
        refusal: Some(Arc::new(move || {
            if panic_refusal.swap(false, Ordering::SeqCst) {
                // Queue a follow-up sweep while the first pass is active, then panic before delivery.
                if let Some(owner) = owner_for_refusal.lock().unwrap().as_ref().and_then(|w| w.upgrade()) {
                    owner.heard_frame(CURRENT, r#"{"t":"notes-changed"}"#);
                }
                panic!("boom inside collect_notes_once refusal check");
            }
            None
        })),
        changed: None,
        connect: Arc::new(|_| panic!("socket is already installed")),
        now: Some(Arc::new(move || now)),
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: None,
        away: None,
        hooks: None,
        desk: None,
        notes: Some(Arc::new(FnNotes {
            f: Box::new(move |mission_id, text| {
                let _ = delivered_tx.send((mission_id.to_owned(), text.to_owned()));
                NoteDelivery::Sent
            }),
        })),
        github_user: None,
        computer_name: None,
        mcp: None,
    });

    *owner_slot.lock().unwrap() = Some(Arc::downgrade(&pc.inner));
    let wire = Arc::new(NotesWire {
        owner: Arc::downgrade(&pc.inner),
        batches: Mutex::new(Vec::new()),
        collected_tx: Mutex::new(collected_tx),
        list_tx: None,
    });
    let (device_id, dev_link) = install_paired_device(&pc, wire.clone(), room, now);
    wire.batches.lock().unwrap().push(vec![sealed_note_box(
        room,
        &device_id,
        &dev_link,
        "1790000000001-outer001",
        "nid_after_outer_01",
        "Recovered note",
        now,
    )]);

    pc.inner.heard_frame(CURRENT, r#"{"t":"notes-changed"}"#);

    let got = delivered_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("collect_notes loop should survive outer panic and drain queued pass");
    assert_eq!(got, ("m1".to_owned(), "Recovered note".to_owned()));
    let collected = collected_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("recovered pass should report collected note");
    assert_eq!(collected["notes"], json!(["1790000000001-outer001"]));
    pc.dispose();
}

#[test]
fn note_delivery_guard_marks_failed_and_delivers_remaining_notes_in_same_batch() {
    let dir = TempDir::new("collect-notes-deliver-panic");
    let now = 1_790_000_000_000i64;
    let room = "room_notes_inner1";
    let (delivered_tx, delivered_rx) = mpsc::channel();
    let (collected_tx, collected_rx) = mpsc::channel();

    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: Arc::new(NoCalls),
        relay: Arc::new(|| "https://relay.invalid".to_owned()),
        refusal: None,
        changed: None,
        connect: Arc::new(|_| panic!("socket is already installed")),
        now: Some(Arc::new(move || now)),
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: None,
        away: None,
        hooks: None,
        desk: None,
        notes: Some(Arc::new(FnNotes {
            f: Box::new(move |mission_id, text| {
                if text == "Panicking note" {
                    panic!("boom delivering first note in batch");
                }
                let _ = delivered_tx.send((mission_id.to_owned(), text.to_owned()));
                NoteDelivery::Sent
            }),
        })),
        github_user: None,
        computer_name: None,
        mcp: None,
    });

    let wire = Arc::new(NotesWire {
        owner: Arc::downgrade(&pc.inner),
        batches: Mutex::new(Vec::new()),
        collected_tx: Mutex::new(collected_tx),
        list_tx: None,
    });
    let (device_id, dev_link) = install_paired_device(&pc, wire.clone(), room, now);
    wire.batches.lock().unwrap().push(vec![
        sealed_note_box(
            room,
            &device_id,
            &dev_link,
            "1790000000001-bad00001",
            "nid_bad_note_0001",
            "Panicking note",
            now,
        ),
        sealed_note_box(
            room,
            &device_id,
            &dev_link,
            "1790000000002-good0002",
            "nid_good_note_002",
            "Second note in batch",
            now,
        ),
    ]);

    pc.inner.heard_frame(CURRENT, r#"{"t":"notes-changed"}"#);

    let got = delivered_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("second note in same batch should still be delivered after first panics");
    assert_eq!(got, ("m1".to_owned(), "Second note in batch".to_owned()));
    let collected = collected_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("batch should report both the held failed note and the collected second note");
    assert_eq!(collected["notes"], json!(["1790000000002-good0002"]));
    assert_eq!(
        collected["held"],
        json!([{ "note": "1790000000001-bad00001", "why": "failed" }])
    );
    pc.dispose();
}

#[test]
fn collect_notes_guard_keeps_collecting_flag_while_worker_runs() {
    let dir = TempDir::new("collect-notes-guard-live");
    let now = 1_790_000_000_000i64;
    let room = "room_notes_guard1";
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release_rx = Mutex::new(release_rx);
    let (collected_tx, collected_rx) = mpsc::channel();
    let (list_tx, list_rx) = mpsc::channel();
    let deliver_calls = Arc::new(AtomicUsize::new(0));
    let deliver_calls_in = Arc::clone(&deliver_calls);

    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: Arc::new(NoCalls),
        relay: Arc::new(|| "https://relay.invalid".to_owned()),
        refusal: None,
        changed: None,
        connect: Arc::new(|_| panic!("socket is already installed")),
        now: Some(Arc::new(move || now)),
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: None,
        away: None,
        hooks: None,
        desk: None,
        notes: Some(Arc::new(FnNotes {
            f: Box::new(move |_, _| {
                deliver_calls_in.fetch_add(1, Ordering::SeqCst);
                let _ = entered_tx.send(());
                let _ = release_rx.lock().unwrap().recv_timeout(Duration::from_secs(3));
                NoteDelivery::Sent
            }),
        })),
        github_user: None,
        computer_name: None,
        mcp: None,
    });

    let wire = Arc::new(NotesWire {
        owner: Arc::downgrade(&pc.inner),
        batches: Mutex::new(Vec::new()),
        collected_tx: Mutex::new(collected_tx),
        list_tx: Some(Mutex::new(list_tx)),
    });
    let (device_id, dev_link) = install_paired_device(&pc, wire.clone(), room, now);
    wire.batches.lock().unwrap().push(vec![sealed_note_box(
        room,
        &device_id,
        &dev_link,
        "1790000000001-hold0001",
        "nid_hold_note_001",
        "Hold worker open",
        now,
    )]);

    pc.inner.heard_frame(CURRENT, r#"{"t":"notes-changed"}"#);
    list_rx.recv_timeout(Duration::from_secs(3)).expect("first notes list request");
    entered_rx.recv_timeout(Duration::from_secs(3)).expect("worker entered deliver");

    // While the collector thread is mid-pass, CollectGuard must keep collecting_notes set so a second
    // notes-changed queues a follow-up pass instead of spawning a concurrent collector.
    assert!(
        pc.inner.state.lock().unwrap().collecting_notes,
        "collecting_notes must stay true while the collector thread is running"
    );
    pc.inner.heard_frame(CURRENT, r#"{"t":"notes-changed"}"#);
    assert!(
        pc.inner.state.lock().unwrap().collect_notes_again,
        "second notes-changed during an active pass must set collect_notes_again"
    );
    assert_eq!(deliver_calls.load(Ordering::SeqCst), 1);

    let _ = release_tx.send(());
    collected_rx.recv_timeout(Duration::from_secs(3)).expect("first batch reported");
    list_rx.recv_timeout(Duration::from_secs(3)).expect("queued follow-up pass ran after first finished");
    pc.dispose();
}

/// Options for a link whose socket is already installed, with what each test needs of the rest.
fn guard_options(dir: &TempDir, now: i64) -> PhoneAnywhereOptions {
    PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: Arc::new(NoCalls),
        relay: Arc::new(|| "https://relay.invalid".to_owned()),
        refusal: None,
        changed: None,
        connect: Arc::new(|_| panic!("socket is already installed")),
        now: Some(Arc::new(move || now)),
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: None,
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: None,
        computer_name: None,
        mcp: None,
    }
}

// The engine never said whether the note's turn started: the words may already be at work (F3401).
#[test]
fn a_note_whose_start_was_never_answered_is_not_sent_again_nor_called_sent() {
    let dir = TempDir::new("notes-unknown");
    let now = 1_790_000_000_000i64;
    let room = "room_notes_unsure";
    let delivered = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&delivered);
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        notes: Some(Arc::new(FnNotes {
            f: Box::new(move |_, _| {
                count.fetch_add(1, Ordering::SeqCst);
                NoteDelivery::Unknown
            }),
        })),
        ..guard_options(&dir, now)
    });
    let (collected_tx, collected_rx) = mpsc::channel();
    let wire = Arc::new(NotesWire {
        owner: Arc::downgrade(&pc.inner),
        batches: Mutex::new(Vec::new()),
        collected_tx: Mutex::new(collected_tx),
        list_tx: None,
    });
    let (device_id, dev_link) = install_paired_device(&pc, wire.clone(), room, now);
    let note = |id: &str| {
        sealed_note_box(room, &device_id, &dev_link, id, "nid_unsure_note_01", "Ship it", now)
    };
    // The second time is the relay handing it back because it never heard the first answer.
    for id in ["1790000000001-unsure01", "1790000000002-unsure01"] {
        wire.batches.lock().unwrap().push(vec![note(id)]);
        pc.inner.heard_frame(CURRENT, r#"{"t":"notes-changed"}"#);
        let told = collected_rx.recv_timeout(Duration::from_secs(30)).expect("the relay is told about the note");
        assert_eq!(told["notes"], json!([]));
        assert_eq!(told["held"], json!([{ "note": id, "why": "failed" }]));
    }
    assert_eq!(delivered.load(Ordering::SeqCst), 1);
    let taken = pc.inner.state.lock().unwrap().saved.as_ref().unwrap().notes_taken.clone();
    assert_eq!(taken, ["nid_unsure_note_01"]);
    pc.dispose();
}

/// Reads the saved link at the moment a browser's asks are handed over.
struct DeskReadsFile {
    file: PathBuf,
    heard: Mutex<Vec<Value>>,
}
impl DeskCallbacks for DeskReadsFile {
    fn frame(&self, _: &str, _: Vec<Value>) {
        let saved = fs::read_to_string(&self.file).unwrap_or_default();
        self.heard.lock().unwrap().push(serde_json::from_str(&saved).unwrap_or(Value::Null));
    }
    fn forget(&self, _: &str) {}
}

// phone-anywhere.ts:588 saves it too. Without it, the same sealed frame sent again after a crash is done again (F4603).
#[test]
fn a_browsers_frame_number_is_on_disk_before_its_action_and_its_own_session_is_never_forgotten() {
    let dir = TempDir::new("desk-seen-on-disk");
    let now = 1_790_000_000_000i64;
    let desk = Arc::new(DeskReadsFile {
        file: dir.path().join(PHONE_ANYWHERE_FILE),
        heard: Mutex::new(Vec::new()),
    });
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions { desk: Some(desk.clone()), ..guard_options(&dir, now) });
    let (collected_tx, _collected_rx) = mpsc::channel();
    let wire = Arc::new(NotesWire {
        owner: Arc::downgrade(&pc.inner),
        batches: Mutex::new(Vec::new()),
        collected_tx: Mutex::new(collected_tx),
        list_tx: None,
    });
    let (device, _link) = install_paired_device(&pc, wire, "room_desk_on_disk", now);
    let message = DeviceMessage { connection: CURRENT, room: "room_desk_on_disk".into(), link: pc.inner.state.lock().unwrap().keys[&device], n: String::new(), c: String::new() };
    {
        let mut st = pc.inner.state.lock().unwrap();
        let entry = &mut st.saved.as_mut().unwrap().devices[0];
        entry.desk = true;
        // Sixteen earlier pages, each further on than the one just opened.
        for n in 0..16u64 {
            entry.desk_seen.insert(format!("older_page_{n:02}"), 1_000 + n);
        }
    }
    let frame = |q: u64, channel: &str| {
        json!({ "v": 1, "kind": "desk", "s": "page_just_opened", "q": q, "t": now,
            "items": [{ "kind": "call", "id": format!("ask{q}"), "channel": channel, "args": "[]" }] })
    };
    pc.inner.handle_desk_frame(&device, &message, &frame(1, "folder:switch"));
    pc.inner.handle_desk_frame(&device, &message, &frame(1, "folder:switch"));
    let heard = desk.heard.lock().unwrap().clone();
    assert_eq!(heard.len(), 1, "the same frame again does nothing");
    assert_eq!(heard[0]["devices"][0]["deskSeen"]["page_just_opened"], json!(1));
    assert_eq!(heard[0]["devices"][0]["deskSeen"].as_object().unwrap().len(), 16);
    pc.dispose();
}

// The relay never answers "remove". Closing Locust ends that wait instead of sitting it out on the window's thread (F3608).
#[test]
fn closing_does_not_wait_for_a_relay_that_says_nothing() {
    let dir = TempDir::new("dispose-dead-line");
    let now = 1_790_000_000_000i64;
    let pc = PhoneAnywhere::new(guard_options(&dir, now));
    let (collected_tx, _collected_rx) = mpsc::channel();
    let wire = Arc::new(NotesWire {
        owner: Arc::downgrade(&pc.inner),
        batches: Mutex::new(Vec::new()),
        collected_tx: Mutex::new(collected_tx),
        list_tx: None,
    });
    let (device, _link) = install_paired_device(&pc, wire, "room_dead_line_01", now);
    let removing = {
        let pc = pc.clone();
        std::thread::spawn(move || pc.remove(&device))
    };
    let waiting_since = std::time::Instant::now();
    while pc.inner.pending.lock().unwrap().commands.is_empty() {
        assert!(waiting_since.elapsed() < Duration::from_secs(30), "the relay was never asked");
        std::thread::sleep(Duration::from_millis(5));
    }
    let closing = std::time::Instant::now();
    pc.dispose();
    assert!(closing.elapsed() < Duration::from_millis(COMMAND_MS / 2), "{:?}", closing.elapsed());
    removing.join().unwrap();
}

/// A line that takes frames only while it is up.
struct BreakingWire {
    up: AtomicBool,
    /// Refuses one frame, after this, and takes the rest.
    first: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    took: Mutex<Vec<String>>,
}

impl BreakingWire {
    fn new(up: bool) -> Arc<Self> {
        Arc::new(Self { up: AtomicBool::new(up), first: Mutex::new(None), took: Mutex::new(Vec::new()) })
    }
    fn refusing_first(then: Option<Box<dyn FnOnce() + Send>>) -> Arc<Self> {
        let wire = Self::new(true);
        *wire.first.lock().unwrap() = Some(then.unwrap_or_else(|| Box::new(|| {})));
        wire
    }
    fn took(&self) -> Vec<String> {
        self.took.lock().unwrap().clone()
    }
}

impl RelaySocket for BreakingWire {
    fn send(&self, text: String) -> Result<(), String> {
        let first = self.first.lock().unwrap().take();
        if let Some(then) = first {
            then();
            return Err("the line took nothing yet".into());
        }
        if !self.up.load(Ordering::SeqCst) {
            return Err("the line is gone".into());
        }
        let frame: Value = serde_json::from_str(&text).unwrap();
        self.took.lock().unwrap().push(frame["n"].as_str().unwrap().to_owned());
        Ok(())
    }
    fn close(&self) {}
    fn set_callbacks(&self, _: Arc<dyn RelaySocketCallbacks>) {}
}

/// Takes each frame only once it is let.
struct SlowWire { asked: Mutex<std::sync::mpsc::Sender<()>>, let_go: Mutex<std::sync::mpsc::Receiver<()>> }
impl RelaySocket for SlowWire {
    fn send(&self, _: String) -> Result<(), String> {
        self.asked.lock().unwrap().send(()).unwrap();
        self.let_go.lock().unwrap().recv().unwrap();
        Ok(())
    }
    fn close(&self) {}
    fn set_callbacks(&self, _: Arc<dyn RelaySocketCallbacks>) {}
}

/// A phone's answer leaves the queue only when a line took it, and one no line takes does not hold up the rest.
#[test]
fn a_phones_answer_waits_for_a_line_that_takes_it() {
    let dir = TempDir::new("answer-waits");
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: Arc::new(NoCalls),
        relay: Arc::new(|| "https://relay.invalid".to_owned()),
        refusal: None,
        changed: None,
        connect: Arc::new(|_| panic!("the lines are put in by hand")),
        now: None,
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: None,
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: None,
        computer_name: None,
        mcp: None,
    });
    let link = LinkKeys { seal: [1; 32], open: [2; 32] };
    let line = |id: u64, wire: &Arc<BreakingWire>| {
        let mut st = pc.inner.state.lock().unwrap();
        st.socket = Some((id, wire.clone()));
        st.connected = true;
    };
    let gone = BreakingWire::new(false);
    line(CURRENT, &gone);
    {
        let mut st = pc.inner.state.lock().unwrap();
        st.keys.insert("phone".into(), link);
        st.saved = Some(Saved {
            relay: "https://relay.invalid".into(),
            room: "room_answers_001".into(),
            token: "tok".into(),
            private_key: None,
            public_key: String::new(),
            devices: vec![SavedDevice {
                id: "phone".into(), name: "Phone".into(), key: String::new(), added: 0, seen: None, seq: 0, push: None,
                desk: false, desk_seen: HashMap::new(), via: None,
            }],
            pending_removals: Vec::new(),
            night_approvals: false,
            notes_taken: Vec::new(),
            closing: false,
            github: None,
        });
    }
    let message = DeviceMessage {
        connection: CURRENT, room: "room_answers_001".into(), link, n: String::new(), c: String::new(),
    };
    let answer = |words: &str| pc.inner.send_device_reply("phone", &message, json!({ "t": "send", "to": "phone", "n": words }));
    answer("first");
    answer("second");
    assert_eq!(pc.inner.state.lock().unwrap().deferred_replies.len(), 2);

    // The next line fails as well: both are still there, in order.
    line(CURRENT + 1, &gone);
    pc.inner.flush_device_replies(CURRENT + 1);
    assert_eq!(pc.inner.state.lock().unwrap().deferred_replies.len(), 2);
    let good = BreakingWire::new(true);
    line(CURRENT + 2, &good);
    pc.inner.flush_device_replies(CURRENT + 2);
    assert_eq!(good.took(), ["first", "second"]);
    assert!(pc.inner.state.lock().unwrap().deferred_replies.is_empty());

    // One that no line takes is let go in the end, and the one behind it is sent.
    line(CURRENT, &gone);
    answer("never");
    answer("behind it");
    line(CURRENT + 3, &gone);
    pc.inner.flush_device_replies(CURRENT + 3);
    assert_eq!(pc.inner.state.lock().unwrap().deferred_replies.len(), 2, "refused by two lines, it still waits");
    // The third line refuses it and then takes frames: the one behind it goes on that same line.
    let once = BreakingWire::refusing_first(None);
    line(CURRENT + 4, &once);
    pc.inner.flush_device_replies(CURRENT + 4);
    assert_eq!(once.took(), ["behind it"]);
    assert!(pc.inner.state.lock().unwrap().deferred_replies.is_empty());

    // A new line comes while the old one is failing, and finds nothing waiting: the reply still goes on it.
    line(CURRENT, &gone);
    answer("between lines");
    let next = BreakingWire::new(true);
    let (inner, newer) = (pc.inner.clone(), next.clone());
    let failing = BreakingWire::refusing_first(Some(Box::new(move || {
        inner.state.lock().unwrap().socket = Some((CURRENT + 6, newer.clone()));
        inner.flush_device_replies(CURRENT + 6);
    })));
    line(CURRENT + 5, &failing);
    pc.inner.flush_device_replies(CURRENT + 5);
    assert_eq!(next.took(), ["between lines"]);

    // One refused on a line that then takes the next answer is not left waiting for another line.
    let shaky = BreakingWire::refusing_first(None);
    line(CURRENT, &shaky);
    answer("refused once");
    answer("taken");
    assert_eq!(shaky.took(), ["taken", "refused once"]);

    // The same, with the next answer taken while the first is still on its way to being refused: nothing waited yet when
    // it was sent. First for one just being answered, then for one that had waited already.
    let while_it_fails = |name: &'static str| {
        let (inner, words) = (pc.inner.clone(), DeviceMessage {
            connection: CURRENT, room: "room_answers_001".into(), link, n: String::new(), c: String::new(),
        });
        BreakingWire::refusing_first(Some(Box::new(move || {
            inner.send_device_reply("phone", &words, json!({ "t": "send", "to": "phone", "n": name }));
        })))
    };
    let busy = while_it_fails("taken meanwhile");
    line(CURRENT, &busy);
    answer("refused meanwhile");
    assert_eq!(busy.took(), ["taken meanwhile", "refused meanwhile"]);
    line(CURRENT, &gone);
    answer("waited");
    let busy = while_it_fails("taken beside it");
    line(CURRENT, &busy);
    pc.inner.flush_device_replies(CURRENT);
    assert_eq!(busy.took(), ["taken beside it", "waited"]);
    assert!(pc.inner.state.lock().unwrap().deferred_replies.is_empty());

    // What the line before took late says nothing of this one: it is not tried again here, and the next line has it.
    line(CURRENT, &gone);
    answer("for the third line");
    let ((asked, was_asked), (let_go, may_go)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
    pc.inner.state.lock().unwrap().socket =
        Some((CURRENT, Arc::new(SlowWire { asked: Mutex::new(asked), let_go: Mutex::new(may_go) })));
    let late = {
        let (inner, words) = (pc.inner.clone(), DeviceMessage {
            connection: CURRENT, room: "room_answers_001".into(), link, n: String::new(), c: String::new(),
        });
        std::thread::spawn(move || inner.send_device_reply("phone", &words, json!({ "t": "send", "to": "phone", "n": "late" })))
    };
    was_asked.recv().unwrap();
    let second = BreakingWire::refusing_first(Some(Box::new(move || {
        let_go.send(()).unwrap();
        late.join().unwrap();
    })));
    second.up.store(false, Ordering::SeqCst);
    line(CURRENT + 1, &second);
    pc.inner.flush_device_replies(CURRENT + 1);
    let third = BreakingWire::new(true);
    line(CURRENT + 2, &third);
    pc.inner.flush_device_replies(CURRENT + 2);
    assert_eq!(third.took(), ["for the third line"]);
    pc.dispose();
}

// M29 conditional: a removed phone no longer keeps its unsent reply in memory.
#[test]
fn removing_a_phone_releases_its_waiting_reply_even_before_the_relay_confirms_removal() {
    let dir=TempDir::new("remove-held-reply");
    let pc=PhoneAnywhere::new(guard_options(&dir,1_800_000_000_000));
    let wire=BreakingWire::new(false);
    let room="fixture-room";
    let (device,_)=install_paired_device(&pc,wire.clone(),room,pc.inner.now());
    let link=pc.inner.state.lock().unwrap().keys[&device];
    let message=DeviceMessage{connection:CURRENT,room:room.into(),link,n:String::new(),c:String::new()};
    pc.inner.send_device_reply(&device,&message,json!({"t":"send","to":device,"n":"fixture-held"}));
    assert_eq!(pc.inner.state.lock().unwrap().deferred_replies.len(),1);
    assert!(pc.remove(&device).devices.is_empty());
    let st=pc.inner.state.lock().unwrap();
    assert!(st.saved.as_ref().unwrap().pending_removals.contains(&device));
    assert!(st.deferred_replies.is_empty(),"the removed phone no longer retains its unsent reply");
    drop(st);
    pc.dispose();
}

#[derive(Default)]
struct ResetWitnessWire {
    callbacks: Mutex<Option<Arc<dyn RelaySocketCallbacks>>>,
    sent: Mutex<Vec<Value>>,
}

impl RelaySocket for ResetWitnessWire {
    fn send(&self, text: String) -> Result<(), String> {
        if text == "ping" { return Ok(()); }
        let frame: Value = serde_json::from_str(&text).unwrap();
        let reply = match frame["t"].as_str() {
            Some("auth") => Some(json!({"t":"ok","as":"pc","devices":[]})),
            Some("pair-open" | "reset") => Some(json!({"t":"done","id":frame["id"]})),
            _ => None,
        };
        self.sent.lock().unwrap().push(frame);
        if let Some(reply) = reply {
            let callback = self.callbacks.lock().unwrap().clone().unwrap();
            callback.on_message(reply.to_string());
        }
        Ok(())
    }
    fn close(&self) {
        self.callbacks.lock().unwrap().take();
    }
    fn set_callbacks(&self, callback: Arc<dyn RelaySocketCallbacks>) {
        *self.callbacks.lock().unwrap() = Some(callback.clone());
        callback.on_open();
    }
}

// M30 conditional: a wake reconnect is already scheduled, but its actual
// worker has not been spawned. The public Off press must transfer the
// scheduled attempt to the room-reset road. Hold at the fixture's real
// retry_ms callback, not an artificial write of retry_wake_only.
#[test]
fn turning_off_takes_over_a_scheduled_wake_reconnect_and_finishes_the_room_reset() {
    let dir=TempDir::new("wake-then-off");
    let initial=Arc::new(ResetWitnessWire::default());
    let reset=Arc::new(ResetWitnessWire::default());
    let connects=Arc::new(AtomicUsize::new(0));
    let (entered,scheduled)=mpsc::channel();
    let (release,released)=mpsc::channel();
    let gate=Arc::new(Mutex::new(Some((entered,released))));
    let mut options=guard_options(&dir,1_800_000_000_000);
    options.connect={
        let initial=initial.clone();let reset=reset.clone();let connects=connects.clone();
        Arc::new(move |_| {
            let socket=if connects.fetch_add(1,Ordering::SeqCst)==0 {initial.clone()} else {reset.clone()};
            Ok(socket as Arc<dyn RelaySocket>)
        })
    };
    options.retry_ms=Some(Arc::new(move |_| {
        let held=gate.lock().unwrap().take();
        if let Some((entered,released))=held {
            entered.send(()).unwrap();let _=released.recv();
        }
        0
    }));
    let pc=PhoneAnywhere::new(options);
    *pc.inner.heartbeat_register.lock().unwrap()=Some(Box::new(|_|{}));
    assert!(pc.set_enabled(true).enabled);
    let connection=pc.inner.state.lock().unwrap().socket.as_ref().unwrap().0;
    *pc.inner.heartbeat_register.lock().unwrap()=Some(Box::new(|_|{}));
    let owner=pc.inner.clone();
    let wake=std::thread::spawn(move||owner.after_sleep(connection));
    scheduled.recv_timeout(crate::load_waits::UNDER_LOAD).expect("wake actually scheduled the retry");
    // The old socket was retired by the wake; only the retry remains.
    assert!(pc.inner.state.lock().unwrap().socket.is_none());
    let off=pc.set_enabled(false);
    assert!(!off.enabled);
    assert!(pc.closing());
    release.send(()).unwrap();
    assert!(wake.join().unwrap());
    // The only initial worker is the claimed wake retry, which can in turn
    // spawn the closure that actually resets the room. No heartbeat threads.
    loop {
        let workers=std::mem::take(&mut *pc.inner.in_flight.lock().unwrap());
        if workers.is_empty(){break;}
        for worker in workers {worker.join().unwrap();}
    }
    assert!(reset.sent.lock().unwrap().iter().any(|frame|frame["t"]=="reset"),
        "the scheduled wake retry must carry the Off press to the real reset");
    assert_eq!(connects.load(Ordering::SeqCst),2);
    assert!(!pc.closing());
    assert!(pc.inner.state.lock().unwrap().saved.is_none());
    pc.dispose();
}
