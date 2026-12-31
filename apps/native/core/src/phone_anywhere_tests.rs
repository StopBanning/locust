use crate::desk::{DeskJoiner, DeskPart, desk_parts};
use crate::phone_alerts::{AlertKind, PhoneAlert};
use crate::phone_anywhere::{
    AwayCallbacks, AwayForPhone, DeskCallbacks, HooksCallbacks, McpCallbacks, NOTE_SENDS_WITHIN_MS,
    NoteDelivery, NotesCallbacks, PHONE_ANYWHERE_FILE, PhoneAnywhere, PhoneAnywhereOptions,
    RelayLetter, RelaySocket, RelaySocketCallbacks, away_found_alert_json,
    PhoneArchiveError, SavedPhoneReceipt, probe_saved_phone, set_aside_damaged_phone_named_for_test as set_aside_damaged_phone_named,
};
use crate::phone_host::{PhoneCalls, PhoneSent, PhoneState, PhoneTurn, PhoneWaiting};
use crate::relay_crypto::{
    Direction, LinkKeys, LinkSide, aad_of, device_id_of, from_base64url, link_keys, new_pc_keys,
    open_json, p256_generate_keypair, pairing_proof, pairing_token, random_bytes, random_text,
    same_text, seal_json, sha256_b64url, to_base64url,
};
use crate::web_push::open_push;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---- Temp dir helper ------------------------------------------------------------------------------------------------

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", random_text(10)));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &PathBuf {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The relay lists letters by their ids, and a phone asks for those after the last one it has: two in one millisecond
/// keep the order they came in.
fn letter_id(at: i64) -> String {
    static LAST: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    let next = |last: i64| Some(at.max(last + 1));
    let last = LAST.try_update(std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst, next).unwrap();
    format!("{:013}-{}", at.max(last + 1), random_text(6))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn until(timeout_ms: u64, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    while !check() {
        assert!(Instant::now() < deadline, "condition never happened");
        std::thread::sleep(Duration::from_millis(5));
    }
}

// ---- In-memory relay room (mirrors apps/relay/src/room-core.ts) -----------------------------------------------------

#[derive(Clone, Debug)]
enum PeerRole {
    New,
    Pc,
    Device(String),
    Pairing { tag: String, sent: bool },
}

impl PeerRole {
    fn address(&self) -> Option<String> {
        match self {
            Self::New => None,
            Self::Pc => Some("pc".to_owned()),
            Self::Device(d) => Some(d.clone()),
            Self::Pairing { tag, .. } => Some(format!("pairing:{tag}")),
        }
    }
}

enum SocketEvent {
    Open,
    Message(String),
    Close,
}

type SocketEvents = Arc<Mutex<Option<mpsc::Sender<SocketEvent>>>>;

struct RelayPeer {
    role: PeerRole,
    callbacks: SocketEvents,
}

impl RelayPeer {
    fn deliver_message(&self, text: String) {
        if let Some(tx) = self.callbacks.lock().unwrap().as_ref() {
            let _ = tx.send(SocketEvent::Message(text));
        }
    }

    fn deliver_frame(&self, frame: Value) {
        self.deliver_message(frame.to_string());
    }

    fn deliver_close(&self) {
        if let Some(tx) = self.callbacks.lock().unwrap().take() {
            let _ = tx.send(SocketEvent::Close);
        }
    }
}

#[derive(Clone, Debug)]
struct StoredHook {
    hash: String,
    lost: u64,
}

#[derive(Clone, Debug)]
struct StoredAwayAlert {
    device: String,
    endpoint: String,
    found: String,
    brief: String,
}

#[derive(Clone, Debug)]
struct StoredNote {
    id: String,
    at: i64,
    device: String,
    n: String,
    c: String,
    held: Option<String>,
}

#[derive(Clone, Debug)]
struct StoredLetter {
    id: String,
    at: i64,
    from: String,
    hook: Option<String>,
    n: Option<String>,
    c: Option<String>,
    body: Option<String>,
    content_type: Option<String>,
}

struct RoomState {
    owner: Option<String>,
    devices: HashMap<String, String>,
    pairing: Option<(String, i64, usize)>,
    hold_pair_close_ack: Option<mpsc::Sender<(u64, Option<String>)>>,
    hold_allow_ack:Option<mpsc::Sender<(u64,Option<String>)>>,
    hold_remove_ack: Option<mpsc::Sender<(u64,Option<String>)>>,
    away_hash: Option<String>,
    away_alerts: Vec<StoredAwayAlert>,
    hooks: HashMap<String, StoredHook>,
    letters: Vec<StoredLetter>,
    notes: Vec<StoredNote>,
    peers: HashMap<u64, RelayPeer>,
    next_peer: u64,
    pc_auths: usize,
    push_fn: Option<Arc<dyn Fn(&str, &str) -> u16 + Send + Sync>>,
    github_forget: Option<Arc<dyn Fn(u64, &str) + Send + Sync>>,
    github_link: Option<(String, i64, String, String)>,
    github_account: Option<(u64, String, String, String, String)>,
    github_tickets: Vec<(String, i64)>,
    /// What the PC told the relay about other apps (`mcp-open`/`mcp-close`), and what it answered them.
    mcp_told: Vec<String>,
    mcp_answers: Vec<Value>,
}

impl RoomState {
    fn new(push_fn: Option<Arc<dyn Fn(&str, &str) -> u16 + Send + Sync>>) -> Self {
        Self {
            owner: None,
            devices: HashMap::new(),
            pairing: None,
            hold_pair_close_ack: None,
            hold_allow_ack:None,
            hold_remove_ack: None,
            away_hash: None,
            away_alerts: Vec::new(),
            hooks: HashMap::new(),
            letters: Vec::new(),
            notes: Vec::new(),
            peers: HashMap::new(),
            next_peer: 1,
            pc_auths: 0,
            push_fn,
            github_forget: None,
            github_link: None,
            github_account: None,
            github_tickets: Vec::new(),
            mcp_told: Vec::new(),
            mcp_answers: Vec::new(),
        }
    }

    fn stored_count(&self) -> usize {
        usize::from(self.owner.is_some())
            + self.devices.len()
            + self.hooks.len()
            + self.letters.len()
            + self.notes.len()
            + self.away_alerts.len()
    }

    fn pc_peer_id(&self, except: Option<u64>) -> Option<u64> {
        self.peers
            .iter()
            .find(|&(&id, p)| Some(id) != except && matches!(p.role, PeerRole::Pc))
            .map(|(&id, _)| id)
    }

    fn send_to(&self, peer_id: u64, frame: Value) {
        if let Some(p) = self.peers.get(&peer_id) {
            p.deliver_frame(frame);
        }
    }

    fn handle_message(&mut self, peer_id: u64, text: &str) {
        if text == "ping" {
            if let Some(p) = self.peers.get(&peer_id) {
                p.deliver_message("pong".to_owned());
            }
            return;
        }
        let Ok(frame) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let Some(t) = frame.get("t").and_then(Value::as_str) else {
            return;
        };
        let cmd_id = frame.get("id").and_then(Value::as_str).map(str::to_owned);
        let role = match self.peers.get(&peer_id) {
            Some(p) => p.role.clone(),
            None => return,
        };

        if matches!(role, PeerRole::New) {
            if t != "auth" {
                self.send_to(peer_id, json!({ "t": "err", "code": "auth" }));
                if let Some(p) = self.peers.remove(&peer_id) {
                    p.deliver_close();
                }
                return;
            }
            self.handle_auth(peer_id, &frame);
            return;
        }

        match t {
            "send" => {
                let Some(to) = frame.get("to").and_then(Value::as_str) else {
                    return;
                };
                let (Some(n), Some(c)) = (
                    frame.get("n").and_then(Value::as_str),
                    frame.get("c").and_then(Value::as_str),
                ) else {
                    return;
                };
                let k = frame.get("k").and_then(Value::as_str);
                let Some(from) = role.address() else {
                    return;
                };
                if let PeerRole::Pairing { sent, .. } = &role {
                    if to != "pc" || *sent || k.is_none() {
                        self.send_to(peer_id, json!({ "t": "err", "code": "bad-frame" }));
                        return;
                    }
                } else if k.is_some() {
                    self.send_to(peer_id, json!({ "t": "err", "code": "bad-frame" }));
                    return;
                }
                let targets: Vec<u64> = self
                    .peers
                    .iter()
                    .filter(|&(&id, p)| id != peer_id && p.role.address().as_deref() == Some(to))
                    .map(|(&id, _)| id)
                    .collect();
                if targets.is_empty() {
                    let code = if to == "pc" { "pc-offline" } else { "peer-offline" };
                    self.send_to(peer_id, json!({ "t": "err", "code": code }));
                    return;
                }
                if let Some(p) = self.peers.get_mut(&peer_id)
                    && let PeerRole::Pairing { sent, .. } = &mut p.role
                {
                    *sent = true;
                }
                let mut msg = json!({ "t": "msg", "from": from, "n": n, "c": c });
                if let Some(k) = k {
                    msg["k"] = json!(k);
                }
                for target in targets {
                    self.send_to(target, msg.clone());
                }
            }
            "allow" if matches!(role, PeerRole::Pc) => {
                if let (Some(device), Some(hash)) = (
                    frame.get("device").and_then(Value::as_str),
                    frame.get("hash").and_then(Value::as_str),
                ) {
                    self.devices.insert(device.to_owned(), hash.to_owned());
                    if let Some(gate)=self.hold_allow_ack.take(){gate.send((peer_id,cmd_id)).unwrap();}
                    else{self.send_done(peer_id, "allow", cmd_id);}
                }
            }
            "remove" if matches!(role, PeerRole::Pc) => {
                if let Some(device) = frame.get("device").and_then(Value::as_str) {
                    self.devices.remove(device);
                    self.notes.retain(|n| n.device != device);
                    self.away_alerts.retain(|a| a.device != device);
                    let doomed: Vec<u64> = self
                        .peers
                        .iter()
                        .filter(|(_, p)| matches!(&p.role, PeerRole::Device(d) if d == device))
                        .map(|(&id, _)| id)
                        .collect();
                    for id in doomed {
                        self.send_to(id, json!({ "t": "removed" }));
                        if let Some(p) = self.peers.remove(&id) {
                            p.deliver_close();
                        }
                    }
                    if let Some(gate) = self.hold_remove_ack.take() { gate.send((peer_id, cmd_id)).unwrap(); }
                    else { self.send_done(peer_id, "remove", cmd_id); }
                }
            }
            "pair-open" if matches!(role, PeerRole::Pc) => {
                if let (Some(hash), Some(until)) = (
                    frame.get("hash").and_then(Value::as_str),
                    frame.get("until").and_then(Value::as_i64),
                ) {
                    self.pairing = Some((hash.to_owned(), until, 0));
                    self.send_done(peer_id, "pair-open", cmd_id);
                }
            }
            "pair-close" if matches!(role, PeerRole::Pc) => {
                self.pairing = None;
                if let Some(gate) = self.hold_pair_close_ack.take() {
                    gate.send((peer_id, cmd_id)).unwrap();
                } else {
                    self.send_done(peer_id, "pair-close", cmd_id);
                }
            }
            "github-open" if matches!(role, PeerRole::Pc) => {
                if self.github_forget.is_none() {
                    self.send_err(peer_id, "github-off", cmd_id);
                    return;
                }
                if let (Some(hash), Some(key), Some(name)) = (
                    frame.get("hash").and_then(Value::as_str),
                    frame.get("key").and_then(Value::as_str),
                    frame.get("name").and_then(Value::as_str),
                ) {
                    self.github_link = Some((
                        hash.to_owned(),
                        now_ms() + 10 * 60_000,
                        key.to_owned(),
                        name.to_owned(),
                    ));
                    self.send_done(peer_id, "github-open", cmd_id);
                }
            }
            "github-close" if matches!(role, PeerRole::Pc) => {
                if let (Some(forget), Some((user, _, _, _, room))) =
                    (&self.github_forget, self.github_account.take())
                {
                    forget(user, &room);
                }
                self.github_link = None;
                self.github_tickets.clear();
                self.send_done(peer_id, "github-close", cmd_id);
            }
            "reset" if matches!(role, PeerRole::Pc) => {
                self.owner = None;
                self.devices.clear();
                self.pairing = None;
                self.away_hash = None;
                self.away_alerts.clear();
                self.hooks.clear();
                self.letters.clear();
                self.notes.clear();
                let others: Vec<u64> = self
                    .peers
                    .keys()
                    .copied()
                    .filter(|&id| id != peer_id)
                    .collect();
                for id in others {
                    if let Some(p) = self.peers.remove(&id) {
                        p.deliver_close();
                    }
                }
                self.send_done(peer_id, "reset", cmd_id);
            }
            "push" if matches!(role, PeerRole::Pc) => {
                let (Some(endpoint), Some(body)) = (
                    frame.get("endpoint").and_then(Value::as_str),
                    frame.get("body").and_then(Value::as_str),
                ) else {
                    return;
                };
                let status = match &self.push_fn {
                    Some(f) => f(endpoint, body),
                    None => {
                        self.send_err(peer_id, "push-off", cmd_id);
                        return;
                    }
                };
                if status == 404 || status == 410 {
                    self.send_err(peer_id, "push-gone", cmd_id);
                } else if (200..300).contains(&status) {
                    self.send_done(peer_id, "push", cmd_id);
                } else {
                    self.send_err(peer_id, "push-failed", cmd_id);
                }
            }
            "hook-open" if matches!(role, PeerRole::Pc) => {
                if let (Some(hook), Some(hash)) = (
                    frame.get("hook").and_then(Value::as_str),
                    frame.get("hash").and_then(Value::as_str),
                ) {
                    let lost = self.hooks.get(hook).map(|h| h.lost).unwrap_or(0);
                    self.hooks.insert(
                        hook.to_owned(),
                        StoredHook {
                            hash: hash.to_owned(),
                            lost,
                        },
                    );
                    self.send_done(peer_id, "hook-open", cmd_id);
                }
            }
            "hook-close" if matches!(role, PeerRole::Pc) => {
                if let Some(hook) = frame.get("hook").and_then(Value::as_str) {
                    self.hooks.remove(hook);
                    self.letters.retain(|l| l.hook.as_deref() != Some(hook));
                    self.send_done(peer_id, "hook-close", cmd_id);
                }
            }
            "hook-letters" if matches!(role, PeerRole::Pc) => {
                if let Some(hook) = frame.get("hook").and_then(Value::as_str) {
                    let items: Vec<Value> = self
                        .letters
                        .iter()
                        .filter(|l| l.hook.as_deref() == Some(hook))
                        .take(10)
                        .map(|l| {
                            json!({
                                "id": l.id,
                                "at": l.at,
                                "hook": hook,
                                "body": l.body.clone().unwrap_or_default(),
                                "contentType": l.content_type.clone().unwrap_or_default(),
                            })
                        })
                        .collect();
                    let lost = self.hooks.get(hook).map(|h| h.lost).unwrap_or(0);
                    let mut resp = json!({ "t": "hook-letters", "items": items, "lost": lost });
                    if let Some(id) = cmd_id {
                        resp["id"] = json!(id);
                    }
                    self.send_to(peer_id, resp);
                }
            }
            "hook-collected" if matches!(role, PeerRole::Pc) => {
                if let (Some(hook), Some(ids)) = (
                    frame.get("hook").and_then(Value::as_str),
                    frame.get("letters").and_then(Value::as_array),
                ) {
                    let set: Vec<&str> = ids.iter().filter_map(Value::as_str).collect();
                    self.letters.retain(|l| {
                        !(l.hook.as_deref() == Some(hook) && set.contains(&l.id.as_str()))
                    });
                    self.send_done(peer_id, "hook-collected", cmd_id);
                }
            }
            "away-open" if matches!(role, PeerRole::Pc) => {
                if let Some(hash) = frame.get("hash").and_then(Value::as_str) {
                    self.away_hash = Some(hash.to_owned());
                    self.send_done(peer_id, "away-open", cmd_id);
                }
            }
            "away-close" if matches!(role, PeerRole::Pc) => {
                self.away_hash = None;
                self.away_alerts.clear();
                self.letters.retain(|l| l.from == "hook");
                self.send_done(peer_id, "away-close", cmd_id);
            }
            "away-alerts" if matches!(role, PeerRole::Pc) => {
                if let Some(arr) = frame.get("alerts").and_then(Value::as_array) {
                    self.away_alerts = arr
                        .iter()
                        .filter_map(|v| {
                            let o = v.as_object()?;
                            let device = o.get("device")?.as_str()?.to_owned();
                            if !self.devices.contains_key(&device) {
                                return None;
                            }
                            Some(StoredAwayAlert {
                                device,
                                endpoint: o.get("endpoint")?.as_str()?.to_owned(),
                                found: o.get("found")?.as_str()?.to_owned(),
                                brief: o.get("brief")?.as_str()?.to_owned(),
                            })
                        })
                        .collect();
                    self.send_done(peer_id, "away-alerts", cmd_id);
                }
            }
            "post" if matches!(role, PeerRole::Pc) => {
                if let (Some(n), Some(c)) = (
                    frame.get("n").and_then(Value::as_str),
                    frame.get("c").and_then(Value::as_str),
                ) {
                    let at = now_ms();
                    let id = letter_id(at);
                    let letter = StoredLetter {
                        id: id.clone(),
                        at,
                        from: "pc".to_owned(),
                        hook: None,
                        n: Some(n.to_owned()),
                        c: Some(c.to_owned()),
                        body: None,
                        content_type: None,
                    };
                    self.letters.push(letter);
                    self.send_done(peer_id, "post", cmd_id);
                }
            }
            "letters" if matches!(role, PeerRole::Pc | PeerRole::Device(_)) => {
                let after = frame.get("after").and_then(Value::as_str);
                let items: Vec<Value> = self
                    .letters
                    .iter()
                    .filter(|l| l.from != "hook")
                    .filter(|l| after.is_none_or(|a| l.id.as_str() > a))
                    .map(|l| {
                        json!({
                            "id": l.id,
                            "at": l.at,
                            "from": l.from,
                            "n": l.n.clone().unwrap_or_default(),
                            "c": l.c.clone().unwrap_or_default(),
                        })
                    })
                    .collect();
                let mut resp = json!({ "t": "letters", "items": items, "more": false });
                if let Some(id) = cmd_id {
                    resp["id"] = json!(id);
                }
                self.send_to(peer_id, resp);
            }
            "note" => {
                if let PeerRole::Device(device) = role
                    && let (Some(n), Some(c)) = (
                        frame.get("n").and_then(Value::as_str),
                        frame.get("c").and_then(Value::as_str),
                    )
                {
                    let at = now_ms();
                    let note_id = format!("{at:013}-{}", random_text(6));
                    self.notes.push(StoredNote {
                        id: note_id.clone(),
                        at,
                        device,
                        n: n.to_owned(),
                        c: c.to_owned(),
                        held: None,
                    });
                    let mut resp = json!({ "t": "noted", "note": note_id });
                    if let Some(id) = cmd_id {
                        resp["id"] = json!(id);
                    }
                    self.send_to(peer_id, resp);
                    if let Some(pc) = self.pc_peer_id(None) {
                        self.send_to(pc, json!({ "t": "notes-changed" }));
                    }
                }
            }
            "notes" => {
                match role {
                    PeerRole::Device(device) => {
                        let items: Vec<Value> = self
                            .notes
                            .iter()
                            .filter(|n| n.device == device)
                            .map(|n| {
                                let mut m = json!({ "id": n.id, "at": n.at });
                                if let Some(h) = &n.held {
                                    m["held"] = json!(h);
                                }
                                m
                            })
                            .collect();
                        let mut resp = json!({ "t": "my-notes", "items": items });
                        if let Some(id) = cmd_id {
                            resp["id"] = json!(id);
                        }
                        self.send_to(peer_id, resp);
                    }
                    PeerRole::Pc => {
                        let items: Vec<Value> = self
                            .notes
                            .iter()
                            .map(|n| {
                                let mut m = json!({
                                    "id": n.id,
                                    "at": n.at,
                                    "device": n.device,
                                    "n": n.n,
                                    "c": n.c,
                                });
                                if let Some(h) = &n.held {
                                    m["held"] = json!(h);
                                }
                                m
                            })
                            .collect();
                        let mut resp = json!({ "t": "notes", "items": items });
                        if let Some(id) = cmd_id {
                            resp["id"] = json!(id);
                        }
                        self.send_to(peer_id, resp);
                    }
                    _ => {}
                }
            }
            "notes-collected" if matches!(role, PeerRole::Pc) => {
                if let (Some(collected), Some(held)) = (
                    frame.get("notes").and_then(Value::as_array),
                    frame.get("held").and_then(Value::as_array),
                ) {
                    let gone: Vec<&str> = collected.iter().filter_map(Value::as_str).collect();
                    self.notes.retain(|n| !gone.contains(&n.id.as_str()));
                    for h in held {
                        if let (Some(nid), Some(why)) = (
                            h.get("note").and_then(Value::as_str),
                            h.get("why").and_then(Value::as_str),
                        ) && let Some(note) = self.notes.iter_mut().find(|n| n.id == nid)
                        {
                            note.held = Some(why.to_owned());
                        }
                    }
                    self.send_done(peer_id, "notes-collected", cmd_id);
                    let dev_peers: Vec<u64> = self
                        .peers
                        .iter()
                        .filter(|(_, p)| matches!(p.role, PeerRole::Device(_)))
                        .map(|(&id, _)| id)
                        .collect();
                    for dp in dev_peers {
                        self.send_to(dp, json!({ "t": "notes-changed" }));
                    }
                }
            }
            "mcp-open" | "mcp-close" if matches!(role, PeerRole::Pc) => {
                self.mcp_told.push(t.to_owned());
                self.send_done(peer_id, t, cmd_id);
            }
            "mcp-answer" if matches!(role, PeerRole::Pc) => {
                self.mcp_answers.push(frame.clone());
            }
            _ => {}
        }
    }

    fn handle_auth(&mut self, peer_id: u64, frame: &Value) {
        let Some(as_kind) = frame.get("as").and_then(Value::as_str) else {
            return;
        };
        let Some(token) = frame.get("token").and_then(Value::as_str) else {
            return;
        };
        let hash = sha256_b64url(token);
        match as_kind {
            "pc" => {
                self.pc_auths += 1;
                if let Some(owner) = &self.owner {
                    if !same_text(owner, &hash) {
                        self.send_to(peer_id, json!({ "t": "err", "code": "auth" }));
                        if let Some(p) = self.peers.remove(&peer_id) {
                            p.deliver_close();
                        }
                        return;
                    }
                } else {
                    self.owner = Some(hash);
                }
                let old_pcs: Vec<u64> = self
                    .peers
                    .iter()
                    .filter(|&(&id, p)| id != peer_id && matches!(p.role, PeerRole::Pc))
                    .map(|(&id, _)| id)
                    .collect();
                for old in old_pcs {
                    if let Some(p) = self.peers.remove(&old) {
                        p.deliver_close();
                    }
                }
                if let Some(p) = self.peers.get_mut(&peer_id) {
                    p.role = PeerRole::Pc;
                }
                let online: Vec<String> = self
                    .peers
                    .values()
                    .filter_map(|p| match &p.role {
                        PeerRole::Device(d) => Some(d.clone()),
                        _ => None,
                    })
                    .collect();
                // room-core.ts accountOf: a relay that offers GitHub always says the room's account, or that it has none.
                let mut ok = json!({ "t": "ok", "as": "pc", "devices": online });
                if self.github_forget.is_some() {
                    ok["github"] = self.github_account.as_ref()
                        .map_or(json!(false), |(user, login, ..)| json!({ "user": user, "login": login }));
                }
                self.send_to(peer_id, ok);
                let others: Vec<u64> = self
                    .peers
                    .iter()
                    .filter(|(_, p)| matches!(p.role, PeerRole::Device(_) | PeerRole::Pairing { .. }))
                    .map(|(&id, _)| id)
                    .collect();
                for o in others {
                    self.send_to(o, json!({ "t": "presence", "pc": true }));
                }
            }
            "device" => {
                let Some(device) = frame.get("device").and_then(Value::as_str) else {
                    return;
                };
                if self.owner.is_none() {
                    self.send_to(peer_id, json!({ "t": "err", "code": "room" }));
                    return;
                }
                let ok = self
                    .devices
                    .get(device)
                    .is_some_and(|h| same_text(h, &hash));
                if !ok {
                    self.send_to(peer_id, json!({ "t": "err", "code": "auth" }));
                    return;
                }
                if let Some(p) = self.peers.get_mut(&peer_id) {
                    p.role = PeerRole::Device(device.to_owned());
                }
                let pc = self.pc_peer_id(Some(peer_id));
                self.send_to(
                    peer_id,
                    json!({ "t": "ok", "as": "device", "pc": pc.is_some() }),
                );
                if let Some(pc_id) = pc {
                    self.send_to(pc_id, json!({ "t": "presence", "device": device, "on": true }));
                }
            }
            "pairing" => {
                if self.owner.is_none() {
                    self.send_to(peer_id, json!({ "t": "err", "code": "room" }));
                    return;
                }
                let now = now_ms();
                // Tickets are checked first and spent once, without costing the code a try.
                self.github_tickets.retain(|(_, until)| *until > now);
                if let Some(pos) = self
                    .github_tickets
                    .iter()
                    .position(|(thash, _)| same_text(thash, &hash))
                {
                    self.github_tickets.remove(pos);
                    let tag = random_text(9);
                    if let Some(p) = self.peers.get_mut(&peer_id) {
                        p.role = PeerRole::Pairing { tag, sent: false };
                    }
                    let pc = self.pc_peer_id(Some(peer_id));
                    self.send_to(
                        peer_id,
                        json!({ "t": "ok", "as": "pairing", "pc": pc.is_some() }),
                    );
                    return;
                }
                let open = match &mut self.pairing {
                    Some((phash, until, tries)) if *until > now && *tries < 10 => {
                        *tries += 1;
                        Some(phash.clone())
                    }
                    _ => None,
                };
                let Some(phash) = open else {
                    let code = if self.github_forget.is_some() {
                        "auth"
                    } else {
                        "pairing-closed"
                    };
                    self.send_to(peer_id, json!({ "t": "err", "code": code }));
                    return;
                };
                if !same_text(&phash, &hash) {
                    self.send_to(peer_id, json!({ "t": "err", "code": "auth" }));
                    return;
                }
                let tag = random_text(9);
                if let Some(p) = self.peers.get_mut(&peer_id) {
                    p.role = PeerRole::Pairing { tag, sent: false };
                }
                let pc = self.pc_peer_id(Some(peer_id));
                self.send_to(
                    peer_id,
                    json!({ "t": "ok", "as": "pairing", "pc": pc.is_some() }),
                );
            }
            _ => {}
        }
    }

    fn handle_closed(&mut self, peer_id: u64) {
        let Some(peer) = self.peers.remove(&peer_id) else {
            return;
        };
        match peer.role {
            PeerRole::Pc if self.pc_peer_id(None).is_none() => {
                let others: Vec<u64> = self
                    .peers
                    .iter()
                    .filter(|(_, p)| matches!(p.role, PeerRole::Device(_) | PeerRole::Pairing { .. }))
                    .map(|(&id, _)| id)
                    .collect();
                for o in others {
                    self.send_to(o, json!({ "t": "presence", "pc": false }));
                }
            }
            PeerRole::Device(dev) => {
                let still_open = self
                    .peers
                    .values()
                    .any(|p| matches!(&p.role, PeerRole::Device(d) if d == &dev));
                if !still_open && let Some(pc_id) = self.pc_peer_id(None) {
                    self.send_to(pc_id, json!({ "t": "presence", "device": dev, "on": false }));
                }
            }
            _ => {}
        }
    }

    fn send_done(&self, peer_id: u64, of: &str, id: Option<String>) {
        let mut f = json!({ "t": "done", "of": of });
        if let Some(id) = id {
            f["id"] = json!(id);
        }
        self.send_to(peer_id, f);
    }

    fn send_err(&self, peer_id: u64, code: &str, id: Option<String>) {
        let mut f = json!({ "t": "err", "code": code });
        if let Some(id) = id {
            f["id"] = json!(id);
        }
        self.send_to(peer_id, f);
    }
}

#[derive(Clone)]
struct MemoryRelay {
    room: Arc<Mutex<RoomState>>,
    pairing_ready: Arc<Condvar>,
}

struct MemoryLine {
    relay: MemoryRelay,
    peer_id: u64,
    callbacks: SocketEvents,
    closed: AtomicBool,
}

impl RelaySocket for MemoryLine {
    fn send(&self, text: String) -> Result<(), String> {
        if self.closed.load(Ordering::SeqCst) {
            return Err("closed".into());
        }
        // A WebSocket delivers accepted writes in order. Room actions only queue events;
        // no application callback runs inline or takes the room lock on this thread.
        let mut room = self.relay.room.lock().unwrap();
        let was_open = room.pairing.is_some();
        room.handle_message(self.peer_id, &text);
        if !was_open && room.pairing.is_some() {
            self.relay.pairing_ready.notify_all();
        }
        Ok(())
    }

    fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        self.callbacks.lock().unwrap().take();
        self.relay.room.lock().unwrap().handle_closed(self.peer_id);
    }

    fn set_callbacks(&self, callbacks: Arc<dyn RelaySocketCallbacks>) {
        let (tx, rx) = mpsc::channel();
        tx.send(SocketEvent::Open).unwrap();
        *self.callbacks.lock().unwrap() = Some(tx);
        std::thread::spawn(move || {
            // One reader per line, just like the WebSocket. Events cannot overtake each other.
            for event in rx {
                match event {
                    SocketEvent::Open => callbacks.on_open(),
                    SocketEvent::Message(text) => callbacks.on_message(text),
                    SocketEvent::Close => {
                        callbacks.on_close();
                        break;
                    }
                }
            }
        });
    }
}

impl MemoryRelay {
    fn new(push_fn: Option<Arc<dyn Fn(&str, &str) -> u16 + Send + Sync>>) -> Self {
        Self {
            room: Arc::new(Mutex::new(RoomState::new(push_fn))),
            pairing_ready: Arc::new(Condvar::new()),
        }
    }

    fn with_github(forget: Arc<dyn Fn(u64, &str) + Send + Sync>) -> Self {
        let mut state = RoomState::new(None);
        state.github_forget = Some(forget);
        Self {
            room: Arc::new(Mutex::new(state)),
            pairing_ready: Arc::new(Condvar::new()),
        }
    }

    fn github_linked(&self, room: &str, link: &str, user: u64, login: &str) -> (u16, Value) {
        let mut st = self.room.lock().unwrap();
        if st.github_forget.is_none() {
            return (404, json!({ "error": "room" }));
        }
        let Some((lhash, until, key, name)) = st.github_link.clone() else {
            return (410, json!({ "error": "link-gone" }));
        };
        if until <= now_ms() || !same_text(&lhash, &sha256_b64url(link)) {
            return (410, json!({ "error": "link-gone" }));
        }
        st.github_link = None;
        st.github_tickets.clear();
        st.github_account = Some((user, login.to_owned(), key.clone(), name.clone(), room.to_owned()));
        if let Some(pc_id) = st.pc_peer_id(None) {
            st.send_to(
                pc_id,
                json!({ "t": "github", "account": { "user": user, "login": login } }),
            );
        }
        (200, json!({ "key": key, "name": name }))
    }

    fn github_ticket(&self, user: u64) -> (u16, Value) {
        let mut st = self.room.lock().unwrap();
        let Some((acc_user, _, key, name, _)) = st.github_account.clone() else {
            return (404, json!({ "error": "room" }));
        };
        if acc_user != user || st.github_forget.is_none() {
            return (404, json!({ "error": "room" }));
        }
        let ticket = random_text(32);
        st.github_tickets
            .push((sha256_b64url(&ticket), now_ms() + 120_000));
        (200, json!({ "ticket": ticket, "key": key, "name": name }))
    }

    fn connect_line(&self) -> Arc<MemoryLine> {
        let callbacks = Arc::new(Mutex::new(None));
        let peer_id = {
            let mut st = self.room.lock().unwrap();
            let id = st.next_peer;
            st.next_peer += 1;
            st.peers.insert(
                id,
                RelayPeer {
                    role: PeerRole::New,
                    callbacks: Arc::clone(&callbacks),
                },
            );
            id
        };
        Arc::new(MemoryLine {
            relay: self.clone(),
            peer_id,
            callbacks,
            closed: AtomicBool::new(false),
        })
    }

    fn connector(&self) -> crate::phone_anywhere::RelayConnector {
        let relay = self.clone();
        Arc::new(move |_url: &str| Ok(relay.connect_line() as Arc<dyn RelaySocket>))
    }

    /// An app's request, passed to the PC as room.ts passes it.
    fn mcp_ask(&self, frame: Value) {
        let st = self.room.lock().unwrap();
        if let Some(pc) = st.pc_peer_id(None) {
            st.send_to(pc, frame);
        }
    }

    fn drop_all(&self) {
        let peers: Vec<(u64, RelayPeer)> = {
            let mut st = self.room.lock().unwrap();
            st.peers.drain().collect()
        };
        for (_, p) in peers {
            p.deliver_close();
        }
    }

    fn wait_for_pairing_offer(&self) {
        let (room, _) = self.pairing_ready.wait_timeout_while(
            self.room.lock().unwrap(),
            Duration::from_secs(3),
            |room| room.pairing.is_none(),
        ).unwrap();
        assert!(room.pairing.is_some(), "PC did not open pairing at the relay");
    }

    fn pc_auths(&self) -> usize {
        self.room.lock().unwrap().pc_auths
    }

    fn stored_count(&self) -> usize {
        self.room.lock().unwrap().stored_count()
    }

    fn stored_notes_debug(&self) -> String {
        format!("{:?}", self.room.lock().unwrap().notes)
    }

    fn hook_post(&self, secret: &str, body: &str, content_type: &str) -> u16 {
        let hash = sha256_b64url(secret);
        let mut st = self.room.lock().unwrap();
        let Some(hook_id) = st
            .hooks
            .iter()
            .find(|(_, h)| same_text(&h.hash, &hash))
            .map(|(k, _)| k.clone())
        else {
            return 404;
        };
        let at = now_ms();
        let id = letter_id(at);
        st.letters.push(StoredLetter {
            id,
            at,
            from: "hook".to_owned(),
            hook: Some(hook_id.clone()),
            n: None,
            c: None,
            body: Some(body.to_owned()),
            content_type: Some(content_type.to_owned()),
        });
        if let Some(pc_id) = st.pc_peer_id(None) {
            st.send_to(pc_id, json!({ "t": "hook-letter", "hook": hook_id }));
        }
        202
    }

    fn away_get(&self, token: &str) -> (u16, Value) {
        let hash = sha256_b64url(token);
        let st = self.room.lock().unwrap();
        let Some(ah) = &st.away_hash else {
            return (403, json!({ "error": "away-off" }));
        };
        if !same_text(ah, &hash) {
            return (401, json!({ "error": "auth" }));
        }
        let pc = st.pc_peer_id(None).is_some();
        (200, json!({ "pc": pc }))
    }

    fn away_post(&self, token: &str, n: &str, c: &str, alert: Option<&str>) -> (u16, Value) {
        let hash = sha256_b64url(token);
        let mut st = self.room.lock().unwrap();
        let Some(ah) = &st.away_hash else {
            return (403, json!({ "error": "away-off" }));
        };
        if !same_text(ah, &hash) {
            return (401, json!({ "error": "auth" }));
        }
        let pc = st.pc_peer_id(None).is_some();
        let mut rung = 0usize;
        if let Some(kind) = alert
            && !pc
            && let Some(push_fn) = st.push_fn.clone()
        {
            let open_devs: Vec<String> = st
                .peers
                .values()
                .filter_map(|p| match &p.role {
                    PeerRole::Device(d) => Some(d.clone()),
                    _ => None,
                })
                .collect();
            for al in &st.away_alerts {
                if open_devs.contains(&al.device) || !st.devices.contains_key(&al.device) {
                    continue;
                }
                let body = if kind == "found" { &al.found } else { &al.brief };
                let status = push_fn(&al.endpoint, body);
                if (200..300).contains(&status) {
                    rung += 1;
                }
            }
        }
        let at = now_ms();
        let id = letter_id(at);
        let letter_json = json!({ "id": id, "at": at, "from": "away", "n": n, "c": c });
        st.letters.push(StoredLetter {
            id: id.clone(),
            at,
            from: "away".to_owned(),
            hook: None,
            n: Some(n.to_owned()),
            c: Some(c.to_owned()),
            body: None,
            content_type: None,
        });
        let recipients: Vec<u64> = st
            .peers
            .iter()
            .filter(|(_, p)| matches!(p.role, PeerRole::Pc | PeerRole::Device(_)))
            .map(|(&pid, _)| pid)
            .collect();
        for pid in recipients {
            st.send_to(pid, json!({ "t": "letter", "item": letter_json }));
        }
        (200, json!({ "id": id, "rung": rung }))
    }
}

// ---- Test phone client helpers --------------------------------------------------------------------------------------

struct ClientListener {
    open_tx: Mutex<Option<mpsc::Sender<()>>>,
    msg_tx: mpsc::Sender<Value>,
}

impl RelaySocketCallbacks for ClientListener {
    fn on_open(&self) {
        if let Some(tx) = self.open_tx.lock().unwrap().take() {
            let _ = tx.send(());
        }
    }

    fn on_message(&self, text: String) {
        if let Ok(val) = serde_json::from_str::<Value>(&text) {
            let _ = self.msg_tx.send(val);
        }
    }

    fn on_close(&self) {}
}

struct FrameReader {
    rx: mpsc::Receiver<Value>,
    buf: Vec<Value>,
}

impl FrameReader {
    fn next_matching(&mut self, timeout_ms: u64, pred: impl Fn(&Value) -> bool) -> Option<Value> {
        if let Some(pos) = self.buf.iter().position(&pred) {
            return Some(self.buf.remove(pos));
        }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        while Instant::now() < deadline {
            let rem = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(rem) {
                Ok(v) => {
                    if pred(&v) {
                        return Some(v);
                    }
                    self.buf.push(v);
                }
                Err(_) => return None,
            }
        }
        None
    }

    fn drain_available(&mut self) {
        while let Ok(v) = self.rx.try_recv() {
            self.buf.push(v);
        }
    }
}

struct PairedPhone {
    room: String,
    device: String,
    token: String,
    keys: LinkKeys,
}

fn pair_phone(relay: &MemoryRelay, url: &str, bad_proof: Option<&str>) -> Result<PairedPhone, String> {
    let frag = url.split("#p=").nth(1).ok_or("no #p=")?;
    let parts: Vec<&str> = frag.split('.').collect();
    let (room, pc_key, secret) = (parts[0], parts[1], parts[2]);
    let dev_keys = new_pc_keys();
    let device = device_id_of(&dev_keys.public_key);
    let keys = link_keys(&dev_keys.private_key, pc_key, room, LinkSide::Device)?;

    let line = relay.connect_line();
    let (open_tx, open_rx) = mpsc::channel();
    let (msg_tx, msg_rx) = mpsc::channel();
    line.set_callbacks(Arc::new(ClientListener {
        open_tx: Mutex::new(Some(open_tx)),
        msg_tx,
    }));
    open_rx.recv_timeout(Duration::from_secs(2)).map_err(|_| "no open")?;
    let mut reader = FrameReader { rx: msg_rx, buf: Vec::new() };

    line.send(json!({ "t": "auth", "as": "pairing", "token": pairing_token(secret) }).to_string())?;
    let ok = reader.next_matching(2_000, |_| true).ok_or("no auth reply")?;
    if ok.get("t").and_then(Value::as_str) != Some("ok") {
        let code = ok.get("code").and_then(Value::as_str).unwrap_or("unknown");
        line.close();
        return Err(format!("refused: {code}"));
    }
    let proof = bad_proof
        .map(str::to_owned)
        .unwrap_or_else(|| pairing_proof(secret));
    let hello = seal_json(
        &keys.seal,
        &json!({ "v": 1, "kind": "pair", "proof": proof, "name": "iPhone" }),
        &aad_of(room, &device, Direction::DeviceToPc),
    )?;
    line.send(
        json!({ "t": "send", "to": "pc", "n": hello.n, "c": hello.c, "k": dev_keys.public_key })
            .to_string(),
    )?;
    // A phone with a wrong proof is never answered, so that wait is short; a real one is waited for on a busy machine.
    let wait = if bad_proof.is_some() { 600 } else { 3_000 };
    let answer = reader.next_matching(wait, |f| f.get("t").and_then(Value::as_str) == Some("msg"));
    line.close();
    let answer = answer.ok_or("nothing came")?;
    let said = open_json(
        &keys.open,
        answer["n"].as_str().unwrap(),
        answer["c"].as_str().unwrap(),
        &aad_of(room, &device, Direction::PcToDevice),
    )?;
    Ok(PairedPhone {
        room: room.to_owned(),
        device,
        token: said["token"].as_str().unwrap().to_owned(),
        keys,
    })
}

struct PhoneSession {
    phone: PairedPhone,
    line: Arc<MemoryLine>,
    reader: FrameReader,
    ok: Value,
    seq: u64,
}

impl PhoneSession {
    fn open(relay: &MemoryRelay, phone: &PairedPhone, first_seq: u64) -> Self {
        let line = relay.connect_line();
        let (open_tx, open_rx) = mpsc::channel();
        let (msg_tx, msg_rx) = mpsc::channel();
        line.set_callbacks(Arc::new(ClientListener {
            open_tx: Mutex::new(Some(open_tx)),
            msg_tx,
        }));
        open_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut reader = FrameReader { rx: msg_rx, buf: Vec::new() };
        line.send(
            json!({ "t": "auth", "as": "device", "device": phone.device, "token": phone.token })
                .to_string(),
        )
        .unwrap();
        let ok = reader.next_matching(2_000, |_| true).unwrap();
        Self {
            phone: PairedPhone {
                room: phone.room.clone(),
                device: phone.device.clone(),
                token: phone.token.clone(),
                keys: phone.keys,
            },
            line,
            reader,
            ok,
            seq: first_seq,
        }
    }

    fn ask(&mut self, path: &str, body: Option<Value>) -> (Value, String) {
        self.seq += 1;
        let id = format!("q{}", self.seq);
        let mut req = json!({ "v": 1, "kind": "req", "id": id, "seq": self.seq, "t": now_ms(), "path": path });
        if let Some(b) = body {
            req["body"] = b;
        }
        let boxed = seal_json(
            &self.phone.keys.seal,
            &req,
            &aad_of(&self.phone.room, &self.phone.device, Direction::DeviceToPc),
        )
        .unwrap();
        let frame = json!({ "t": "send", "to": "pc", "n": boxed.n, "c": boxed.c }).to_string();
        self.line.send(frame.clone()).unwrap();
        let ans = self
            .reader
            .next_matching(3_000, |f| f.get("t").and_then(Value::as_str) == Some("msg"))
            .unwrap_or_else(|| panic!("expected msg reply for {path} ({id}); auth {:?}, unmatched kinds {:?}",
                self.ok["t"], self.reader.buf.iter().map(|frame| &frame["t"]).collect::<Vec<_>>()));
        let said = open_json(
            &self.phone.keys.open,
            ans["n"].as_str().unwrap(),
            ans["c"].as_str().unwrap(),
            &aad_of(&self.phone.room, &self.phone.device, Direction::PcToDevice),
        )
        .unwrap();
        assert_eq!(said["id"].as_str(), Some(id.as_str()));
        (said, frame)
    }

    fn send_note(&mut self, note: Value, custom_keys: Option<LinkKeys>, ask_id: &str) -> String {
        let keys = custom_keys.unwrap_or(self.phone.keys);
        let mut payload = note;
        payload["v"] = json!(1);
        payload["kind"] = json!("note");
        let boxed = seal_json(
            &keys.seal,
            &payload,
            &aad_of(&self.phone.room, &self.phone.device, Direction::DeviceToPc),
        )
        .unwrap();
        self.line
            .send(json!({ "t": "note", "n": boxed.n, "c": boxed.c, "id": ask_id }).to_string())
            .unwrap();
        let kept = self
            .reader
            .next_matching(3_000, |f| {
                f.get("id").and_then(Value::as_str) == Some(ask_id)
                    && matches!(f.get("t").and_then(Value::as_str), Some("noted" | "err"))
            })
            .unwrap();
        assert_eq!(kept["t"], "noted");
        kept["note"].as_str().unwrap().to_owned()
    }

    fn my_notes(&mut self, ask_id: &str) -> Vec<Value> {
        self.line
            .send(json!({ "t": "notes", "id": ask_id }).to_string())
            .unwrap();
        let resp = self
            .reader
            .next_matching(3_000, |f| {
                f.get("id").and_then(Value::as_str) == Some(ask_id)
                    && f.get("t").and_then(Value::as_str) == Some("my-notes")
            })
            .unwrap();
        resp["items"].as_array().cloned().unwrap_or_default()
    }
}

// ---- Fake PhoneCalls ------------------------------------------------------------------------------------------------

struct FakeCalls {
    decided: Mutex<Vec<(String, bool)>>,
    sent: Mutex<Vec<(String, String)>>,
}

impl FakeCalls {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            decided: Mutex::new(Vec::new()),
            sent: Mutex::new(Vec::new()),
        })
    }
}

impl PhoneCalls for FakeCalls {
    fn state(&self) -> PhoneState {
        PhoneState {
            waiting: vec![PhoneWaiting {
                approval_id: "ap1".to_owned(),
                mission_id: "m1".to_owned(),
                summary: "Run npm test".to_owned(),
                requested_at: "2026-10-23T00:00:00.000Z".to_owned(),
                name: None,
                exact: None,
                plain: None,
                answer_on_computer: false,
            }],
            conversations: Vec::new(),
            scout: None,
        }
    }

    fn turns(&self, mission_id: &str) -> Option<Vec<PhoneTurn>> {
        if mission_id == "m1" {
            Some(Vec::new())
        } else {
            None
        }
    }

    fn answer_card(&self, approval_id: &str, approve: bool) -> bool {
        self.decided
            .lock()
            .unwrap()
            .push((approval_id.to_owned(), approve));
        true
    }

    fn send(&self, mission_id: &str, text: &str) -> PhoneSent {
        self.sent
            .lock()
            .unwrap()
            .push((mission_id.to_owned(), text.to_owned()));
        PhoneSent::Ok
    }
}

fn make_pc(
    relay: &MemoryRelay,
    dir: PathBuf,
    calls: Arc<dyn PhoneCalls>,
    away: Option<Arc<dyn AwayCallbacks>>,
    hooks: Option<Arc<dyn HooksCallbacks>>,
    desk: Option<Arc<dyn DeskCallbacks>>,
    notes: Option<Arc<dyn NotesCallbacks>>,
) -> PhoneAnywhere {
    PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir,
        calls,
        relay: Arc::new(|| "https://relay.test".to_owned()),
        refusal: None,
        changed: None,
        connect: relay.connector(),
        now: None,
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: Some(Arc::new(|_| 20)),
        away,
        hooks,
        desk,
        notes,
        github_user: None,
        computer_name: None,
        mcp: None,
    })
}

// ---- Tests (15 cases from apps/desktop/src/main/a-phone-pairs-and-asks-through-the-relay.test.ts) -------------------

/// index.ts's `mcp: { answer, sync }`, recorded: each app's request, and each time the relay is told again.
#[derive(Default)]
struct Apps {
    asked: Mutex<Vec<crate::remote_mcp::RemoteMcpAsk>>,
    synced: AtomicUsize,
}
impl McpCallbacks for Apps {
    fn answer(&self, asked: crate::remote_mcp::RemoteMcpAsk) -> crate::remote_mcp::RemoteMcpReply {
        self.asked.lock().unwrap().push(asked);
        crate::remote_mcp::RemoteMcpReply { status: 200, body: "{\"jsonrpc\":\"2.0\"}".to_owned() }
    }
    fn sync(&self) {
        self.synced.fetch_add(1, Ordering::SeqCst);
    }
}

/// An app's sign-in that is already being answered when From anywhere closes: `deny_connections` lets it go on, and it
/// must then find that connections are no longer accepted, so it is refused, and that refusal reaches the relay before
/// the line closes. Without the switch turned off, it would be let in after the cards were settled.
struct SignInHeldOpen {
    entered: Mutex<Option<mpsc::Sender<()>>>,
    release: Mutex<Option<mpsc::Receiver<()>>>,
    let_go: Mutex<Option<mpsc::Sender<()>>>,
}
impl McpCallbacks for SignInHeldOpen {
    fn answer(&self, _: crate::remote_mcp::RemoteMcpAsk) -> crate::remote_mcp::RemoteMcpReply {
        crate::remote_mcp::RemoteMcpReply { status: 500, body: "{}".to_owned() }
    }
    fn answer_connection(&self, _: crate::remote_mcp::RemoteMcpAsk, accepting: &dyn Fn() -> bool) -> crate::remote_mcp::RemoteMcpReply {
        if let Some(entered) = self.entered.lock().unwrap().take() {
            let _ = entered.send(());
        }
        let release = self.release.lock().unwrap().take().expect("one sign-in");
        // A broken teardown never lets it go: give up rather than hang the test.
        let _ = release.recv_timeout(Duration::from_secs(3));
        let status = if accepting() { 200 } else { 403 };
        crate::remote_mcp::RemoteMcpReply { status, body: "{}".to_owned() }
    }
    fn deny_connections(&self) {
        if let Some(let_go) = self.let_go.lock().unwrap().take() {
            let _ = let_go.send(());
        }
    }
    fn sync(&self) {}
}

fn a_sign_in_being_answered_while_leaving_is_refused(turn_off: bool) {
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-mcp-leaving");
    let (entered_tx, entered) = mpsc::channel();
    let (let_go, release) = mpsc::channel();
    let apps = Arc::new(SignInHeldOpen {
        entered: Mutex::new(Some(entered_tx)),
        release: Mutex::new(Some(release)),
        let_go: Mutex::new(Some(let_go)),
    });
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: FakeCalls::new(),
        relay: Arc::new(|| "https://relay.test".to_owned()),
        refusal: None,
        changed: None,
        connect: relay.connector(),
        now: None,
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: Some(Arc::new(|_| 20)),
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: None,
        computer_name: None,
        mcp: Some(apps),
    });
    pc.set_enabled(true);
    until(3_000, || pc.connected());
    relay.mcp_ask(json!({ "t": "mcp-ask", "ask": "Ask_hold-16-char", "kind": "connect", "body": "{}" }));
    entered.recv_timeout(Duration::from_secs(3)).expect("the sign-in is being answered");
    if turn_off {
        pc.set_enabled(false);
    } else {
        pc.dispose();
    }
    until(3_000, || relay.room.lock().unwrap().mcp_answers.len() == 1);
    assert_eq!(
        relay.room.lock().unwrap().mcp_answers[0],
        json!({ "t": "mcp-answer", "ask": "Ask_hold-16-char", "status": 403, "body": "{}" })
    );
}

#[test]
fn a_sign_in_being_answered_when_the_window_closes_is_refused() {
    a_sign_in_being_answered_while_leaving_is_refused(false);
}

#[test]
fn a_sign_in_being_answered_when_anywhere_is_turned_off_is_refused() {
    a_sign_in_being_answered_while_leaving_is_refused(true);
}

#[test]
fn answers_an_apps_request_the_relay_passed_on_and_tells_the_relay_again_whether_it_may_take_apps_each_time_it_connects() {
    use crate::remote_mcp::AskKind;
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-mcp-line");
    let apps = Arc::new(Apps::default());
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: FakeCalls::new(),
        relay: Arc::new(|| "https://relay.test".to_owned()),
        refusal: None,
        changed: None,
        connect: relay.connector(),
        now: None,
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: Some(Arc::new(|_| 20)),
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: None,
        computer_name: None,
        mcp: Some(apps.clone()),
    });
    pc.set_enabled(true);
    until(3_000, || pc.connected() && apps.synced.load(Ordering::SeqCst) == 1);
    // phone-anywhere.ts `mcpAddress`: `${saved.relay}/v1/room/${saved.room}/mcp`; `mcpOpen`: 'mcp-open' or 'mcp-close'.
    let (relay_url, room) = pc.room().unwrap();
    assert_eq!(pc.mcp_address(), Some(format!("{relay_url}/v1/room/{room}/mcp")));
    assert!(pc.mcp_open(true));
    assert!(pc.mcp_open(false));
    assert_eq!(relay.room.lock().unwrap().mcp_told, ["mcp-open", "mcp-close"]);

    // An ask of 16 letters, of a kind the relay passes, with a string body and a string auth or none, is answered.
    relay.mcp_ask(json!({ "t": "mcp-ask", "ask": "Ask_one-16-chars", "kind": "call", "body": "{\"id\":1}", "auth": "a key" }));
    until(3_000, || relay.room.lock().unwrap().mcp_answers.len() == 1);
    assert_eq!(
        relay.room.lock().unwrap().mcp_answers[0],
        json!({ "t": "mcp-answer", "ask": "Ask_one-16-chars", "status": 200, "body": "{\"jsonrpc\":\"2.0\"}" })
    );
    for odd in [
        json!({ "t": "mcp-ask", "ask": "too-short", "kind": "call", "body": "{}" }),
        json!({ "t": "mcp-ask", "ask": "Ask_odd-16-chars", "kind": "list", "body": "{}" }),
        json!({ "t": "mcp-ask", "ask": "Ask_odd-16-chars", "kind": "call", "body": 7 }),
        json!({ "t": "mcp-ask", "ask": "Ask_odd-16-chars", "kind": "call", "body": "{}", "auth": 7 }),
    ] {
        relay.mcp_ask(odd);
    }
    relay.mcp_ask(json!({ "t": "mcp-ask", "ask": "Ask_two-16-chars", "kind": "connect", "body": "{}" }));
    until(3_000, || relay.room.lock().unwrap().mcp_answers.len() == 2);
    std::thread::sleep(Duration::from_millis(100));
    let asked = apps.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 2);
    assert_eq!((asked[0].kind.clone(), asked[0].auth.as_deref(), asked[0].body.as_str()), (AskKind::Call, Some("a key"), "{\"id\":1}"));
    assert_eq!((asked[1].ask.as_str(), asked[1].kind.clone(), asked[1].auth.as_deref()), ("Ask_two-16-chars", AskKind::Connect, None));

    // Connected again, the relay is told again.
    relay.drop_all();
    until(3_000, || pc.connected() && apps.synced.load(Ordering::SeqCst) == 2);

    // Off, there is no address: nothing can be turned on, and off is already so.
    pc.set_enabled(false);
    assert_eq!(pc.mcp_address(), None);
    assert!(!pc.mcp_open(true));
    assert!(pc.mcp_open(false));
    pc.dispose();
}

/// A box that keeps a key by turning it round: never the keychain.
struct TurnedRound;
impl crate::own_models::SecretBox for TurnedRound {
    fn available(&self) -> bool {
        true
    }
    fn seal(&self, text: &str) -> Result<String, String> {
        Ok(text.chars().rev().collect())
    }
    fn open(&self, sealed: &str) -> Result<String, String> {
        Ok(sealed.chars().rev().collect())
    }
}

/// index.ts's `hooks: { refresh: syncHooks }`: a refresh syncs the routine links, never on the line's own thread.
#[derive(Default)]
struct SyncHooks {
    hooks: std::sync::OnceLock<Arc<crate::routine_hooks::RoutineHooks>>,
    refreshed: AtomicUsize,
}
impl HooksCallbacks for SyncHooks {
    fn refresh(&self) {
        self.refreshed.fetch_add(1, Ordering::SeqCst);
        if let Some(hooks) = self.hooks.get().cloned() {
            std::thread::spawn(move || {
                let _ = hooks.sync();
            });
        }
    }
}

#[test]
fn a_routines_link_is_made_called_and_collected_through_the_phones_own_line_and_a_reconnect_refreshes_the_links() {
    use crate::routine_hooks::{HookRelay, Options as HookOptions, RoutineHooks};
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-hook-line");
    let refresh = Arc::new(SyncHooks::default());
    let pc = make_pc(&relay, dir.path().clone(), FakeCalls::new(), None, Some(refresh.clone()), None, None);
    pc.set_enabled(true);
    until(3_000, || pc.connected());
    // index.ts: `hookRelay = phoneAnywhere`.
    let line: Arc<dyn HookRelay> = Arc::new(pc.clone());
    let hooks = Arc::new(RoutineHooks::new(HookOptions {
        file: dir.path().join(crate::routine_hooks::ROUTINE_HOOKS_FILE),
        secrets: Arc::new(TurnedRound),
        relay: Box::new(move || Some(line.clone())),
        routines: Box::new(|| Ok(vec![json!({ "routineId": "rt_a", "schedule": { "kind": "hook" } })])),
        lost: Box::new(|_, _, _| Ok(())),
        tick: Box::new(|| {}),
        protect_file: None,
        now: Box::new(now_ms),
        random_token: None,
    }));
    assert!(refresh.hooks.set(hooks.clone()).is_ok());
    let made = hooks.state("rt_a", true).unwrap();
    let (relay_url, room) = pc.room().unwrap();
    // routine-hooks.ts: `${room.relay}/v1/room/${room.room}/hook/${secret}`.
    let secret = made
        .url
        .as_deref()
        .and_then(|url| url.strip_prefix(&format!("{relay_url}/v1/room/{room}/hook/")))
        .map(str::to_owned);
    assert!(secret.is_some(), "the link is this room's on the relay");
    let secret = secret.unwrap();
    // The relay's hook-letter notice refreshes the links, which collects the call for the routine.
    assert_eq!(relay.hook_post(&secret, "{\"event\":\"push\"}", "application/json"), 202);
    until(3_000, || hooks.ready("rt_a").ok().flatten().is_some());
    let batch = hooks.ready("rt_a").unwrap().unwrap();
    assert_eq!((batch.count, batch.body.as_str(), batch.content_type.as_str()), (1, "{\"event\":\"push\"}", "application/json"));
    // Each time this computer connects again, the links are refreshed (the line's `ok`).
    let before = refresh.refreshed.load(Ordering::SeqCst);
    relay.drop_all();
    until(3_000, || refresh.refreshed.load(Ordering::SeqCst) > before && pc.connected());
    pc.dispose();
}

#[test]
// case: registers a hook by hash, hears its live notice, collects offline calls and retires the old password
fn registers_a_hook_by_hash_hears_its_live_notice_collects_offline_calls_and_retires_the_old_password()
{
    struct CountHooks(AtomicUsize);
    impl HooksCallbacks for CountHooks {
        fn refresh(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-hook-relay");
    let nudges = Arc::new(CountHooks(AtomicUsize::new(0)));
    let pc = make_pc(
        &relay,
        dir.path().clone(),
        FakeCalls::new(),
        None,
        Some(nudges.clone()),
        None,
        None,
    );
    pc.set_enabled(true);
    until(3_000, || pc.connected());
    let token = random_text(32);
    let hash = sha256_b64url(&token);
    assert!(pc.hook_open("rt_a", &hash));
    let before = nudges.0.load(Ordering::SeqCst);
    assert_eq!(relay.hook_post(&token, "online", "text/plain"), 202);
    until(3_000, || nudges.0.load(Ordering::SeqCst) > before);
    let page = pc.hook_letters("rt_a").unwrap();
    assert_eq!(page.lost, 0);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].hook, "rt_a");
    assert_eq!(page.items[0].body, "online");
    assert_eq!(page.items[0].content_type, "text/plain");
    let ids: Vec<String> = page.items.iter().map(|i| i.id.clone()).collect();
    assert!(pc.hook_collected("rt_a", &ids));
    assert!(pc.hook_letters("rt_a").unwrap().items.is_empty());
    pc.dispose();

    assert_eq!(relay.hook_post(&token, "offline", "application/json"), 202);
    let back = make_pc(&relay, dir.path().clone(), FakeCalls::new(), None, None, None, None);
    back.load();
    until(3_000, || back.connected());
    let offline = back.hook_letters("rt_a").unwrap();
    assert_eq!(offline.items[0].body, "offline");
    assert_eq!(offline.items[0].content_type, "application/json");
    assert!(back.hook_open("rt_a", &sha256_b64url(&random_text(32))));
    assert_eq!(relay.hook_post(&token, "old", "text/plain"), 404);
    assert!(back.hook_close("rt_a"));
    back.dispose();
}

#[test]
// case: pairs a phone by its code, then answers what the page asks and does what it may
fn pairs_a_phone_by_its_code_then_answers_what_the_page_asks_and_does_what_it_may() {
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-anywhere");
    let calls = FakeCalls::new();
    let pc = make_pc(&relay, dir.path().clone(), calls.clone(), None, None, None, None);
    let on = pc.set_enabled(true);
    assert!(on.enabled);
    let url = on.code.as_ref().unwrap().url.clone();
    assert!(url.starts_with("https://relay.test/#p="));
    let parts: Vec<&str> = url.split("#p=").nth(1).unwrap().split('.').collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0].len(), 22);
    assert_eq!(parts[1].len(), 43);
    assert_eq!(parts[2].len(), 22);
    until(3_000, || pc.settings().connected);

    let phone = pair_phone(&relay, &url, None).unwrap();
    until(3_000, || pc.settings().devices.len() == 1);
    let shown = pc.settings();
    assert_eq!(shown.devices[0].id, phone.device);
    assert_eq!(shown.devices[0].name, "iPhone");
    assert!(shown.code.is_none());

    let mut device = PhoneSession::open(&relay, &phone, 0);
    assert_eq!(device.ok, json!({ "t": "ok", "as": "device", "pc": true }));
    let (state_res, _) = device.ask("/api/state", None);
    assert_eq!(state_res["status"], 200);
    assert_eq!(state_res["data"]["waiting"][0]["approvalId"], "ap1");
    assert_eq!(device.ask("/api/turns?id=gone", None).0["status"], 404);
    let (decided, _) = device.ask("/api/decide", Some(json!({ "approvalId": "ap1", "approve": true })));
    assert_eq!(decided["status"], 200);
    assert_eq!(decided["data"]["ok"], true);
    assert_eq!(*calls.decided.lock().unwrap(), vec![("ap1".to_owned(), true)]);
    assert_eq!(
        device.ask("/api/send", Some(json!({ "missionId": "m1", "text": "   " }))).0["status"],
        400
    );
    let (sent, _) = device.ask("/api/send", Some(json!({ "missionId": "m1", "text": "Carry on" })));
    assert_eq!(sent["status"], 200);
    assert_eq!(sent["data"]["ok"], true);
    assert_eq!(*calls.sent.lock().unwrap(), vec![("m1".to_owned(), "Carry on".to_owned())]);
    assert_eq!(device.ask("/api/anything-else", None).0["status"], 404);
    pc.dispose();
}

#[test]
// case: sends an alert, sealed for that phone's browser alone, only to a phone that turned alerts on and is not open
fn sends_an_alert_sealed_for_that_phones_browser_alone_only_to_a_phone_that_turned_alerts_on_and_is_not_open()
{
    let posted: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let answer = Arc::new(AtomicUsize::new(201));
    let posted_cb = posted.clone();
    let answer_cb = answer.clone();
    let relay = MemoryRelay::new(Some(Arc::new(move |ep: &str, body: &str| {
        posted_cb.lock().unwrap().push((ep.to_owned(), body.to_owned()));
        answer_cb.load(Ordering::SeqCst) as u16
    })));
    let dir = TempDir::new("locust-alert");
    let pc = make_pc(&relay, dir.path().clone(), FakeCalls::new(), None, None, None, None);
    let on = pc.set_enabled(true);
    until(3_000, || pc.settings().connected);
    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    let mut device = PhoneSession::open(&relay, &phone, 0);

    let receiver = p256_generate_keypair();
    let auth = random_bytes(16);
    let endpoint = "https://fcm.googleapis.com/fcm/send/phone-1";
    let (sub, _) = device.ask(
        "/api/alerts",
        Some(json!({
            "endpoint": endpoint,
            "p256dh": to_base64url(&receiver.public_key),
            "auth": to_base64url(&auth),
        })),
    );
    assert_eq!(sub["status"], 200);
    assert_eq!(sub["data"]["ok"], true);
    until(3_000, || pc.settings().devices.first().is_some_and(|d| d.alerts));

    let alert = PhoneAlert {
        kind: AlertKind::Approval,
        title: "Mira needs your approval".to_owned(),
        body: "The turn is paused until you answer.".to_owned(),
        tag: "waiting".to_owned(),
        approval_id: None,
        who: None,
    };
    // Open on the phone: nothing pushed.
    assert_eq!(pc.alert(&alert), 0);
    assert!(posted.lock().unwrap().is_empty());

    device.line.close();
    until(3_000, || !pc.settings().devices[0].online);
    assert_eq!(pc.alert(&alert), 1);
    let sent = posted.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, endpoint);
    let raw_body = from_base64url(&sent[0].1).unwrap();
    assert!(!String::from_utf8_lossy(&raw_body).contains("Mira"));
    let opened: Value = serde_json::from_str(&open_push(&raw_body, &receiver, &auth).unwrap()).unwrap();
    assert_eq!(
        opened,
        json!({ "title": "Mira needs your approval", "body": "The turn is paused until you answer.", "tag": "waiting" })
    );

    // 410 Gone clears the subscription so nothing more is pushed.
    answer.store(410, Ordering::SeqCst);
    let scout_alert = PhoneAlert {
        kind: AlertKind::Scout,
        title: "Scout".to_owned(),
        body: "The folder’s check fails.".to_owned(),
        tag: "scout:check".to_owned(),
        approval_id: None,
        who: None,
    };
    assert_eq!(pc.alert(&scout_alert), 0);
    until(3_000, || !pc.settings().devices[0].alerts);
    assert_eq!(pc.alert(&scout_alert), 0);
    assert_eq!(posted.lock().unwrap().len(), 2);
    pc.dispose();
}

#[test]
// case: does a copied request once, and never again
fn does_a_copied_request_once_and_never_again() {
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-replay");
    let calls = FakeCalls::new();
    let pc = make_pc(&relay, dir.path().clone(), calls.clone(), None, None, None, None);
    let on = pc.set_enabled(true);
    until(3_000, || pc.settings().connected);
    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    let mut device = PhoneSession::open(&relay, &phone, 0);
    let (_, frame) = device.ask("/api/send", Some(json!({ "missionId": "m1", "text": "Only once" })));
    device.line.send(frame.clone()).unwrap();
    device.line.send(frame).unwrap();
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(calls.sent.lock().unwrap().len(), 1);
    device.reader.drain_available();
    assert!(
        !device
            .reader
            .buf
            .iter()
            .any(|f| f.get("t").and_then(Value::as_str) == Some("msg"))
    );
    pc.dispose();
}

#[test]
// case: pairs one phone per code, and none that cannot prove it saw the code
fn pairs_one_phone_per_code_and_none_that_cannot_prove_it_saw_the_code() {
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-one-code");
    let pc = make_pc(&relay, dir.path().clone(), FakeCalls::new(), None, None, None, None);
    let on = pc.set_enabled(true);
    until(3_000, || pc.settings().connected);
    let url = on.code.unwrap().url;

    let bad = pair_phone(&relay, &url, Some(&random_text(32)));
    assert_eq!(bad.err().as_deref(), Some("nothing came"));
    assert!(pc.settings().devices.is_empty());

    pair_phone(&relay, &url, None).unwrap();
    until(3_000, || pc.settings().devices.len() == 1);
    // The computer takes no second phone from the moment it has the first; the relay hears the code is closed a moment
    // later, and until then a second phone is let in to the room and gets no answer. It is never paired.
    let started = std::time::Instant::now();
    let mut second_try = pair_phone(&relay, &url, None).err();
    while second_try.as_deref() == Some("nothing came") && started.elapsed().as_secs() < 30 {
        second_try = pair_phone(&relay, &url, None).err();
    }
    assert_eq!(second_try.as_deref(), Some("refused: pairing-closed"));
    assert_eq!(pc.settings().devices.len(), 1);

    // A new code opens at the relay a moment after it is made (a person takes seconds to scan it); under a loaded
    // machine the first try can land before that, so it is retried while the relay still says closed.
    let next = pc.new_code().code.unwrap().url;
    let started = std::time::Instant::now();
    let mut paired = pair_phone(&relay, &next, None);
    while paired.as_ref().err().map(String::as_str) == Some("refused: pairing-closed") && started.elapsed().as_millis() < 3_000 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        paired = pair_phone(&relay, &next, None);
    }
    paired.unwrap();
    until(3_000, || pc.settings().devices.len() == 2);
    pc.dispose();
}

#[test]
// case: closes a removed phone, and forgets every phone and the room when it is turned off
fn closes_a_removed_phone_and_forgets_every_phone_and_the_room_when_it_is_turned_off() {
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-remove");
    let pc = make_pc(&relay, dir.path().clone(), FakeCalls::new(), None, None, None, None);
    let on = pc.set_enabled(true);
    until(3_000, || pc.settings().connected);
    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    let mut device = PhoneSession::open(&relay, &phone, 0);

    pc.remove(&phone.device);
    let removed = device
        .reader
        .next_matching(3_000, |f| f.get("t").and_then(Value::as_str) == Some("removed"));
    assert_eq!(removed, Some(json!({ "t": "removed" })));
    assert!(pc.settings().devices.is_empty());

    assert!(dir.path().join(PHONE_ANYWHERE_FILE).exists());
    let off = pc.set_enabled(false);
    assert!(!off.enabled);
    assert!(!off.connected);
    assert!(off.devices.is_empty());
    until(3_000, || relay.stored_count() == 0);
    assert!(!dir.path().join(PHONE_ANYWHERE_FILE).exists());
    pc.dispose();
}

#[test]
fn answers_the_first_phone_request_while_the_pair_close_ack_is_held() {
    let relay = MemoryRelay::new(None);
    let (close_tx, close_rx) = mpsc::channel();
    relay.room.lock().unwrap().hold_pair_close_ack = Some(close_tx);
    let dir = TempDir::new("locust-pair-first-request");
    let calls = FakeCalls::new();
    let pc = make_pc(&relay, dir.path().clone(), calls.clone(), None, None, None, None);
    let on = pc.set_enabled(true);
    relay.wait_for_pairing_offer();
    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    // Hold the relay's acknowledgement. On the old ordering this held the PC
    // before its local key installation, even though the phone received its token.
    let (peer, id) = close_rx.recv_timeout(Duration::from_secs(3)).expect("PC did not close pairing");
    let mut device = PhoneSession::open(&relay, &phone, 0);
    assert_eq!(device.ok["t"], "ok");
    assert_eq!(
        device.ask("/api/send", Some(json!({ "missionId": "m1", "text": "First" }))).0["status"],
        200,
    );
    relay.room.lock().unwrap().send_done(peer, "pair-close", id);
    pc.dispose();
    assert_eq!(*calls.sent.lock().unwrap(), vec![("m1".to_owned(), "First".to_owned())]);
}

#[test]
// case: connects again after the line drops, and keeps its phones and their numbers across a restart
fn connects_again_after_the_line_drops_and_keeps_its_phones_and_their_numbers_across_a_restart() {
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-reconnect");
    let first = make_pc(&relay, dir.path().clone(), FakeCalls::new(), None, None, None, None);
    let on = first.set_enabled(true);
    // "Connected" reports PC auth. The fake phone needs the next protocol step:
    // the relay must have received the PC's pairing offer before a phone can use it.
    relay.wait_for_pairing_offer();
    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    let mut device = PhoneSession::open(&relay, &phone, 0);
    let (_, asked) = device.ask("/api/send", Some(json!({ "missionId": "m1", "text": "Before" })));

    let before = relay.pc_auths();
    relay.drop_all();
    until(3_000, || relay.pc_auths() > before && first.settings().connected);
    let mut again = PhoneSession::open(&relay, &phone, 1);
    assert_eq!(again.ask("/api/state", None).0["status"], 200);
    first.dispose();

    let calls2 = FakeCalls::new();
    let second = make_pc(&relay, dir.path().clone(), calls2.clone(), None, None, None, None);
    second.load();
    until(3_000, || second.settings().connected);
    assert_eq!(
        second.settings().devices.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
        vec![phone.device.as_str()]
    );
    let mut later = PhoneSession::open(&relay, &phone, 2);
    assert_eq!(
        later.ask("/api/send", Some(json!({ "missionId": "m1", "text": "After" }))).0["status"],
        200
    );
    // Replay of the pre-restart request is ignored.
    later.line.send(asked).unwrap();
    // The ordered socket dispatched the replay before this request. Requests themselves
    // run on tracked workers; disposing joins them before the negative assertion.
    assert_eq!(later.ask("/api/state", None).0["status"], 200);
    second.dispose();
    assert_eq!(
        *calls2.sent.lock().unwrap(),
        vec![("m1".to_owned(), "After".to_owned())]
    );
}

#[test]
// case: forgets a called link when the phone relay is turned off while it is disconnected
fn forgets_a_called_link_when_the_phone_relay_is_turned_off_while_it_is_disconnected() {
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-hook-off");
    let open = Arc::new(AtomicBool::new(true));
    let open_c = open.clone();
    let relay_c = relay.clone();
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: FakeCalls::new(),
        relay: Arc::new(|| "https://relay.test".to_owned()),
        refusal: None,
        changed: None,
        connect: Arc::new(move |_| {
            if !open_c.load(Ordering::SeqCst) {
                return Err("offline".into());
            }
            Ok(relay_c.connect_line() as Arc<dyn RelaySocket>)
        }),
        now: None,
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: Some(Arc::new(|_| 20)),
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: None,
        computer_name: None,
        mcp: None,
    });
    pc.set_enabled(true);
    until(3_000, || pc.connected());
    let token = random_text(32);
    assert!(pc.hook_open("rt_a", &sha256_b64url(&token)));
    assert_eq!(relay.hook_post(&token, "while on", "text/plain"), 202);
    open.store(false, Ordering::SeqCst);
    relay.drop_all();
    until(3_000, || !pc.connected());
    pc.set_enabled(false);
    open.store(true, Ordering::SeqCst);
    until(3_000, || relay.hook_post(&token, "after off", "text/plain") == 404);
    pc.dispose();
}

#[test]
// case: says it is turning off until the relay confirms, and finishes after a restart
fn says_it_is_turning_off_until_the_relay_confirms_and_finishes_after_a_restart() {
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-turning-off");
    let open = Arc::new(AtomicBool::new(true));
    let make = || {
        let open_c = open.clone();
        let relay_c = relay.clone();
        PhoneAnywhere::new(PhoneAnywhereOptions {
            directory: dir.path().clone(),
            calls: FakeCalls::new(),
            relay: Arc::new(|| "https://relay.test".to_owned()),
            refusal: None,
            changed: None,
            connect: Arc::new(move |_| {
                if !open_c.load(Ordering::SeqCst) {
                    return Err("offline".into());
                }
                Ok(relay_c.connect_line() as Arc<dyn RelaySocket>)
            }),
            now: None,
            protect_file: Some(Arc::new(|_| Ok(()))),
            retry_ms: Some(Arc::new(|_| 20)),
            away: None,
            hooks: None,
            desk: None,
            notes: None,
            github_user: None,
            computer_name: None,
            mcp: None,
        })
    };

    let first = make();
    first.set_enabled(true);
    until(3_000, || first.connected());
    let token = random_text(32);
    assert!(first.hook_open("rt_a", &sha256_b64url(&token)));
    open.store(false, Ordering::SeqCst);
    relay.drop_all();
    until(3_000, || !first.connected());

    let turning = first.set_enabled(false);
    assert!(!turning.enabled);
    assert_eq!(turning.message.as_deref(), Some("Turning off..."));
    assert!(turning.code.is_none());
    assert!(first.room().is_none());
    assert!(dir.path().join(PHONE_ANYWHERE_FILE).exists());
    let try_on = first.set_enabled(true);
    assert!(!try_on.enabled);
    assert_eq!(try_on.message.as_deref(), Some("Turning off..."));
    first.dispose();

    open.store(true, Ordering::SeqCst);
    let second = make();
    let loaded = second.load();
    assert!(!loaded.enabled);
    assert_eq!(loaded.message.as_deref(), Some("Turning off..."));
    until(3_000, || !dir.path().join(PHONE_ANYWHERE_FILE).exists());
    assert_eq!(relay.hook_post(&token, "after restart", "text/plain"), 404);
    let after = second.settings();
    assert!(!after.enabled);
    assert!(after.message.is_none());
    second.dispose();
}

#[test]
// case: gives a phone the away key, keeps its alerts at the relay to ring with the PC off, and hands the PC the letters
fn gives_a_phone_the_away_key_keeps_its_alerts_at_the_relay_to_ring_with_the_pc_off_and_hands_the_pc_the_letters()
{
    struct TestAway {
        key: String,
        on: AtomicBool,
        refreshed: AtomicUsize,
        heard: Mutex<Vec<RelayLetter>>,
    }
    impl AwayCallbacks for TestAway {
        fn for_phone(&self) -> Option<AwayForPhone> {
            if self.on.load(Ordering::SeqCst) {
                Some(AwayForPhone {
                    key: self.key.clone(),
                    repo: "acme/app".to_owned(),
                })
            } else {
                None
            }
        }
        fn refresh(&self) {
            self.refreshed.fetch_add(1, Ordering::SeqCst);
        }
        fn letter(&self, letter: RelayLetter) {
            self.heard.lock().unwrap().push(letter);
        }
    }

    let posted: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let posted_cb = posted.clone();
    let relay = MemoryRelay::new(Some(Arc::new(move |ep: &str, body: &str| {
        posted_cb.lock().unwrap().push((ep.to_owned(), body.to_owned()));
        201
    })));
    let dir = TempDir::new("locust-away");
    let away_key = random_text(32);
    let away = Arc::new(TestAway {
        key: away_key.clone(),
        on: AtomicBool::new(true),
        refreshed: AtomicUsize::new(0),
        heard: Mutex::new(Vec::new()),
    });
    let pc = make_pc(
        &relay,
        dir.path().clone(),
        FakeCalls::new(),
        Some(away.clone()),
        None,
        None,
        None,
    );
    let on = pc.set_enabled(true);
    until(3_000, || pc.settings().connected);
    // The line says it is connected (`tell`) and then refreshes the away key on the same thread: wait for that refresh
    // rather than racing it (it failed under load, 29 Nov gate), then count it.
    until(3_000, || away.refreshed.load(Ordering::SeqCst) >= 1);
    assert_eq!(away.refreshed.load(Ordering::SeqCst), 1);

    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    let mut device = PhoneSession::open(&relay, &phone, 0);
    let (res_on, _) = device.ask("/api/away", None);
    assert_eq!(res_on["status"], 200);
    assert_eq!(res_on["data"], json!({ "key": away_key, "repo": "acme/app" }));
    away.on.store(false, Ordering::SeqCst);
    let (res_off, _) = device.ask("/api/away", None);
    assert_eq!(res_off["status"], 200);
    assert_eq!(res_off["data"], json!({ "off": true }));

    let receiver = p256_generate_keypair();
    let auth = random_bytes(16);
    let endpoint = "https://fcm.googleapis.com/fcm/send/phone-1";
    device.ask(
        "/api/alerts",
        Some(json!({
            "endpoint": endpoint,
            "p256dh": to_base64url(&receiver.public_key),
            "auth": to_base64url(&auth),
        })),
    );
    assert_eq!(away.refreshed.load(Ordering::SeqCst), 2);

    let token = random_text(32);
    assert!(pc.away_open(&sha256_b64url(&token)));
    assert!(pc.keep_away_alerts());
    assert!(posted.lock().unwrap().is_empty());

    let n = random_text(12);
    let c = random_text(80);
    let (status, _) = relay.away_post(&token, &n, &c, None);
    assert_eq!(status, 200);
    until(3_000, || away.heard.lock().unwrap().len() == 1);
    assert_eq!(away.heard.lock().unwrap()[0].from, "away");
    assert_eq!(away.heard.lock().unwrap()[0].n, n);
    assert_eq!(away.heard.lock().unwrap()[0].c, c);

    pc.dispose();
    device.line.close();
    until(3_000, || relay.room.lock().unwrap().peers.is_empty() && relay.away_get(&token).1["pc"] == false);
    let (_, rung) = relay.away_post(&token, &n, &c, Some("found"));
    assert_eq!(rung["rung"], 1);
    let sent = posted.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, endpoint);
    let opened: Value = serde_json::from_str(
        &open_push(&from_base64url(&sent[0].1).unwrap(), &receiver, &auth).unwrap(),
    )
    .unwrap();
    assert_eq!(opened, away_found_alert_json());

    let back = make_pc(&relay, dir.path().clone(), FakeCalls::new(), None, None, None, None);
    back.load();
    until(3_000, || back.settings().connected);
    let page = back.letters(None).unwrap();
    assert_eq!(
        page.items.iter().map(|i| i.from.as_str()).collect::<Vec<_>>(),
        vec!["away", "away"]
    );
    assert!(back.post(&n, &c));
    let after = back.letters(Some(&page.items.last().unwrap().id)).unwrap();
    assert_eq!(
        after.items.iter().map(|i| i.from.as_str()).collect::<Vec<_>>(),
        vec!["pc"]
    );
    back.dispose();
}

#[test]
// case: takes a browser’s frames only once Full window is on, in order, once each, and in parts when long
fn takes_a_browsers_frames_only_once_full_window_is_on_in_order_once_each_and_in_parts_when_long() {
    struct RecordDesk(Mutex<Vec<(String, Vec<Value>)>>);
    impl DeskCallbacks for RecordDesk {
        fn frame(&self, device: &str, asks: Vec<Value>) {
            self.0.lock().unwrap().push((device.to_owned(), asks));
        }
        fn forget(&self, _device: &str) {}
    }

    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-desk");
    let desk = Arc::new(RecordDesk(Mutex::new(Vec::new())));
    let pc = make_pc(
        &relay,
        dir.path().clone(),
        FakeCalls::new(),
        None,
        None,
        Some(desk.clone()),
        None,
    );
    let on = pc.set_enabled(true);
    until(3_000, || pc.settings().connected);
    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    let mut device = PhoneSession::open(&relay, &phone, 0);
    let session = random_text(9);

    let device_line = Arc::clone(&device.line);
    let send_frame = |q: u64, items: Value| {
        let boxed = seal_json(
            &phone.keys.seal,
            &json!({ "v": 1, "kind": "desk", "s": session, "q": q, "t": now_ms(), "items": items }),
            &aad_of(&phone.room, &phone.device, Direction::DeviceToPc),
        )
        .unwrap();
        device_line
            .send(json!({ "t": "send", "to": "pc", "n": boxed.n, "c": boxed.c }).to_string())
            .unwrap();
    };
    let read_desk = |dev: &mut PhoneSession| -> Value {
        let f = dev
            .reader
            .next_matching(3_000, |f| f.get("t").and_then(Value::as_str) == Some("msg"))
            .unwrap();
        open_json(
            &phone.keys.open,
            f["n"].as_str().unwrap(),
            f["c"].as_str().unwrap(),
            &aad_of(&phone.room, &phone.device, Direction::PcToDevice),
        )
        .unwrap()
    };

    // Full window off: refused by id.
    send_frame(1, json!([{ "kind": "hello", "id": "h1" }]));
    let refused = read_desk(&mut device);
    assert_eq!(refused["v"], 1);
    assert_eq!(refused["kind"], "desk");
    assert_eq!(refused["items"][0]["id"], "h1");
    assert_eq!(refused["items"][0]["ok"], false);
    assert_eq!(refused["items"][0]["refused"], true);
    assert!(desk.0.lock().unwrap().is_empty());

    assert_eq!(pc.set_desk(&phone.device, true).devices[0].desk, Some(true));
    send_frame(2, json!([{ "kind": "hello", "id": "h2" }]));
    until(3_000, || desk.0.lock().unwrap().len() == 1);
    assert_eq!(desk.0.lock().unwrap()[0].0, phone.device);
    assert_eq!(desk.0.lock().unwrap()[0].1, vec![json!({ "kind": "hello", "id": "h2" })]);

    // Duplicate and older frames dropped.
    send_frame(2, json!([{ "kind": "hello", "id": "again" }]));
    send_frame(1, json!([{ "kind": "hello", "id": "older" }]));
    send_frame(3, json!([{ "kind": "hello", "id": "h3" }]));
    until(3_000, || desk.0.lock().unwrap().len() == 2);
    let ids: Vec<String> = desk
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|(_, asks)| asks[0]["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, vec!["h2", "h3"]);

    // Long frame from browser, in parts.
    let big_text = json!({
        "v": 1,
        "kind": "desk",
        "s": session,
        "q": 4,
        "t": now_ms(),
        "items": [{ "kind": "call", "id": "big", "channel": "mission:read", "args": json!(["x".repeat(300_000)]).to_string() }]
    })
    .to_string();
    for part in desk_parts("big-frame", &big_text) {
        let part_val = json!({ "v": part.v, "kind": part.kind, "id": part.id, "n": part.n, "of": part.of, "text": part.text });
        let boxed = seal_json(
            &phone.keys.seal,
            &part_val,
            &aad_of(&phone.room, &phone.device, Direction::DeviceToPc),
        )
        .unwrap();
        device
            .line
            .send(json!({ "t": "send", "to": "pc", "n": boxed.n, "c": boxed.c }).to_string())
            .unwrap();
    }
    until(3_000, || desk.0.lock().unwrap().len() == 3);
    assert_eq!(desk.0.lock().unwrap()[2].1[0]["id"], "big");

    // Long answer back to browser, in parts.
    assert!(pc.tell_desk(
        &phone.device,
        &[json!({ "kind": "res", "id": "big", "ok": true, "value": json!("y".repeat(500_000)).to_string() })],
    ));
    let mut joiner = DeskJoiner::default();
    let mut whole = None;
    while whole.is_none() {
        let said = read_desk(&mut device);
        assert_eq!(said["kind"], "desk-part");
        let part = DeskPart {
            v: 1,
            kind: "desk-part",
            id: said["id"].as_str().unwrap().to_owned(),
            n: said["n"].as_u64().unwrap() as usize,
            of: said["of"].as_u64().unwrap() as usize,
            text: said["text"].as_str().unwrap().to_owned(),
        };
        whole = joiner.push(&part);
    }
    let parsed: Value = serde_json::from_str(&whole.unwrap()).unwrap();
    assert_eq!(parsed["v"], 1);
    assert_eq!(parsed["kind"], "desk");
    assert_eq!(parsed["items"][0]["id"], "big");
    assert_eq!(parsed["items"][0]["ok"], true);

    assert_eq!(pc.set_desk(&phone.device, false).devices[0].desk, None);
    pc.dispose();
}

#[test]
// case: answers a call with the window’s own handler, made as from the window, once it has the window
// case: lets the window go when the browser that has it may no longer have it
fn the_desk_host_answers_a_browser_through_the_phone_link_and_lets_the_window_go_when_full_window_is_turned_off() {
    use crate::desk_host::{DeskHandler, DeskHelloInfo, DeskHost, DeskHostDeps, DeskSender, DeskValue, DeskWindow, desk_tell_json};

    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-desk-host");
    let line: Arc<Mutex<Option<PhoneAnywhere>>> = Arc::new(Mutex::new(None));
    let covers = Arc::new(Mutex::new(Vec::new()));
    let mut handlers: HashMap<String, DeskHandler> = HashMap::new();
    handlers.insert(
        "appearance:get".into(),
        Arc::new(|_, _| Ok(DeskValue::Json(json!({ "theme": "system", "resolved": "dark" })))),
    );
    let told_line = line.clone();
    let cover_seen = covers.clone();
    let host = Arc::new(DeskHost::new(DeskHostDeps {
        handlers: Arc::new(Mutex::new(handlers)),
        window: Arc::new(|| {
            let sender = DeskSender { id: 1, main_frame_id: 1, process_id: 1, destroyed: false };
            Some(DeskWindow { destroyed: false, web_contents: sender })
        }),
        tell: Arc::new(move |device, items| {
            let items: Vec<Value> = items.iter().map(desk_tell_json).collect();
            told_line.lock().unwrap().as_ref().is_some_and(|pc| pc.tell_desk(device, &items))
        }),
        cover: Arc::new(move |on| cover_seen.lock().unwrap().push(on)),
        hello: Arc::new(|| Ok(DeskHelloInfo { version: "0.883.0".into(), computer: "DESK-PC".into(), theme: "dark".into() })),
        waiting: Arc::new(Vec::new),
        changed: None,
    }));
    let pc = make_pc(&relay, dir.path().clone(), FakeCalls::new(), None, None, Some(host.clone()), None);
    *line.lock().unwrap() = Some(pc.clone());
    pc.set_enabled(true);
    until(3_000, || pc.settings().connected);
    let phone = pair_phone(&relay, &pc.desk_code().expect("a code for the full window"), None).unwrap();
    until(3_000, || pc.settings().devices.len() == 1);
    assert_eq!(pc.settings().devices[0].desk, Some(true));
    let mut device = PhoneSession::open(&relay, &phone, 0);
    let session = random_text(9);
    let boxed = seal_json(
        &phone.keys.seal,
        &json!({ "v": 1, "kind": "desk", "s": session, "q": 1, "t": now_ms(), "items": [
            { "kind": "hello", "id": "h1" },
            { "kind": "take", "id": "t1" },
            { "kind": "call", "id": "c1", "channel": "appearance:get", "args": "[]" },
            { "kind": "call", "id": "c2", "channel": "terminal:create", "args": "[]" },
            { "kind": "nonsense", "id": "x1" }
        ] }),
        &aad_of(&phone.room, &phone.device, Direction::DeviceToPc),
    )
    .unwrap();
    device.line.send(json!({ "t": "send", "to": "pc", "n": boxed.n, "c": boxed.c }).to_string()).unwrap();
    let read_desk = |dev: &mut PhoneSession| -> Value {
        let f = dev.reader.next_matching(3_000, |f| f.get("t").and_then(Value::as_str) == Some("msg")).unwrap();
        open_json(
            &phone.keys.open,
            f["n"].as_str().unwrap(),
            f["c"].as_str().unwrap(),
            &aad_of(&phone.room, &phone.device, Direction::PcToDevice),
        )
        .unwrap()
    };
    let said = read_desk(&mut device);
    assert_eq!(said["kind"], "desk");
    let items = said["items"].as_array().unwrap();
    assert_eq!(items.len(), 4, "{said}");
    let hello: Value = serde_json::from_str(items[0]["value"].as_str().unwrap()).unwrap();
    assert_eq!(hello, json!({ "version": "0.883.0", "computer": "DESK-PC", "theme": "dark", "active": "computer" }));
    assert_eq!(items[1], json!({ "kind": "res", "id": "t1", "ok": true, "value": "true" }));
    assert_eq!(items[2]["id"], "c1");
    assert_eq!(items[2]["ok"], true);
    assert_eq!(serde_json::from_str::<Value>(items[2]["value"].as_str().unwrap()).unwrap()["resolved"], "dark");
    assert_eq!(
        items[3],
        json!({ "kind": "res", "id": "c2", "ok": false, "message": "This works in Locust on your computer.", "refused": true })
    );
    assert_eq!(host.active().as_deref(), Some(phone.device.as_str()));
    assert_eq!(covers.lock().unwrap().as_slice(), [true]);

    // Full window turned off for it: the browser is told the computer has it, and the cover comes down.
    assert_eq!(pc.set_desk(&phone.device, false).devices[0].desk, None);
    let gone = read_desk(&mut device);
    assert_eq!(gone["items"], json!([{ "kind": "taken", "by": "computer" }]));
    assert_eq!(host.active(), None);
    assert_eq!(covers.lock().unwrap().as_slice(), [true, false]);
    pc.dispose();
}

// ---- Offline notes helper -------------------------------------------------------------------------------------------

struct OffWithAPhone {
    dir: TempDir,
    phone: PairedPhone,
    session: PhoneSession,
}

fn off_with_a_phone(relay: &MemoryRelay) -> OffWithAPhone {
    let dir = TempDir::new("locust-notes");
    let first = make_pc(relay, dir.path().clone(), FakeCalls::new(), None, None, None, None);
    let on = first.set_enabled(true);
    until(3_000, || first.connected());
    let phone = pair_phone(relay, &on.code.unwrap().url, None).unwrap();
    until(3_000, || first.settings().devices.len() == 1);
    first.dispose();
    until(3_000, || relay.room.lock().unwrap().pc_peer_id(None).is_none());
    let session = PhoneSession::open(relay, &phone, 0);
    assert_eq!(session.ok, json!({ "t": "ok", "as": "device", "pc": false }));
    OffWithAPhone { dir, phone, session }
}

struct DeliverFn(Box<dyn Fn(&str, &str) -> NoteDelivery + Send + Sync>, Mutex<Vec<(String, String)>>);

impl NotesCallbacks for DeliverFn {
    fn deliver(&self, mission_id: &str, text: &str) -> NoteDelivery {
        self.1
            .lock()
            .unwrap()
            .push((mission_id.to_owned(), text.to_owned()));
        (self.0)(mission_id, text)
    }
}

#[test]
// case: sends a message left while the PC was off once it is back, through the phone's own path
fn sends_a_message_left_while_the_pc_was_off_once_it_is_back_through_the_phones_own_path() {
    let relay = MemoryRelay::new(None);
    let mut off = off_with_a_phone(&relay);
    off.session.send_note(
        json!({ "nid": random_text(16), "missionId": "m1", "text": "  Run the tests again  ", "t": now_ms() }),
        None,
        "n1",
    );
    assert!(!relay.stored_notes_debug().contains("Run the tests"));

    let deliver = Arc::new(DeliverFn(Box::new(|_, _| NoteDelivery::Sent), Mutex::new(Vec::new())));
    let pc = make_pc(
        &relay,
        off.dir.path().clone(),
        FakeCalls::new(),
        None,
        None,
        None,
        Some(deliver.clone()),
    );
    pc.load();
    until(3_000, || deliver.1.lock().unwrap().len() == 1);
    assert_eq!(
        *deliver.1.lock().unwrap(),
        vec![("m1".to_owned(), "Run the tests again".to_owned())]
    );
    let mut ask_n = 1;
    until(3_000, || {
        ask_n += 1;
        off.session.my_notes(&format!("chk{ask_n}")).is_empty()
    });
    assert_eq!(
        off.session
            .reader
            .next_matching(3_000, |f| f.get("t").and_then(Value::as_str) == Some("notes-changed")),
        Some(json!({ "t": "notes-changed" }))
    );
    pc.dispose();
}

#[test]
// case: never sends one twice, even when the relay hands the same note back again
fn never_sends_one_twice_even_when_the_relay_hands_the_same_note_back_again() {
    let relay = MemoryRelay::new(None);
    let mut off = off_with_a_phone(&relay);
    let same = json!({ "nid": random_text(16), "missionId": "m1", "text": "Once only", "t": now_ms() });
    off.session.send_note(same.clone(), None, "n1");
    off.session.send_note(same, None, "n2");

    let deliver = Arc::new(DeliverFn(Box::new(|_, _| NoteDelivery::Sent), Mutex::new(Vec::new())));
    let pc = make_pc(
        &relay,
        off.dir.path().clone(),
        FakeCalls::new(),
        None,
        None,
        None,
        Some(deliver.clone()),
    );
    pc.load();
    let mut ask_n = 1;
    until(3_000, || {
        ask_n += 1;
        off.session.my_notes(&format!("chk{ask_n}")).is_empty()
    });
    assert_eq!(deliver.1.lock().unwrap().len(), 1);
    pc.dispose();
}

#[test]
// case: holds one written more than twelve hours ago for the phone to decide, and sends it never by itself
fn holds_one_written_more_than_twelve_hours_ago_for_the_phone_to_decide_and_sends_it_never_by_itself()
{
    let relay = MemoryRelay::new(None);
    let mut off = off_with_a_phone(&relay);
    off.session.send_note(
        json!({
            "nid": random_text(16),
            "missionId": "m1",
            "text": "From yesterday",
            "t": now_ms() - NOTE_SENDS_WITHIN_MS - 60_000,
        }),
        None,
        "n1",
    );
    let deliver = Arc::new(DeliverFn(Box::new(|_, _| NoteDelivery::Sent), Mutex::new(Vec::new())));
    let pc = make_pc(
        &relay,
        off.dir.path().clone(),
        FakeCalls::new(),
        None,
        None,
        None,
        Some(deliver.clone()),
    );
    pc.load();
    let mut ask_n = 1;
    until(3_000, || {
        ask_n += 1;
        off.session
            .my_notes(&format!("chk{ask_n}"))
            .iter()
            .any(|item| item.get("held").and_then(Value::as_str) == Some("old"))
    });
    assert!(deliver.1.lock().unwrap().is_empty());
    pc.dispose();
}

/// The phone's own send, as a conversation answers it: m1 takes it, `busy` is still working, `broken` fails to start.
struct SendAnswers(Mutex<Vec<(String, String)>>);

impl PhoneCalls for SendAnswers {
    fn state(&self) -> PhoneState {
        PhoneState { waiting: Vec::new(), conversations: Vec::new(), scout: None }
    }
    fn turns(&self, _mission_id: &str) -> Option<Vec<PhoneTurn>> {
        None
    }
    fn answer_card(&self, _approval_id: &str, _approve: bool) -> bool {
        false
    }
    fn send(&self, mission_id: &str, text: &str) -> PhoneSent {
        self.0.lock().unwrap().push((mission_id.to_owned(), text.to_owned()));
        match mission_id {
            "busy" => PhoneSent::Err { message: crate::phone_calls::STILL_WORKING.to_owned() },
            "broken" => PhoneSent::Err { message: "Codex could not start.".to_owned() },
            _ => PhoneSent::Ok,
        }
    }
}

#[test]
// case: sends a message left while the PC was off once it is back, through the phone's own path
// case: holds with why one whose conversation is gone, or that does not open, and leaves a busy one waiting
fn a_note_goes_through_the_phones_own_send_once_and_one_whose_send_failed_is_held_never_sent_again() {
    let relay = MemoryRelay::new(None);
    let mut off = off_with_a_phone(&relay);
    let sent_note = off.session.send_note(
        json!({ "nid": random_text(16), "missionId": "m1", "text": "  Run the tests again  ", "t": now_ms() }),
        None,
        "n1",
    );
    let busy = off.session.send_note(
        json!({ "nid": random_text(16), "missionId": "busy", "text": "Still working", "t": now_ms() }),
        None,
        "n2",
    );
    let broken = off.session.send_note(
        json!({ "nid": random_text(16), "missionId": "broken", "text": "Try it", "t": now_ms() }),
        None,
        "n3",
    );
    let calls = Arc::new(SendAnswers(Mutex::new(Vec::new())));
    let notes = Arc::new(crate::phone_calls::PhoneNotes::new(calls.clone()));
    let pc = make_pc(&relay, off.dir.path().clone(), calls.clone(), None, None, None, Some(notes));
    pc.load();
    let mut ask_n = 1;
    let mut latest = Vec::new();
    until(3_000, || {
        ask_n += 1;
        latest = off.session.my_notes(&format!("chk{ask_n}"));
        latest.len() == 2 && latest.iter().any(|i| i.get("held").and_then(Value::as_str) == Some("failed"))
    });
    let states: HashMap<String, String> = latest
        .iter()
        .map(|item| {
            let held = item.get("held").and_then(Value::as_str).unwrap_or("waiting");
            (item["id"].as_str().unwrap().to_owned(), held.to_owned())
        })
        .collect();
    assert!(!states.contains_key(&sent_note), "{states:?}");
    assert_eq!(states.get(&busy).map(String::as_str), Some("waiting"));
    assert_eq!(states.get(&broken).map(String::as_str), Some("failed"));
    let first: Vec<(String, String)> = calls.0.lock().unwrap().clone();
    assert!(first.contains(&("m1".to_owned(), "Run the tests again".to_owned())), "{first:?}");
    assert_eq!(first.iter().filter(|(m, _)| m == "broken").count(), 1);

    // Another note while it is on: the relay says there is news, and the held one is not sent a second time.
    off.session.send_note(
        json!({ "nid": random_text(16), "missionId": "m2", "text": "And this", "t": now_ms() }),
        None,
        "n4",
    );
    until(3_000, || calls.0.lock().unwrap().iter().any(|(m, _)| m == "m2"));
    let after = calls.0.lock().unwrap().clone();
    assert_eq!(after.iter().filter(|(m, _)| m == "broken").count(), 1, "{after:?}");
    assert_eq!(after.iter().filter(|(m, _)| m == "m1").count(), 1, "{after:?}");
    pc.dispose();
}

#[test]
// case: holds with why one whose conversation is gone, or that does not open, and leaves a busy one waiting
fn holds_with_why_one_whose_conversation_is_gone_or_that_does_not_open_and_leaves_a_busy_one_waiting()
{
    let relay = MemoryRelay::new(None);
    let mut off = off_with_a_phone(&relay);
    let gone = off.session.send_note(
        json!({ "nid": random_text(16), "missionId": "gone", "text": "Nobody here", "t": now_ms() }),
        None,
        "n1",
    );
    let busy = off.session.send_note(
        json!({ "nid": random_text(16), "missionId": "busy", "text": "Still working", "t": now_ms() }),
        None,
        "n2",
    );
    let other_pc = new_pc_keys();
    let other_dev = new_pc_keys();
    let other_keys = link_keys(
        &other_dev.private_key,
        &other_pc.public_key,
        &off.phone.room,
        LinkSide::Device,
    )
    .unwrap();
    let strange = off.session.send_note(
        json!({ "nid": random_text(16), "missionId": "m1", "text": "Sealed wrong", "t": now_ms() }),
        Some(other_keys),
        "n3",
    );

    let deliver = Arc::new(DeliverFn(
        Box::new(|mid, _| if mid == "gone" { NoteDelivery::Gone } else { NoteDelivery::Busy }),
        Mutex::new(Vec::new()),
    ));
    let pc = make_pc(
        &relay,
        off.dir.path().clone(),
        FakeCalls::new(),
        None,
        None,
        None,
        Some(deliver.clone()),
    );
    pc.load();
    let mut ask_n = 1;
    let mut latest = Vec::new();
    until(3_000, || {
        ask_n += 1;
        latest = off.session.my_notes(&format!("chk{ask_n}"));
        latest.iter().filter(|i| i.get("held").is_some()).count() == 2
    });
    let mut states: HashMap<String, String> = HashMap::new();
    for item in latest {
        let id = item["id"].as_str().unwrap().to_owned();
        let st = item
            .get("held")
            .and_then(Value::as_str)
            .unwrap_or("waiting")
            .to_owned();
        states.insert(id, st);
    }
    assert_eq!(states.get(&gone).map(String::as_str), Some("gone"));
    assert_eq!(states.get(&busy).map(String::as_str), Some("waiting"));
    assert_eq!(states.get(&strange).map(String::as_str), Some("failed"));
    let mut called: Vec<String> = deliver
        .1
        .lock()
        .unwrap()
        .iter()
        .map(|(m, _)| m.clone())
        .collect();
    called.sort();
    assert_eq!(called, vec!["busy", "gone"]);
    pc.dispose();
}

// ---- Tests (5 cases from apps/desktop/src/main/a-browser-signs-in-with-github-and-opens-locust.test.ts) -------------

enum ComeInWay<'a> {
    Secret(&'a str),
    Ticket { ticket: &'a str, github: &'a str },
}

enum ComeInResult {
    Refused(String),
    Answered { device: String, said: Value },
}

fn come_in(relay: &MemoryRelay, room: &str, pc_key: &str, way: ComeInWay<'_>) -> ComeInResult {
    come_in_until(relay,room,pc_key,way,Duration::from_secs(3))
}

fn come_in_until(relay: &MemoryRelay, room:&str,pc_key:&str,way:ComeInWay<'_>,within:Duration)->ComeInResult{
    come_in_with_keys(relay,room,pc_key,way,within,new_pc_keys())
}

fn come_in_with_keys(relay:&MemoryRelay,room:&str,pc_key:&str,way:ComeInWay<'_>,within:Duration,phone:crate::relay_crypto::PcKeys)->ComeInResult{
    let device = device_id_of(&phone.public_key);
    let keys = link_keys(&phone.private_key, pc_key, room, LinkSide::Device).unwrap();
    let line = relay.connect_line();
    let (tx, rx) = std::sync::mpsc::channel::<Value>();
    struct Recv(Mutex<std::sync::mpsc::Sender<Value>>);
    impl RelaySocketCallbacks for Recv {
        fn on_open(&self) {}
        fn on_message(&self, text: String) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                let _ = self.0.lock().unwrap().send(v);
            }
        }
        fn on_close(&self) {}
    }
    line.set_callbacks(Arc::new(Recv(Mutex::new(tx))));
    let auth_token = match way {
        ComeInWay::Secret(secret) => pairing_token(secret),
        ComeInWay::Ticket { ticket, .. } => ticket.to_owned(),
    };
    let _ = line.send(json!({ "t": "auth", "as": "pairing", "token": auth_token }).to_string());
    let ok = rx.recv_timeout(within).expect("auth reply");
    if ok.get("t").and_then(Value::as_str) != Some("ok") {
        line.close();
        return ComeInResult::Refused(
            ok.get("code")
                .and_then(Value::as_str)
                .unwrap_or("err")
                .to_owned(),
        );
    }
    let hello = match way {
        ComeInWay::Secret(secret) => json!({
            "v": 1,
            "kind": "pair",
            "proof": pairing_proof(secret),
            "name": "Chrome on Windows",
        }),
        ComeInWay::Ticket { github, .. } => json!({
            "v": 1,
            "kind": "signin",
            "github": github,
            "name": "Chrome on Windows",
        }),
    };
    let boxed = seal_json(
        &keys.seal,
        &hello,
        &aad_of(room, &device, Direction::DeviceToPc),
    )
    .unwrap();
    let _ = line.send(
        json!({
            "t": "send",
            "to": "pc",
            "n": boxed.n,
            "c": boxed.c,
            "k": phone.public_key,
        })
        .to_string(),
    );
    let msg = loop {
        let f = rx.recv_timeout(within).expect("pc reply");
        if f.get("t").and_then(Value::as_str) == Some("msg") {
            break f;
        }
    };
    let said = open_json(
        &keys.open,
        msg["n"].as_str().unwrap(),
        msg["c"].as_str().unwrap(),
        &aad_of(room, &device, Direction::PcToDevice),
    )
    .unwrap();
    line.close();
    ComeInResult::Answered { device, said }
}

fn github_pc(relay: &MemoryRelay) -> (TempDir, PhoneAnywhere, Arc<Mutex<Vec<String>>>) {
    let dir = TempDir::new("locust-github");
    let asked: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let asked_c = asked.clone();
    let good = format!("gho_{}", "a".repeat(36));
    let other = format!("gho_{}", "b".repeat(36));
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: FakeCalls::new(),
        relay: Arc::new(|| "https://relay.test".to_owned()),
        refusal: None,
        changed: None,
        connect: relay.connector(),
        now: None,
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: Some(Arc::new(|_| 20)),
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: Some(Arc::new(move |token: &str| {
            asked_c.lock().unwrap().push(token.to_owned());
            if token == good {
                Some(42)
            } else if token == other {
                Some(7)
            } else {
                None
            }
        })),
        computer_name: Some(Arc::new(|| Some("DESKTOP-1<b>".to_owned()))),
        mcp: None,
    });
    pc.set_enabled(true);
    until(3_000, || pc.connected());
    (dir, pc, asked)
}


#[test]
fn job229_a_actual_phone_maker_checks_http_and_signout_does_not_wait(){
    use std::{io::{Read,Write},net::TcpListener};
    if std::env::var_os("LOCUST_JOB229_CORE_HTTP_CHILD").is_none(){
        let mut child=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","phone_anywhere_tests::job229_a_actual_phone_maker_checks_http_and_signout_does_not_wait","--nocapture","--test-threads=1"])
            .env("LOCUST_JOB229_CORE_HTTP_CHILD","1").spawn().unwrap();
        let deadline=Instant::now()+Duration::from_secs(120);
        loop{
            if let Some(status)=child.try_wait().unwrap(){assert!(status.success(),"isolated maker link failed");return;}
            if Instant::now()>=deadline{let _=child.kill();let _=child.wait();panic!("maker link child did not finish");}
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let listener=TcpListener::bind("127.0.0.1:0").expect("local GitHub stand-in");
    listener.set_nonblocking(true).unwrap();
    // SAFETY: this isolated child has not started app workers.
    unsafe{
        let address=format!("http://{}",listener.local_addr().unwrap());
        std::env::set_var("LOCUST_GITHUB_API",&address);
        // A configured proxy must not become an alternate bearer
        // recipient. If used, this stand-in sees a proxy request, not /user.
        std::env::set_var("ALL_PROXY",&address);
    }
    let oauth=format!("gho_{}","e".repeat(36)); // made-up token; public-guard: allow
    let expected_token=oauth.clone();
    let (asked,heard)=mpsc::channel();
    let (answer,answers)=mpsc::channel::<()>();
    let server=std::thread::spawn(move||{
        for _ in 0..2{
            let deadline=Instant::now()+Duration::from_secs(30);
            let mut socket=loop{match listener.accept(){
                Ok((socket,_))=>break socket,
                Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>{
                    assert!(Instant::now()<deadline,"the maker did not reach the actual HTTP stand-in");
                    std::thread::sleep(Duration::from_millis(5));
                },
                Err(e)=>panic!("local HTTP accept: {e}"),
            }};
            socket.set_nonblocking(false).unwrap();socket.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            let mut bytes=Vec::new();
            while !bytes.ends_with(b"\r\n\r\n"){
                let mut byte=[0];assert_eq!(socket.read(&mut byte).unwrap(),1);bytes.push(byte[0]);assert!(bytes.len()<16384);
            }
            let request=String::from_utf8(bytes).unwrap().to_ascii_lowercase();
            assert!(request.starts_with("get /user http/1.1\r\n"));
            assert!(request.contains(&format!("\r\nauthorization: bearer {expected_token}\r\n")),"missing bearer");
            asked.send(()).unwrap();
            answers.recv_timeout(Duration::from_secs(30)).unwrap();
            let _=socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\n{\"id\":42}");
        }
    });
    let dir=TempDir::new("locust-github-real-fixture");
    let relay=MemoryRelay::with_github(Arc::new(|_,_|{}));
    let pc=PhoneAnywhere::new(PhoneAnywhereOptions{
        directory:dir.path().clone(),calls:FakeCalls::new(),relay:Arc::new(||"https://relay.test".into()),
        refusal:None,changed:None,connect:relay.connector(),now:None,protect_file:Some(Arc::new(|_|Ok(()))),
        retry_ms:Some(Arc::new(|_|20)),away:None,hooks:None,desk:None,notes:None,
        github_user:Some(Arc::new(crate::phone_anywhere::github_user)),
        computer_name:Some(Arc::new(||Some("DESKTOP-1<b>".into()))),mcp:None,
    });
    pc.set_enabled(true);
    until(30_000,||pc.connected());
    let (room,key)=tie_github(&relay,&pc);
    for late in [false,true]{
        let ticket=relay.github_ticket(42).1["ticket"].as_str().unwrap().to_owned();
        let r=relay.clone();let room=room.clone();let key=key.clone();let token=oauth.clone();
        let come=std::thread::spawn(move||come_in_until(&r,&room,&key,ComeInWay::Ticket{ticket:&ticket,github:&token},Duration::from_secs(30)));
        heard.recv_timeout(Duration::from_secs(30)).unwrap();
        if late{
            // Real sign-out completes while the actual HTTP request is held.
            // Re-link the exact same identity, so account comparison alone
            // cannot accidentally revive this older proof.
            let copy=pc.clone();
            let (finished,done)=mpsc::channel();
            let close=std::thread::spawn(move||{let _=finished.send(copy.github_sign_out());});
            let out=done.recv_timeout(Duration::from_secs(30)).expect("sign-out must not wait for held HTTP");
            assert!(pc.github_checks_for_test()>0,"sign-out completed before the GitHub question");
            assert!(out.github_login.is_none());close.join().unwrap();
            let _=tie_github(&relay,&pc);
        }
        answer.send(()).unwrap();
        let ComeInResult::Answered{said,..}=come.join().unwrap() else{panic!("expected sealed answer")};
        if late{
            assert_eq!(said["kind"],"refused");
            assert_eq!(said["message"],"Locust on your computer is not signed in with GitHub any more. Pair this browser with a code instead.");
        }else{assert_eq!(said["kind"],"paired");}
        until(30_000,||pc.github_checks_for_test()==0);
        assert_eq!(pc.settings().devices.len(),1);
        assert_eq!(relay.room.lock().unwrap().devices.len(),1,"an older proof must not send even an allow command");
    }
    server.join().unwrap();
    assert!(!std::fs::read_to_string(dir.path().join(PHONE_ANYWHERE_FILE)).unwrap().contains(&oauth),"the bearer token is not saved");
    pc.dispose();
}


#[test]
fn job229_a_a_github_allow_answer_after_signout_never_installs_a_browser(){
    let oauth=format!("gho_{}","a".repeat(36)); // made-up token; public-guard: allow
    let relay=MemoryRelay::with_github(Arc::new(|_,_|{}));
    let(_dir,pc,_)=github_pc(&relay);
    let(room,key)=tie_github(&relay,&pc);
    let ticket=relay.github_ticket(42).1["ticket"].as_str().unwrap().to_owned();
    let(gate,held)=mpsc::channel();
    relay.room.lock().unwrap().hold_allow_ack=Some(gate);
    let copy=relay.clone();
    let browser=std::thread::spawn(move||come_in_until(&copy,&room,&key,ComeInWay::Ticket{ticket:&ticket,github:&oauth},Duration::from_secs(30)));
    let(peer,id)=held.recv_timeout(Duration::from_secs(30)).expect("relay accepted the allow but not its answer");
    assert!(pc.github_sign_out().github_login.is_none());
    let _=tie_github(&relay,&pc); // even the same account cannot revive the old receipt
    relay.room.lock().unwrap().send_done(peer,"allow",id);
    let ComeInResult::Answered{said,..}=browser.join().unwrap()else{panic!("expected sealed refusal")};
    assert_eq!(said["kind"],"refused");
    assert_eq!(said["message"],"Locust on your computer is not signed in with GitHub any more. Pair this browser with a code instead.");
    assert!(said.get("token").is_none(),"the stale remote hash never becomes a usable browser token");
    until(30_000,||pc.github_checks_for_test()==0);
    assert!(pc.settings().devices.is_empty());
    pc.dispose();
}


#[test]
fn job229_a_only_four_distinct_browser_checks_wait_and_no_device_checks_twice(){
    use crate::relay_crypto::PcKeys;
    let dir=TempDir::new("locust-github-held-fixture");
    let relay=MemoryRelay::with_github(Arc::new(|_,_|{}));
    let (entered,heard)=mpsc::channel();
    let gate=Arc::new((Mutex::new(false),Condvar::new()));
    let waiting=gate.clone();
    let pc=PhoneAnywhere::new(PhoneAnywhereOptions{
        directory:dir.path().clone(),calls:FakeCalls::new(),relay:Arc::new(||"https://relay.test".into()),
        refusal:None,changed:None,connect:relay.connector(),now:None,protect_file:Some(Arc::new(|_|Ok(()))),
        retry_ms:Some(Arc::new(|_|20)),away:None,hooks:None,desk:None,notes:None,
        github_user:Some(Arc::new(move |_|{
            entered.send(()).unwrap();
            let (lock,ready)=&*waiting;
            let(_guard,_)=ready.wait_timeout_while(lock.lock().unwrap(),Duration::from_secs(60),|ready|!*ready).unwrap();
            Some(42)
        })),computer_name:Some(Arc::new(||Some("DESKTOP-1<b>".into()))),mcp:None,
    });
    pc.set_enabled(true);until(30_000,||pc.connected());
    let(room,key)=tie_github(&relay,&pc);
    let start=|phone:PcKeys|{
        let ticket=relay.github_ticket(42).1["ticket"].as_str().unwrap().to_owned();
        let(r,room,key)=(relay.clone(),room.clone(),key.clone());
        let token=format!("gho_{}","a".repeat(36)); // made-up token; public-guard: allow
        std::thread::spawn(move||come_in_with_keys(&r,&room,&key,ComeInWay::Ticket{ticket:&ticket,github:&token},Duration::from_secs(30),phone))
    };
    let phone=new_pc_keys();
    let same=PcKeys{private_key:phone.private_key,public_key:phone.public_key.clone()};
    let first=start(phone);
    heard.recv_timeout(Duration::from_secs(30)).unwrap();
    let refused=|browser:std::thread::JoinHandle<ComeInResult>|{
        let deadline=Instant::now()+Duration::from_secs(30);
        while !browser.is_finished(){
            if heard.try_recv().is_ok(){
                // A broken gate has actually called the maker. Release
                // the held checks before failing, not a lucky timeout.
                let(lock,wake)=&*gate;*lock.lock().unwrap()=true;wake.notify_all();
                let _=browser.join();
                panic!("a second browser check reached the held maker");
            }
            assert!(Instant::now()<deadline,"the browser must receive its refusal");
            std::thread::sleep(Duration::from_millis(5));
        }
        browser.join().unwrap()
    };
    let duplicates=refused(start(same));
    let ComeInResult::Answered{said,..}=duplicates else{panic!("expected sealed duplicate refusal")};
    assert_eq!(said["kind"],"refused");assert_eq!(said["message"],"Locust on your computer could not check your account with GitHub. Sign in again in a moment.");
    assert!(heard.try_recv().is_err());
    let mut waiting=vec![first];
    for _ in 0..3 {waiting.push(start(new_pc_keys()));heard.recv_timeout(Duration::from_secs(30)).unwrap();}
    let ComeInResult::Answered{said,..}=refused(start(new_pc_keys()))else{panic!("expected sealed bounded refusal")};
    assert_eq!(said["kind"],"refused");
    assert!(heard.try_recv().is_err());
    assert_eq!(pc.github_checks_for_test(),4);
    {
        let(lock,wake)=&*gate;*lock.lock().unwrap()=true;wake.notify_all();
    }
    for browser in waiting{
        let ComeInResult::Answered{said,..}=browser.join().unwrap()else{panic!("expected paired browser")};
        assert_eq!(said["kind"],"paired");
    }
    until(30_000,||pc.github_checks_for_test()==0);
    assert_eq!(pc.settings().devices.len(),4);
    pc.dispose();
}

fn tie_github(relay: &MemoryRelay, pc: &PhoneAnywhere) -> (String, String) {
    let start = pc.github_link().expect("github_link URL");
    assert!(
        start.starts_with("https://relay.test/v1/github/start?"),
        "unexpected start URL: {start}"
    );
    let query = start.split_once('?').unwrap().1;
    let mut room = String::new();
    let mut link = String::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "room" {
                room = v.to_owned();
            } else if k == "link" {
                link = v.to_owned();
            }
        }
    }
    let (status, body) = relay.github_linked(&room, &link, 42, "octo");
    assert_eq!(status, 200);
    assert_eq!(body["name"], json!("DESKTOP-1b"));
    until(3_000, || pc.settings().github_login.as_deref() == Some("octo"));
    (room, body["key"].as_str().unwrap().to_owned())
}

#[test]
// case: lets in a browser with a ticket and the account’s own token, with the full window
fn lets_in_a_browser_with_a_ticket_and_the_accounts_own_token_with_the_full_window() {
    let good = format!("gho_{}", "a".repeat(36));
    let relay = MemoryRelay::with_github(Arc::new(|_, _| {}));
    let (_dir, pc, asked) = github_pc(&relay);
    let (room, key) = tie_github(&relay, &pc);
    let (status, ticket_body) = relay.github_ticket(42);
    assert_eq!(status, 200);
    assert_eq!(ticket_body["key"].as_str(), Some(key.as_str()));
    let ticket = ticket_body["ticket"].as_str().unwrap().to_owned();

    match come_in(&relay, &room, &key, ComeInWay::Ticket { ticket: &ticket, github: &good }) {
        ComeInResult::Answered { device, said } => {
            assert_eq!(said["v"], json!(1));
            assert_eq!(said["kind"], json!("paired"));
            assert_eq!(said["device"], json!(device));
        }
        ComeInResult::Refused(code) => panic!("expected paired, got refused: {code}"),
    }
    assert_eq!(*asked.lock().unwrap(), vec![good.clone()]);
    until(3_000, || pc.settings().devices.len() == 1);
    let dev = &pc.settings().devices[0];
    assert_eq!(dev.name, "Chrome on Windows");
    assert_eq!(dev.desk, Some(true));
    assert!(dev.github);

    // The ticket was good once: after that it is only a wrong code.
    match come_in(&relay, &room, &key, ComeInWay::Ticket { ticket: &ticket, github: &good }) {
        ComeInResult::Refused(code) => assert_eq!(code, "auth"),
        ComeInResult::Answered { said, .. } => panic!("expected auth refusal, got {said}"),
    }
    pc.dispose();
}

#[test]
// case: refuses another account or a token GitHub does not know, and pairs nothing
fn refuses_another_account_or_a_token_github_does_not_know_and_pairs_nothing() {
    let good = format!("gho_{}", "a".repeat(36));
    let other = format!("gho_{}", "b".repeat(36));
    let unknown = format!("gho_{}", "c".repeat(36));
    let relay = MemoryRelay::with_github(Arc::new(|_, _| {}));
    let (_dir, pc, _) = github_pc(&relay);
    let (room, key) = tie_github(&relay, &pc);

    let t1 = relay.github_ticket(42).1["ticket"].as_str().unwrap().to_owned();
    match come_in(&relay, &room, &key, ComeInWay::Ticket { ticket: &t1, github: &other }) {
        ComeInResult::Answered { said, .. } => {
            assert_eq!(said["kind"], json!("refused"));
            assert!(said["message"].as_str().unwrap().contains("(octo)"), "{said}");
        }
        ComeInResult::Refused(c) => panic!("expected sealed refusal, got {c}"),
    }

    let t2 = relay.github_ticket(42).1["ticket"].as_str().unwrap().to_owned();
    match come_in(&relay, &room, &key, ComeInWay::Ticket { ticket: &t2, github: &unknown }) {
        ComeInResult::Answered { said, .. } => {
            assert_eq!(said["kind"], json!("refused"));
            assert!(
                said["message"]
                    .as_str()
                    .unwrap()
                    .contains("could not check your account with GitHub"),
                "{said}"
            );
        }
        ComeInResult::Refused(c) => panic!("expected sealed refusal, got {c}"),
    }

    assert_eq!(relay.github_ticket(7).0, 404);
    let fake_ticket = random_text(32);
    match come_in(&relay, &room, &key, ComeInWay::Ticket { ticket: &fake_ticket, github: &good }) {
        ComeInResult::Refused(code) => assert_eq!(code, "auth"),
        ComeInResult::Answered { said, .. } => panic!("expected auth refusal, got {said}"),
    }
    assert!(pc.settings().devices.is_empty());
    pc.dispose();
}

// phone-anywhere.ts:683: a sign-in finished in the browser while this computer was away is known when its line is back,
// and one let go meanwhile is forgotten.
#[test]
fn a_github_sign_in_finished_while_the_line_was_down_is_known_when_it_is_back() {
    let relay = MemoryRelay::with_github(Arc::new(|_, _| {}));
    let (dir, pc, _) = github_pc(&relay);
    let start = pc.github_link().expect("github_link URL");
    let named = |key: &str| {
        start.split_once('?').unwrap().1.split('&').find_map(|pair| pair.strip_prefix(key)?.strip_prefix('=')).unwrap().to_owned()
    };
    pc.dispose();
    assert_eq!(relay.github_linked(&named("room"), &named("link"), 42, "octo").0, 200);
    let again = |expected: Option<&str>| {
        let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
            directory: dir.path().clone(),
            calls: FakeCalls::new(),
            relay: Arc::new(|| "https://relay.test".to_owned()),
            refusal: None,
            changed: None,
            connect: relay.connector(),
            now: None,
            protect_file: Some(Arc::new(|_| Ok(()))),
            retry_ms: Some(Arc::new(|_| 20)),
            away: None,
            hooks: None,
            desk: None,
            notes: None,
            github_user: None,
            computer_name: None,
            mcp: None,
        });
        pc.load();
        until(3_000, || pc.connected() && pc.settings().github_login.as_deref() == expected);
        assert_eq!(pc.settings().github_login.as_deref(), expected);
        pc.dispose();
    };
    again(Some("octo"));
    relay.room.lock().unwrap().github_account = None;
    again(None);
}

// Electron phone-anywhere.ts:825–831 and index.ts:10869–10871:
    // the current room's real GitHub sign-in supplies the sealed-copy owner.
#[test]
fn job217_account_link_is_the_real_signed_in_room_and_never_exposes_a_debug_token() {
    let relay = MemoryRelay::with_github(Arc::new(|_, _| {}));
    let (dir, pc, _) = github_pc(&relay);
    assert!(pc.account_link().is_none(), "pairing alone is not an account");
    let (room, _) = tie_github(&relay, &pc);
    let link = pc.account_link().expect("Github-linked room");
    assert_eq!(link.user, 42);
    assert_eq!(link.login, "octo");
    assert_eq!(link.room, room);
    assert_eq!(pc.account_identity(), Some((room, 42)));
    let held: Value = serde_json::from_slice(&std::fs::read(dir.path().join(PHONE_ANYWHERE_FILE)).unwrap()).unwrap();
    assert!(held["token"].as_str().is_some_and(|token| !token.is_empty() && token == link.token),
        "uses the existing authenticated room token");
    assert!(!format!("{link:?}").contains(&link.token), "account credentials are redacted");
    pc.github_sign_out();
    assert!(pc.account_link().is_none() && pc.account_identity().is_none());
    pc.dispose();
    assert!(pc.account_link().is_none());
    let another_relay = MemoryRelay::with_github(Arc::new(|_, _| {}));
    let (_another, owner, _) = github_pc(&another_relay);
    let _ = tie_github(&another_relay, &owner);
    assert!(owner.account_link().is_some());
    owner.dispose();
    assert!(owner.account_link().is_none(), "a disposed owner never supplies its saved credentials");
}

#[test]
// case: signing out lets the account go: the relay forgets it and gives no more tickets
fn signing_out_lets_the_account_go_the_relay_forgets_it_and_gives_no_more_tickets() {
    let good = format!("gho_{}", "a".repeat(36));
    let forgotten: Arc<Mutex<Vec<(u64, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let forgotten_c = forgotten.clone();
    let relay = MemoryRelay::with_github(Arc::new(move |user, room| {
        forgotten_c.lock().unwrap().push((user, room.to_owned()));
    }));
    let (_dir, pc, _) = github_pc(&relay);
    let (room, key) = tie_github(&relay, &pc);
    let waiting = relay.github_ticket(42).1["ticket"].as_str().unwrap().to_owned();

    assert!(pc.github_sign_out().github_login.is_none());
    assert_eq!(*forgotten.lock().unwrap(), vec![(42, room.clone())]);
    assert_eq!(relay.github_ticket(42).0, 404);

    match come_in(&relay, &room, &key, ComeInWay::Ticket { ticket: &waiting, github: &good }) {
        ComeInResult::Refused(code) => assert_eq!(code, "auth"),
        ComeInResult::Answered { said, .. } => panic!("expected auth refusal, got {said}"),
    }
    pc.dispose();
}

#[test]
// case: Open in your browser makes a code for the full window, which a phone is not shown
fn open_in_your_browser_makes_a_code_for_the_full_window_which_a_phone_is_not_shown() {
    let relay = MemoryRelay::new(None);
    let (_dir, pc, _) = github_pc(&relay);
    let url = pc.desk_code().expect("desk_code URL");
    assert!(url.starts_with("https://relay.test/#p=") && url.ends_with(".d"), "{url}");
    let code = pc.settings().code.expect("desk code in settings");
    assert_eq!(code.url, url);
    assert!(code.desk);

    let parts: Vec<&str> = url.split("#p=").nth(1).unwrap().split('.').collect();
    let (room, pc_key, secret) = (parts[0], parts[1], parts[2]);
    match come_in(&relay, room, pc_key, ComeInWay::Secret(secret)) {
        ComeInResult::Answered { said, .. } => assert_eq!(said["kind"], json!("paired")),
        ComeInResult::Refused(c) => panic!("expected paired, got {c}"),
    }
    until(3_000, || pc.settings().devices.len() == 1);
    assert_eq!(pc.settings().devices[0].desk, Some(true));
    assert!(!pc.settings().devices[0].github);

    // An ordinary code pairs without the full window, as before.
    pc.new_code();
    let plain = pc.settings().code.expect("plain code");
    assert!(!plain.desk);
    let parts2: Vec<&str> = plain.url.split("#p=").nth(1).unwrap().split('.').collect();
    match come_in(&relay, room, pc_key, ComeInWay::Secret(parts2[2])) {
        ComeInResult::Answered { said, .. } => assert_eq!(said["kind"], json!("paired")),
        ComeInResult::Refused(c) => panic!("expected paired, got {c}"),
    }
    until(3_000, || pc.settings().devices.len() == 2);
    assert_eq!(pc.settings().devices[1].desk, None);
    pc.dispose();
}

#[test]
// case: a relay that does not offer GitHub says so, and nothing is opened
fn a_relay_that_does_not_offer_github_says_so_and_nothing_is_opened() {
    let relay = MemoryRelay::new(None);
    let (_dir, pc, _) = github_pc(&relay);
    assert!(pc.github_link().is_none());
    assert_eq!(
        pc.settings().message.as_deref(),
        Some("Locust\u{2019}s relay does not offer signing in with GitHub yet.")
    );
    pc.dispose();
}

#[test]
fn github_link_returns_none_with_not_connected_message_before_relay_connects() {
    let dir = TempDir::new("locust-github-offline");
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: FakeCalls::new(),
        relay: Arc::new(|| "https://relay.test".to_owned()),
        refusal: None,
        changed: None,
        connect: Arc::new(|_| Err("offline".to_owned())),
        now: None,
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: Some(Arc::new(|_| 60_000)),
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: None,
        computer_name: None,
        mcp: None,
    });
    pc.set_enabled(true);
    assert!(!pc.connected());
    assert!(pc.github_link().is_none());
    assert_eq!(
        pc.settings().message.as_deref(),
        Some("Locust is not connected to its relay yet. Try again in a moment.")
    );
    pc.dispose();
}

#[test]
fn a_phone_request_still_works_after_a_panic_under_serial_lock() {
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-serial-lock-panic");
    let calls = FakeCalls::new();
    let panic_once = Arc::new(AtomicBool::new(true));
    let panic_flag = Arc::clone(&panic_once);
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls,
        relay: Arc::new(move || {
            if panic_flag.swap(false, Ordering::SeqCst) {
                panic!("boom under serial_lock");
            }
            "https://relay.test".to_owned()
        }),
        refusal: None,
        changed: None,
        connect: relay.connector(),
        now: None,
        protect_file: Some(Arc::new(|_| Ok(()))),
        retry_ms: Some(Arc::new(|_| 20)),
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: None,
        computer_name: None,
        mcp: None,
    });
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pc.set_enabled(true);
        }))
        .is_err()
    );
    let on = pc.set_enabled(true);
    assert!(on.enabled);
    let url = on.code.as_ref().unwrap().url.clone();
    until(3_000, || pc.settings().connected);
    let phone = pair_phone(&relay, &url, None).unwrap();
    until(3_000, || pc.settings().devices.len() == 1);
    let mut device = PhoneSession::open(&relay, &phone, 0);
    let (state_res, _) = device.ask("/api/state", None);
    assert_eq!(state_res["status"], 200);
    pc.dispose();
}

#[test]
fn a_panicking_note_delivery_never_redelivers_that_note_and_still_collects_later_notes() {
    let relay = MemoryRelay::new(None);
    let mut off = off_with_a_phone(&relay);
    let first_nid = random_text(16);
    let first_note = json!({
        "nid": first_nid,
        "missionId": "m1",
        "text": "First note panics",
        "t": now_ms(),
    });
    off.session.send_note(first_note.clone(), None, "n1");

    let deliver = Arc::new(DeliverFn(
        Box::new(|_, text| {
            if text == "First note panics" {
                panic!("boom delivering note");
            }
            NoteDelivery::Sent
        }),
        Mutex::new(Vec::new()),
    ));
    let pc = make_pc(
        &relay,
        off.dir.path().clone(),
        FakeCalls::new(),
        None,
        None,
        None,
        Some(deliver.clone()),
    );
    pc.load();
    until(800, || deliver.1.lock().unwrap().len() == 1);

    // Even if the relay hands the first note back and a new note arrives, the first is never
    // delivered twice and the later note is still collected.
    off.session.send_note(first_note, None, "n1_dup");
    off.session.send_note(
        json!({ "nid": random_text(16), "missionId": "m1", "text": "Second note lands", "t": now_ms() }),
        None,
        "n2",
    );
    until(800, || deliver.1.lock().unwrap().len() == 2);
    assert_eq!(
        *deliver.1.lock().unwrap(),
        vec![
            ("m1".to_owned(), "First note panics".to_owned()),
            ("m1".to_owned(), "Second note lands".to_owned()),
        ]
    );
    pc.dispose();
}

// A sealed browser frame is the admission boundary, not a serial RPC.
struct DeskBatchFixture {
    relay: MemoryRelay,
    _dir: TempDir,
    pc: PhoneAnywhere,
    line: Arc<Mutex<Option<PhoneAnywhere>>>,
}
impl DeskBatchFixture {
    fn new(handlers: HashMap<String, crate::desk_host::DeskHandler>) -> Self {
        use crate::desk_host::{DeskHelloInfo, DeskHost, DeskHostDeps, DeskSender, DeskWindow, desk_tell_json};
        let relay = MemoryRelay::new(None);
        let dir = TempDir::new("locust-desk-220");
        let line: Arc<Mutex<Option<PhoneAnywhere>>> = Arc::new(Mutex::new(None));
        let told = line.clone();
        let host = Arc::new(DeskHost::new(DeskHostDeps {
            handlers: Arc::new(Mutex::new(handlers)),
            window: Arc::new(|| Some(DeskWindow { destroyed: false, web_contents: DeskSender {
                id: 1, main_frame_id: 1, process_id: 1, destroyed: false,
            }})),
            tell: Arc::new(move |device, items| {
                let items: Vec<Value> = items.iter().map(desk_tell_json).collect();
                told.lock().unwrap().as_ref().is_some_and(|pc| pc.tell_desk(device, &items))
            }),
            cover: Arc::new(|_| {}),
            hello: Arc::new(|| Ok(DeskHelloInfo { version: "1".into(), computer: "Desk".into(), theme: "dark".into() })),
            waiting: Arc::new(Vec::new),
            changed: None,
        }));
        let pc = make_pc(&relay, dir.path().clone(), FakeCalls::new(), None, None, Some(host), None);
        *line.lock().unwrap() = Some(pc.clone());
        pc.set_enabled(true);
        until(30_000, || pc.settings().connected);
        Self { relay, _dir: dir, pc, line }
    }
    fn browser(&self) -> DeskBatchBrowser {
        let phone = pair_phone(&self.relay, &self.pc.desk_code().unwrap(), None).unwrap();
        let session = PhoneSession::open(&self.relay, &phone, 0);
        DeskBatchBrowser { session, nonce: random_text(9), q: 0, heard: Vec::new() }
    }
}
impl Drop for DeskBatchFixture {
    fn drop(&mut self) {
        self.pc.dispose();
        *self.line.lock().unwrap() = None;
    }
}
struct DeskBatchBrowser {
    session: PhoneSession,
    nonce: String,
    q: u64,
    heard: Vec<Value>,
}
impl DeskBatchBrowser {
    fn send(&mut self, items: Vec<Value>) {
        self.q += 1;
        let phone = &self.session.phone;
        let boxed = seal_json(&phone.keys.seal, &json!({
            "v": 1, "kind": "desk", "s": self.nonce, "q": self.q, "t": now_ms(), "items": items,
        }), &aad_of(&phone.room, &phone.device, Direction::DeviceToPc)).unwrap();
        self.session.line.send(json!({ "t": "send", "to": "pc", "n": boxed.n, "c": boxed.c }).to_string()).unwrap();
    }
    fn receive(&mut self, pred: impl Fn(&Value) -> bool) -> Value {
        let phone = &self.session.phone;
        loop {
            if let Some(at) = self.heard.iter().position(&pred) {
                return self.heard.remove(at);
            }
            let f = self.session.reader.next_matching(30_000, |f| f["t"] == "msg").expect("sealed desk reply");
            let value = open_json(&phone.keys.open, f["n"].as_str().unwrap(), f["c"].as_str().unwrap(),
                &aad_of(&phone.room, &phone.device, Direction::PcToDevice)).unwrap();
            assert_eq!(value["kind"], "desk");
            self.heard.extend(value["items"].as_array().unwrap().iter().cloned());
        }
    }
    fn reply(&mut self, id: &str) -> Value { self.receive(|v| v["id"] == id) }
    fn take(&mut self) {
        self.send(vec![json!({"kind":"take","id":"take"})]);
        assert_eq!(self.reply("take")["ok"], true);
    }
}
fn desk_batch_call(id: &str, channel: &str) -> Value {
    json!({"kind":"call","id":id,"channel":channel,"args":"[]"})
}
#[derive(Clone, Default)]
struct DeskBatchGate(Arc<(Mutex<bool>, std::sync::Condvar)>);
impl DeskBatchGate {
    fn wait(&self) {
        let (lock, cv) = &*self.0;
        let (open, _) = cv.wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(30), |open| !*open).unwrap();
        assert!(*open, "held desk handler was not released");
    }
    fn release(&self) {
        let (lock, cv) = &*self.0;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
}
#[test]
fn job220_desk_frame_fast_reads_land_while_history_waits_and_mutations_keep_order() {
    use crate::desk_host::{DeskHandler, DeskValue};
    // The queued action is an ordered one: a Stop goes past the line on purpose (desk_host.rs URGENT).
    let (entered, next) = mpsc::channel();
    let history = DeskBatchGate::default();
    let first = DeskBatchGate::default();
    let quick = DeskBatchGate::default();
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut h = HashMap::<String, DeskHandler>::new();
    let hold = history.clone(); let tx = entered.clone();
    h.insert("mission-history:list".into(), Arc::new(move |_, _| {
        tx.send("history").unwrap(); hold.wait(); Ok(DeskValue::Json(json!("history")))
    }));
    let hold = quick.clone(); let tx = entered.clone();
    h.insert("appearance:get".into(), Arc::new(move |_, _| {
        tx.send("quick").unwrap(); hold.wait(); Ok(DeskValue::Json(json!("quick")))
    }));
    let hold = first.clone(); let tx = entered.clone(); let log = order.clone();
    h.insert("appearance:set".into(), Arc::new(move |_, _| {
        log.lock().unwrap().push("first"); tx.send("first").unwrap();
        hold.wait(); log.lock().unwrap().push("finished first"); Ok(DeskValue::Json(json!(true)))
    }));
    let log = order.clone();
    h.insert("folder:switch".into(), Arc::new(move |_, _| {
        log.lock().unwrap().push("second"); Ok(DeskValue::Json(json!(true)))
    }));
    let f = DeskBatchFixture::new(h);
    let mut b = f.browser();
    b.take();
    b.send(vec![desk_batch_call("slow", "mission-history:list"),
        desk_batch_call("first", "appearance:set"), desk_batch_call("second", "folder:switch"),
        desk_batch_call("fast", "appearance:get")]);
    let mut seen = (0..3).map(|_| next.recv_timeout(Duration::from_secs(30)).unwrap()).collect::<Vec<_>>();
    seen.sort_unstable();
    assert_eq!(seen, ["first","history","quick"]);
    // A following hello has answered; the original sealed frame is no longer being handled.
    b.send(vec![json!({"kind":"hello","id":"probe"})]);
    assert_eq!(b.reply("probe")["ok"], true);
    quick.release();
    assert_eq!(b.reply("fast")["value"], "\"quick\"");
    assert_eq!(*order.lock().unwrap(), ["first"]);
    // A settings mutation, not just a Send, is admitted only once even if its answer is lost.
    b.send(vec![desk_batch_call("first", "appearance:set")]);
    assert_eq!(b.reply("first")["ok"], false);
    first.release(); history.release();
    assert_eq!(b.reply("first")["ok"], true);
    assert_eq!(b.reply("second")["ok"], true);
    assert_eq!(b.reply("slow")["ok"], true);
    assert_eq!(*order.lock().unwrap(), ["first","finished first","second"]);
}
#[test]
fn job220_desk_frame_reuses_four_bounded_read_workers() {
    use crate::desk_host::{DeskHandler, DeskValue};
    let gate = DeskBatchGate::default();
    let hold = gate.clone();
    let (tx, rx) = mpsc::channel();
    let mut h = HashMap::<String, DeskHandler>::new();
    h.insert("mission-history:list".into(), Arc::new(move |_, _| {
        tx.send(std::thread::current().id()).unwrap(); hold.wait(); Ok(DeskValue::Json(json!(true)))
    }));
    let f = DeskBatchFixture::new(h);
    let mut b = f.browser();
    b.take();
    b.send((0..12).map(|i| desk_batch_call(&format!("read{i}"), "mission-history:list")).collect());
    let mut threads = std::collections::HashSet::new();
    for _ in 0..4 { assert!(threads.insert(rx.recv_timeout(Duration::from_secs(30)).unwrap())); }
    gate.release();
    for _ in 4..12 { threads.insert(rx.recv_timeout(Duration::from_secs(30)).unwrap()); }
    for i in 0..12 { assert_eq!(b.reply(&format!("read{i}"))["ok"], true); }
    assert_eq!(threads.len(), 4);
    b.send(vec![desk_batch_call("later", "mission-history:list")]);
    assert_eq!(b.reply("later")["ok"], true);
    assert!(threads.contains(&rx.recv_timeout(Duration::from_secs(30)).unwrap()));
}
#[test]
fn job220_desk_replaced_browser_drops_old_read_and_queued_action() {
    use crate::desk_host::{DeskHandler, DeskValue};
    // The queued action is an ordered one: a Stop goes past the line on purpose (desk_host.rs URGENT).
    let gate = DeskBatchGate::default();
    let barrier = DeskBatchGate::default();
    let (tx, rx) = mpsc::channel();
    let mut h = HashMap::<String, DeskHandler>::new();
    let hold = gate.clone(); let entered = tx.clone();
    h.insert("mission-history:list".into(), Arc::new(move |_, _| {
        entered.send("read").unwrap(); hold.wait(); Ok(DeskValue::Json(json!("old")))
    }));
    let hold = gate.clone(); let entered = tx.clone();
    h.insert("appearance:set".into(), Arc::new(move |_, _| {
        entered.send("first").unwrap(); hold.wait(); Ok(DeskValue::Json(json!(true)))
    }));
    let n = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = n.clone();
    h.insert("folder:switch".into(), Arc::new(move |_, _| {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst); Ok(DeskValue::Json(json!(true)))
    }));
    let hold = barrier.clone(); let entered = tx.clone();
    h.insert("appearance:get".into(), Arc::new(move |_, _| {
        entered.send("barrier").unwrap(); hold.wait(); Ok(DeskValue::Json(json!(true)))
    }));
    let f = DeskBatchFixture::new(h);
    let mut old = f.browser(); old.take();
    let mut new = f.browser();
    old.send(vec![desk_batch_call("oldread","mission-history:list"), desk_batch_call("oldfirst","appearance:set"),
        desk_batch_call("oldsecond","folder:switch")]);
    let mut seen = vec![rx.recv_timeout(Duration::from_secs(30)).unwrap(), rx.recv_timeout(Duration::from_secs(30)).unwrap()];
    seen.sort_unstable(); assert_eq!(seen, ["first","read"]);
    new.take();
    assert_eq!(old.receive(|v| v["kind"]=="taken")["by"], "browser");
    gate.release();
    new.send(vec![desk_batch_call("newaction","folder:switch")]);
    assert_eq!(new.reply("newaction")["ok"], true);
    new.send((0..4).map(|i| desk_batch_call(&format!("barrier{i}"),"appearance:get")).collect());
    // Every read worker has moved onto the barrier: the previous history reply has completed.
    for _ in 0..4 { assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(), "barrier"); }
    barrier.release();
    for i in 0..4 { assert_eq!(new.reply(&format!("barrier{i}"))["ok"], true); }
    assert_eq!(n.load(std::sync::atomic::Ordering::SeqCst),1);
    old.send(vec![json!({"kind":"hello","id":"after"})]);
    assert_eq!(old.reply("after")["ok"],true);
    assert!(old.heard.iter().all(|v| !matches!(v["id"].as_str(), Some("oldread" | "oldfirst" | "oldsecond"))), "{:?}",old.heard);
}

#[test]
fn job220_desk_forgotten_link_cannot_deliver_old_response_after_retake() {
    use crate::desk_host::{DeskHandler, DeskValue};
    let gate = DeskBatchGate::default();
    let probe = DeskBatchGate::default();
    let (tx, rx) = mpsc::channel();
    let mut h = HashMap::<String, DeskHandler>::new();
    let hold = gate.clone(); let entered = tx.clone();
    h.insert("mission-history:list".into(), Arc::new(move |_, _| {
        entered.send("old").unwrap(); hold.wait(); Ok(DeskValue::Json(json!("old")))
    }));
    let hold = probe.clone();
    h.insert("appearance:get".into(), Arc::new(move |_, _| {
        tx.send("probe").unwrap(); hold.wait(); Ok(DeskValue::Json(json!(true)))
    }));
    let f = DeskBatchFixture::new(h);
    let mut b = f.browser(); b.take();
    b.send(vec![desk_batch_call("old1","mission-history:list"),desk_batch_call("old2","mission-history:list")]);
    for _ in 0..2 { assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(),"old"); }
    let device = b.session.phone.device.clone();
    f.pc.set_desk(&device,false);
    assert_eq!(b.receive(|v|v["kind"]=="taken")["by"],"computer");
    f.pc.set_desk(&device,true);
    b.take();
    gate.release();
    b.send((0..4).map(|i| desk_batch_call(&format!("probe{i}"),"appearance:get")).collect());
    for _ in 0..4 { assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(),"probe"); }
    probe.release();
    for i in 0..4 { assert_eq!(b.reply(&format!("probe{i}"))["ok"],true); }
    assert!(b.heard.iter().all(|v| !matches!(v["id"].as_str(),Some("old1" | "old2"))),"{:?}",b.heard);
}

#[test]
fn job220_desk_single_slow_call_leaves_next_sealed_frame_free() {
    use crate::desk_host::{DeskHandler,DeskValue};
    let gate=DeskBatchGate::default();
    let hold=gate.clone();
    let (entered,waiting)=mpsc::channel();
    let mut h=HashMap::<String,DeskHandler>::new();
    h.insert("mission-history:list".into(),Arc::new(move |_,_| {
        entered.send(()).unwrap(); hold.wait(); Ok(DeskValue::Json(json!("history")))
    }));
    h.insert("appearance:get".into(),Arc::new(|_,_|Ok(DeskValue::Json(json!("quick")))));
    let f=DeskBatchFixture::new(h);
    let mut b=f.browser(); b.take();
    b.send(vec![desk_batch_call("slow","mission-history:list")]);
    waiting.recv_timeout(Duration::from_secs(30)).unwrap();
    b.send(vec![desk_batch_call("quick","appearance:get")]);
    assert_eq!(b.reply("quick")["value"],"\"quick\"");
    gate.release();
    assert_eq!(b.reply("slow")["value"],"\"history\"");
}

#[test]
fn job256_f503_removal_while_disconnected_is_kept_until_the_relay_has_confirmed_it() {
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-pending-removal-256");
    let open = Arc::new(AtomicBool::new(true));
    let make = || {
        let open = open.clone();
        let fake = relay.clone();
        PhoneAnywhere::new(PhoneAnywhereOptions {
            directory: dir.path().clone(), calls: FakeCalls::new(),
            relay: Arc::new(|| "https://relay.test".to_owned()), refusal: None, changed: None,
            connect: Arc::new(move |_| if open.load(Ordering::SeqCst) {
                Ok(fake.connect_line() as Arc<dyn RelaySocket>)
            } else { Err("offline".into()) }),
            now: None, protect_file: Some(Arc::new(|_| Ok(()))), retry_ms: Some(Arc::new(|_| 20)),
            away: None, hooks: None, desk: None, notes: None, github_user: None, computer_name: None, mcp: None,
        })
    };
    let first = make();
    let on = first.set_enabled(true);
    relay.wait_for_pairing_offer();
    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    until(3_000, || first.settings().devices.len() == 1);
    open.store(false, Ordering::SeqCst);
    relay.drop_all();
    until(3_000, || !first.connected());
    assert!(first.remove(&phone.device).devices.is_empty());
    let disk: Value = serde_json::from_slice(&std::fs::read(dir.path().join(PHONE_ANYWHERE_FILE)).unwrap()).unwrap();
    assert_eq!(disk["pendingRemovals"], json!([phone.device]), "the removal must survive process exit before relay confirmation");
    assert!(relay.room.lock().unwrap().devices.contains_key(&phone.device));
    first.dispose();
    let reopened = make();
    reopened.load();
    assert!(reopened.settings().devices.is_empty());
    open.store(true, Ordering::SeqCst);
    until(3_000, || !relay.room.lock().unwrap().devices.contains_key(&phone.device));
    until(3_000, || {
        let disk: Value = serde_json::from_slice(&std::fs::read(dir.path().join(PHONE_ANYWHERE_FILE)).unwrap()).unwrap();
        disk.get("pendingRemovals").is_none()
    });
    assert!(reopened.settings().devices.is_empty());
    reopened.dispose();
}

#[test]
fn job256_f503_before_a_removal_receipt_away_alerts_pause_and_a_failed_write_sends_nothing() {
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-held-removal-256");
    let failing = Arc::new(AtomicBool::new(false));
    let fail_write = failing.clone();
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(), calls: FakeCalls::new(),
        relay: Arc::new(|| "https://relay.test".to_owned()), refusal: None, changed: None,
        connect: relay.connector(), now: None,
        protect_file: Some(Arc::new(move |_| if fail_write.load(Ordering::SeqCst) { Err("made-up write failure".into()) } else { Ok(()) })),
        retry_ms: Some(Arc::new(|_| 20)), away: None, hooks: None, desk: None, notes: None,
        github_user: None, computer_name: None, mcp: None,
    });
    let on = pc.set_enabled(true);
    relay.wait_for_pairing_offer();
    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    until(3_000, || pc.settings().devices.len() == 1);
    failing.store(true, Ordering::SeqCst);
    let held = pc.remove(&phone.device);
    assert!(held.devices.is_empty());
    assert!(held.message.as_deref().is_some_and(|words| words.contains("could not be saved")));
    assert!(relay.room.lock().unwrap().devices.contains_key(&phone.device), "no relay removal before the disk write");
    assert!(!pc.keep_away_alerts(), "while removal is not confirmed no away alert is republished");
    failing.store(false, Ordering::SeqCst);
    let (gate, wait) = mpsc::channel();
    relay.room.lock().unwrap().hold_remove_ack = Some(gate);
    let pc2 = pc.clone();
    let id = phone.device.clone();
    let worker = std::thread::spawn(move || pc2.remove(&id));
    let (peer, id) = wait.recv_timeout(Duration::from_secs(3)).expect("retry reached the relay");
    let disk: Value = serde_json::from_slice(&std::fs::read(dir.path().join(PHONE_ANYWHERE_FILE)).unwrap()).unwrap();
    assert_eq!(disk["pendingRemovals"], json!([phone.device]), "an answer not received is not an answer");
    assert!(!pc.keep_away_alerts());
    relay.room.lock().unwrap().send_done(peer, "remove", id);
    assert!(worker.join().unwrap().devices.is_empty());
    assert!(pc.keep_away_alerts());
    pc.dispose();
}

#[test]
fn job256_s1_archive_refuses_an_existing_name_and_a_changed_damaged_record() {
    let root = TempDir::new("locust-phone-archive-256");
    let store = crate::store::Store::new(root.path().join("native"), root.path().join("electron")).unwrap();
    std::fs::create_dir_all(store.root()).unwrap();
    let marker = store.root().join(PHONE_ANYWHERE_FILE);
    let old = b"{broken original";
    std::fs::write(&marker, old).unwrap();
    let SavedPhoneReceipt::Damaged(reviewed) = probe_saved_phone(&store) else { panic!("the bytes are damaged"); };
    let target = format!("{PHONE_ANYWHERE_FILE}.damaged-fixture");
    let kept = store.root().join(&target);
    std::fs::write(&kept, b"earlier preserved bytes").unwrap();
    assert!(matches!(set_aside_damaged_phone_named(&store, reviewed, &target), Err(PhoneArchiveError::Unchanged)));
    assert!(std::fs::read(&marker).unwrap() == old);
    assert!(std::fs::read(&kept).unwrap() == b"earlier preserved bytes");
    let changed = b"{different damaged record";
    std::fs::write(&marker, changed).unwrap();
    let fresh = format!("{PHONE_ANYWHERE_FILE}.damaged-other-fixture");
    assert!(matches!(set_aside_damaged_phone_named(&store, reviewed, &fresh), Err(PhoneArchiveError::Unchanged)));
    assert!(std::fs::read(&marker).unwrap() == changed);
    assert!(!store.root().join(fresh).exists());
}

#[cfg(windows)]
#[test]
fn job256_s1_archive_held_by_another_program_is_refused_and_unknown_receipt_is_not_repeated() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = TempDir::new("locust-phone-archive-win-256");
    let store = crate::store::Store::new(root.path().join("native"), root.path().join("electron")).unwrap();
    std::fs::create_dir_all(store.root()).unwrap();
    let marker = store.root().join(PHONE_ANYWHERE_FILE);
    let bytes = b"{damaged sample";
    std::fs::write(&marker, bytes).unwrap();
    let SavedPhoneReceipt::Damaged(reviewed) = probe_saved_phone(&store) else { panic!("the bytes are damaged"); };
    let target = format!("{PHONE_ANYWHERE_FILE}.damaged-fixture");
    let sharing = std::fs::OpenOptions::new().read(true).share_mode(1).open(&marker).unwrap();
    assert!(matches!(set_aside_damaged_phone_named(&store, reviewed, &target), Err(PhoneArchiveError::Unchanged)));
    assert!(std::fs::read(&marker).unwrap() == bytes);
    assert!(!store.root().join(&target).exists());
    drop(sharing);
    crate::store_windows::after_published_for_test(|| Err(std::io::Error::other("made-up receipt failure")));
    assert!(matches!(set_aside_damaged_phone_named(&store, reviewed, &target), Err(PhoneArchiveError::Unknown)));
    assert!(!marker.exists());
    assert!(std::fs::read(store.root().join(target)).unwrap() == bytes);
}

// case: never sends one twice, even when the relay hands the same note back after a restart
#[test]
fn never_sends_a_note_twice_when_the_relay_hands_it_back_after_a_restart_and_writes_it_down_before_it_sends() {
    let relay = MemoryRelay::new(None);
    let mut off = off_with_a_phone(&relay);
    let nid = random_text(16);
    let same = json!({ "nid": nid, "missionId": "m1", "text": "Once only", "t": now_ms() });
    off.session.send_note(same.clone(), None, "n1");

    let file = off.dir.path().join(PHONE_ANYWHERE_FILE);
    let written_first = Arc::new(AtomicBool::new(false));
    let seen = written_first.clone();
    let (file_c, nid_c) = (file.clone(), nid.clone());
    let deliver = Arc::new(DeliverFn(
        Box::new(move |_, _| {
            // Asserting here would be swallowed: the product takes a panic in delivery for "unsure".
            seen.store(std::fs::read_to_string(&file_c).is_ok_and(|t| t.contains(&nid_c)), Ordering::SeqCst);
            NoteDelivery::Sent
        }),
        Mutex::new(Vec::new()),
    ));
    let pc = make_pc(&relay, off.dir.path().clone(), FakeCalls::new(), None, None, None, Some(deliver.clone()));
    pc.load();
    let mut ask_n = 1;
    until(3_000, || {
        ask_n += 1;
        off.session.my_notes(&format!("chk{ask_n}")).is_empty()
    });
    assert_eq!(deliver.1.lock().unwrap().len(), 1);
    assert!(written_first.load(Ordering::SeqCst), "delivered before it was written down");
    pc.dispose();
    until(3_000, || relay.room.lock().unwrap().pc_peer_id(None).is_none());

    // The relay hands the same note back to a Locust started again from the same folder.
    off.session.send_note(same, None, "n2");
    let again = make_pc(&relay, off.dir.path().clone(), FakeCalls::new(), None, None, None, Some(deliver.clone()));
    again.load();
    until(3_000, || {
        ask_n += 1;
        off.session.my_notes(&format!("chk{ask_n}")).is_empty()
    });
    again.dispose();
    assert_eq!(deliver.1.lock().unwrap().len(), 1, "sent again after a restart");
}

#[test]
// case: a removed phone stays removed after a restart
fn a_removed_phone_is_gone_from_the_file_at_once_and_does_not_come_back_after_a_restart() {
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-remove-kept");
    let pc = make_pc(&relay, dir.path().clone(), FakeCalls::new(), None, None, None, None);
    let on = pc.set_enabled(true);
    until(3_000, || pc.settings().connected);
    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    until(3_000, || pc.settings().devices.len() == 1);
    assert!(std::fs::read_to_string(dir.path().join(PHONE_ANYWHERE_FILE)).unwrap().contains(&phone.device));

    pc.remove(&phone.device);
    let saved = std::fs::read_to_string(dir.path().join(PHONE_ANYWHERE_FILE)).unwrap();
    assert!(!saved.contains(&phone.device), "the removed phone and its keys are still on disk");
    pc.dispose();

    let again = make_pc(&relay, dir.path().clone(), FakeCalls::new(), None, None, None, None);
    assert!(again.load().devices.is_empty());
    again.dispose();
}

#[cfg(unix)]
#[test]
// case: keeps the phone link's file readable by this user alone
fn keeps_the_phone_links_file_readable_by_this_user_alone_with_no_other_protection() {
    use std::os::unix::fs::PermissionsExt;
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-phone-mode");
    // The window gives no protect_file of its own, so the file's own mode is all there is.
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(),
        calls: FakeCalls::new(),
        relay: Arc::new(|| "https://relay.test".to_owned()),
        refusal: None,
        changed: None,
        connect: relay.connector(),
        now: None,
        protect_file: None,
        retry_ms: Some(Arc::new(|_| 20)),
        away: None,
        hooks: None,
        desk: None,
        notes: None,
        github_user: None,
        computer_name: None,
        mcp: None,
    });
    pc.set_enabled(true);
    let file = dir.path().join(PHONE_ANYWHERE_FILE);
    assert!(file.exists());
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    pc.dispose();
}

#[test]
// case: does nothing a phone asks, and takes no frame, when its clock is far from this computer's
fn does_nothing_a_phone_asks_and_takes_no_frame_when_its_clock_is_far_from_this_computers() {
    struct RecordDesk(Mutex<Vec<Value>>);
    impl DeskCallbacks for RecordDesk {
        fn frame(&self, _device: &str, asks: Vec<Value>) {
            self.0.lock().unwrap().extend(asks);
        }
        fn forget(&self, _device: &str) {}
    }
    let relay = MemoryRelay::new(None);
    let dir = TempDir::new("locust-skew");
    let calls = FakeCalls::new();
    let desk = Arc::new(RecordDesk(Mutex::new(Vec::new())));
    let pc = make_pc(&relay, dir.path().clone(), calls.clone(), None, None, Some(desk.clone()), None);
    let on = pc.set_enabled(true);
    until(3_000, || pc.settings().connected);
    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    let mut device = PhoneSession::open(&relay, &phone, 0);
    // A moment in 1970: as far from this computer's clock as a request can be.
    let long_ago = 1i64;
    let sealed = |payload: Value| {
        let boxed = seal_json(&phone.keys.seal, &payload, &aad_of(&phone.room, &phone.device, Direction::DeviceToPc)).unwrap();
        json!({ "t": "send", "to": "pc", "n": boxed.n, "c": boxed.c }).to_string()
    };

    let stale = json!({ "v": 1, "kind": "req", "id": "old", "seq": 1, "t": long_ago, "path": "/api/send",
        "body": { "missionId": "m1", "text": "From a wrong clock" } });
    device.line.send(sealed(stale)).unwrap();
    let ans = device.reader.next_matching(3_000, |f| f.get("t").and_then(Value::as_str) == Some("msg")).expect("an answer");
    let said = open_json(&phone.keys.open, ans["n"].as_str().unwrap(), ans["c"].as_str().unwrap(),
        &aad_of(&phone.room, &phone.device, Direction::PcToDevice)).unwrap();
    assert_eq!(said["id"], "old");
    assert_eq!(said["status"], 400, "{said}");
    assert!(said["data"]["message"].as_str().unwrap_or_default().contains("clock"), "{said}");
    // The same phone, with its clock right, is heard.
    device.seq = 1;
    assert_eq!(device.ask("/api/send", Some(json!({ "missionId": "m1", "text": "Now" }))).0["status"], 200);

    assert_eq!(pc.set_desk(&phone.device, true).devices[0].desk, Some(true));
    let session = random_text(9);
    device.line.send(sealed(json!({ "v": 1, "kind": "desk", "s": session, "q": 1, "t": long_ago,
        "items": [{ "kind": "hello", "id": "stale" }] }))).unwrap();
    let frame = sealed(json!({ "v": 1, "kind": "desk", "s": session, "q": 2, "t": now_ms(), "items": [{ "kind": "hello", "id": "fresh" }] }));
    device.line.send(frame).unwrap();
    until(3_000, || !desk.0.lock().unwrap().is_empty());
    pc.dispose();
    assert_eq!(*desk.0.lock().unwrap(), vec![json!({ "kind": "hello", "id": "fresh" })]);
    assert_eq!(*calls.sent.lock().unwrap(), vec![("m1".to_owned(), "Now".to_owned())]);
}

#[test]
fn job257_f506_an_alert_raised_while_reconnecting_reaches_the_same_paired_phone_once() {
    let pushed = Arc::new(AtomicUsize::new(0));
    let count = pushed.clone();
    let relay = MemoryRelay::new(Some(Arc::new(move |_,_| {
        count.fetch_add(1,Ordering::SeqCst); 201
    })));
    let dir = TempDir::new("locust-reconnect-alert-257");
    let open = Arc::new(AtomicBool::new(true));
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(), calls: FakeCalls::new(),
        relay: Arc::new(|| "https://relay.test".to_owned()), refusal: None, changed: None,
        connect: {
            let open = open.clone(); let fake = relay.clone();
            Arc::new(move |_| if open.load(Ordering::SeqCst) {
                Ok(fake.connect_line() as Arc<dyn RelaySocket>)
            } else { Err("offline".into()) })
        },
        now: None, protect_file: Some(Arc::new(|_| Ok(()))), retry_ms: Some(Arc::new(|_| 20)),
        away: None, hooks: None, desk: None, notes: None, github_user: None, computer_name: None, mcp: None,
    });
    let on = pc.set_enabled(true);
    relay.wait_for_pairing_offer();
    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    let mut device = PhoneSession::open(&relay, &phone, 0);
    let receiver = p256_generate_keypair();
    let auth = random_bytes(16);
    assert_eq!(device.ask("/api/alerts",Some(json!({
        "endpoint":"https://fcm.googleapis.com/fcm/send/fixture-alert",
        "p256dh":to_base64url(&receiver.public_key),"auth":to_base64url(&auth)
    }))).0["status"],200);
    until(3_000, || pc.settings().devices.first().is_some_and(|d|d.alerts));
    device.line.close();
    open.store(false, Ordering::SeqCst);
    relay.drop_all();
    until(3_000, || !pc.connected());
    let alert=PhoneAlert {kind:AlertKind::Approval,title:"Fixture needs your approval".into(),
        body:"The turn is paused until you answer.".into(),tag:"waiting".into(),approval_id:None,who:None};
    assert_eq!(pc.alert(&alert),0,"no relay push has been attempted");
    assert_eq!(pushed.load(Ordering::SeqCst),0);
    open.store(true,Ordering::SeqCst);
    until(3_000,||pc.connected());
    until(3_000,||pushed.load(Ordering::SeqCst)==1);
    open.store(false,Ordering::SeqCst);
    relay.drop_all();
    until(3_000,||!pc.connected());
    open.store(true,Ordering::SeqCst);
    until(3_000,||pc.connected());
    assert_eq!(pushed.load(Ordering::SeqCst),1,"no replay on another reconnect");
    open.store(false,Ordering::SeqCst);
    relay.drop_all();
    until(3_000,||!pc.connected());
    assert_eq!(pc.alert(&alert),0);
    assert!(pc.remove(&phone.device).devices.is_empty());
    open.store(true,Ordering::SeqCst);
    until(3_000,||pc.connected());
    until(3_000,||!relay.room.lock().unwrap().devices.contains_key(&phone.device));
    pc.dispose();
    assert_eq!(pushed.load(Ordering::SeqCst),1,"a removed registration cannot receive a held buzz");
}

#[test]
fn alerts_held_while_the_relay_is_away_are_kept_to_the_newest_thirty_two() {
    let pushed = Arc::new(AtomicUsize::new(0));
    let count = pushed.clone();
    let bodies: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let bodies_cb = bodies.clone();
    let relay = MemoryRelay::new(Some(Arc::new(move |_,body| {
        bodies_cb.lock().unwrap().push(body.to_owned());
        count.fetch_add(1,Ordering::SeqCst); 201
    })));
    let dir = TempDir::new("locust-held-alerts-bound");
    let open = Arc::new(AtomicBool::new(true));
    let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir.path().clone(), calls: FakeCalls::new(),
        relay: Arc::new(|| "https://relay.test".to_owned()), refusal: None, changed: None,
        connect: {
            let open = open.clone(); let fake = relay.clone();
            Arc::new(move |_| if open.load(Ordering::SeqCst) {
                Ok(fake.connect_line() as Arc<dyn RelaySocket>)
            } else { Err("offline".into()) })
        },
        now: None, protect_file: Some(Arc::new(|_| Ok(()))), retry_ms: Some(Arc::new(|_| 20)),
        away: None, hooks: None, desk: None, notes: None, github_user: None, computer_name: None, mcp: None,
    });
    let on = pc.set_enabled(true);
    relay.wait_for_pairing_offer();
    let phone = pair_phone(&relay, &on.code.unwrap().url, None).unwrap();
    let mut device = PhoneSession::open(&relay, &phone, 0);
    let receiver = p256_generate_keypair();
    let auth = random_bytes(16);
    assert_eq!(device.ask("/api/alerts",Some(json!({
        "endpoint":"https://fcm.googleapis.com/fcm/send/fixture-alert",
        "p256dh":to_base64url(&receiver.public_key),"auth":to_base64url(&auth)
    }))).0["status"],200);
    until(3_000, || pc.settings().devices.first().is_some_and(|d|d.alerts));
    device.line.close();
    open.store(false, Ordering::SeqCst);
    relay.drop_all();
    until(3_000, || !pc.connected());
    // A long time away: many more alerts than are kept.
    for n in 0..40 {
        let alert=PhoneAlert {kind:AlertKind::Approval,title:format!("Fixture alert {n}"),
            body:"The turn is paused until you answer.".into(),tag:format!("waiting-{n}"),approval_id:None,who:None};
        assert_eq!(pc.alert(&alert),0);
    }
    open.store(true,Ordering::SeqCst);
    until(3_000,||pc.connected());
    until(3_000,||pushed.load(Ordering::SeqCst)>=32);
    std::thread::sleep(std::time::Duration::from_millis(500));
    pc.dispose();
    assert_eq!(pushed.load(Ordering::SeqCst),32,"only the newest thirty-two are kept");
    let titles: std::collections::HashSet<String> = bodies
        .lock()
        .unwrap()
        .iter()
        .map(|body| {
            let opened: Value = serde_json::from_str(
                &open_push(&from_base64url(body).unwrap(), &receiver, &auth).unwrap(),
            )
            .unwrap();
            opened["title"].as_str().unwrap().to_owned()
        })
        .collect();
    let expected: std::collections::HashSet<String> =
        (8..40).map(|n| format!("Fixture alert {n}")).collect();
    assert_eq!(titles, expected, "must keep the newest 32 alerts (8..40), not the oldest");
}
