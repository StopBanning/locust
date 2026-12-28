//! A paired browser's transient stream. The ledger remains the authority.
//! Electron main/desk-host.ts:80–99,153–160: only the holding browser is
//! told, in order; a failed send does not replay the batch. Browser opening
//! from its saved snapshot reloads from history (desk-remote.ts:226–245).
//! The initial history cut prevents a fragment already in that answer from
//! becoming a second append (recoverLiveRuns.ts:24–34, messageFragments.ts).
//! A watcher exists only while there is a browser. A writer never waits on
//! a socket or a slow browser, and this module never rereads a transcript.

use crate::desk_host::DeskValue;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError}},
};

const FEED_ITEMS: usize = 32;
const PENDING_ITEMS: usize = 512;
const PENDING_BYTES: usize = 4 * 1024 * 1024;
const MISSION_FLOORS: usize = 4_096;
const READ_AGAIN: &str = "Locust could not keep up with the live reply. Open the conversation again to read what was recorded.";
const READY: &str = "{\"deskEvents\":\"ready\"}";
const UPDATE_BYTES: u64 = 1024 * 1024;

/// Per-holding-page fence. On a fresh Take the renderer asks history; the
/// host remembers exactly what the answer included, not the later file
/// length. This is essential because a history event keeps the FIRST
/// fragment's sequence even when it includes many later fragments.
#[derive(Default)]
pub struct Delivery {
    device: Option<String>,
    ready: bool,
    lost: bool,
    pending: VecDeque<Value>,
    bytes: usize,
    floors: HashMap<String,u64>,
    summaries: HashSet<String>,
    /// The last held word let go of for each conversation nobody had opened: a read must reach it to be whole.
    dropped: HashMap<String,u64>,
}

impl Delivery {
    pub fn take(&mut self, device: Option<&str>) {
        *self = Self { device: device.map(str::to_owned), ..Self::default() };
    }

    pub fn lose(&mut self) {
        self.pending.clear();
        self.bytes = 0;
        self.lost = true;
    }

    fn identity(update:&Value) -> Option<(&str,u64)> {
        if update["kind"] != "event" { return None; }
        let mission=update["missionId"].as_str().filter(|id|crate::ledger::safe_id(id))?;
        if update["event"]["missionId"] != mission || update["event"]["runId"] != update["runId"] {
            return None;
        }
        Some((mission,update["event"]["sequence"].as_u64()?))
    }

    pub fn event(&mut self, update:Value)->Option<Value> {
        if self.device.is_none() || self.lost { return None; }
        let (id,seq)=Self::identity(&update)?;
        if !self.ready || self.summaries.contains(id) {
            let n=update.to_string().len();
            if self.pending.len() >= PENDING_ITEMS || self.bytes.saturating_add(n)>PENDING_BYTES {
                if !self.ready {
                    self.lose();
                    return None;
                }
                // Once ready, only conversations sent without their events are held. Their words are in the record and
                // are read when one is opened, so these are let go of and every other reply keeps coming.
                for held in std::mem::take(&mut self.pending).iter().chain([&update]) {
                    if let Some((id,seq))=Self::identity(held) {
                        let last=self.dropped.entry(id.to_owned()).or_default();
                        *last=(*last).max(seq);
                    }
                }
                self.bytes=0;
                return None;
            }
            self.bytes+=n;
            self.pending.push_back(update);
            return None;
        }
        self.after_cut(id.to_owned(),seq,update)
    }

    fn after_cut(&mut self, id:String, seq:u64, update:Value)->Option<Value> {
        if self.summaries.contains(&id) { return None; }
        if let Some(floor)=self.floors.get_mut(&id) {
            if seq <= *floor { return None; }
            *floor=seq;
        } else {
            if self.floors.len()>=MISSION_FLOORS {
                self.lose();
                return None;
            }
            self.floors.insert(id,seq);
        }
        Some(update)
    }

    /// Called under the same queue lock that enqueues the history answer.
    /// Queue that answer FIRST, then these events. A stale read cannot move
    /// a new page's cut. An identity-only row is not a full transcript.
    pub fn history(&mut self,device:&str,channel:&str,answer:&DeskValue)->Result<Vec<Value>,String> {
        if self.device.as_deref()!=Some(device) {return Ok(Vec::new());}
        let DeskValue::Json(answer)=answer else{return Ok(Vec::new());};
        if answer["ok"]!=true {return Ok(Vec::new());}
        // The record is whole even when the live feed was not, so it is always read. Live words start at the next Take.
        if self.lost {return Ok(Vec::new());}
        if channel=="mission-history:read" {
            if let Some(id)=answer["data"]["mission"]["missionId"].as_str()
                && let Some(seq)=answer["data"]["mission"]["eventCount"].as_u64()
                && self.dropped.get(id).is_none_or(|last|*last<=seq)
                && self.summaries.remove(id) {
                self.dropped.remove(id);
                self.floors.insert(id.to_owned(),seq);
                let pending=std::mem::take(&mut self.pending);
                self.bytes=0;
                let mut after=Vec::new();
                for update in pending {
                    if let Some(update)=self.event(update){after.push(update);}
                }
                if self.lost {return Ok(Vec::new());}
                return Ok(after);
            }
            return Ok(Vec::new());
        }
        if self.ready || channel!="mission-history:list" {return Ok(Vec::new());}
        let rows=answer["data"]["missions"].as_array().ok_or(READ_AGAIN)?;
        if rows.len()>MISSION_FLOORS {self.lose();return Err(READ_AGAIN.into());}
        for row in rows {
            let Some(id)=row["missionId"].as_str().filter(|id|crate::ledger::safe_id(id)) else {self.lose();return Err(READ_AGAIN.into());};
            if row["digest"].is_string() {
                let Some(seq)=row["eventCount"].as_u64() else {self.lose();return Err(READ_AGAIN.into());};
                self.floors.insert(id.to_owned(),seq);
            } else {
                self.summaries.insert(id.to_owned());
            }
        }
        self.ready=true;
        self.bytes=0;
        let pending=std::mem::take(&mut self.pending);
        let mut after=Vec::new();
        for update in pending {
            if let Some(update)=self.event(update){after.push(update);}
        }
        if self.lost {return Ok(Vec::new());}
        Ok(after)
    }
}

#[derive(Clone)]
struct Subscriber {
    id:u128,
    out:SyncSender<Value>,
    lost:Arc<AtomicBool>,
}
static FEEDS:LazyLock<Mutex<HashMap<PathBuf,Vec<Subscriber>>>>=LazyLock::new(Mutex::default);

struct Registration {
    root:PathBuf,
    id:u128,
    lost:Arc<AtomicBool>,
}
impl Drop for Registration {
    fn drop(&mut self) {
        let mut held=crate::invariants::lock(&FEEDS);
        if let Some(subscribers)=held.get_mut(&self.root) {
            subscribers.retain(|s|s.id!=self.id);
            if subscribers.is_empty(){held.remove(&self.root);}
        }
    }
}
fn subscribe(root:&Path)->(Registration,Receiver<Value>) {
    let (out,rx)=mpsc::sync_channel(FEED_ITEMS);
    let id=crate::invariants::unique_nanos();
    let lost=Arc::new(AtomicBool::new(false));
    crate::invariants::lock(&FEEDS).entry(root.to_owned()).or_default().push(Subscriber{id,out,lost:lost.clone()});
    (Registration{root:root.to_owned(),id,lost},rx)
}

/// The mounted fake-relay witness counts its actual, profile-scoped
/// event registration; a previously held browser leaves no sender.
#[cfg(any(test,feature="test-hooks"))]
pub fn subscribers_for_test(root:&Path)->usize {
    crate::invariants::lock(&FEEDS).get(root).map_or(0,Vec::len)
}

/// This is called only AFTER the normal ledger write succeeded, with the
/// same scrubbed record the window would read. A remote browser cannot
/// select a root or path here. The writer takes a short in-memory lock,
/// projects only this batch, and never waits for the consumer.
pub(crate) fn written<'a>(path:&Path,metadata:&Value,records:impl IntoIterator<Item=&'a Value>) {
    let Some(dir)=path.parent().filter(|p|p.file_name().is_some_and(|n|n=="mission-ledger")) else{return;};
    let Some(root)=dir.parent() else{return;};
    let Some(subscribers)=crate::invariants::lock(&FEEDS).get(root).cloned() else{return;};
    for record in records {
        if record["recordType"]!="mission.event"{continue;}
        let event=&record["event"];
        let Some(seq)=event["sequence"].as_u64() else{continue;};
        let Some(event)=crate::desk_history::public_event(event,metadata,seq) else{continue;};
        let update=json!({"kind":"event","runId":event["runId"],"missionId":event["missionId"],"event":event});
        for sub in &subscribers {
            if sub.lost.load(Ordering::Acquire){continue;}
            if let Err(TrySendError::Full(_) | TrySendError::Disconnected(_))=sub.out.try_send(update.clone()) {
                sub.lost.store(true,Ordering::Release);
                let mut held=crate::invariants::lock(&FEEDS);
                if let Some(rows)=held.get_mut(root){
                    rows.retain(|s|s.id!=sub.id);
                    if rows.is_empty(){held.remove(root);}
                }
            }
        }
    }
}

pub struct Watch {
    cancel:Arc<AtomicBool>,
    // Local receiver exits as soon as its last sender is dropped.
    registration:Option<Registration>,
    #[cfg(unix)]
    socket:Option<std::os::unix::net::UnixStream>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.cancel.store(true,Ordering::Release);
        self.registration.take();
        #[cfg(unix)]
        if let Some(socket)=self.socket.take(){let _=socket.shutdown(std::net::Shutdown::Both);}
    }
}

/// None means a gap in the transient feed, not a terminal run receipt.
type Deliver=Arc<dyn Fn(Option<Value>)+Send+Sync>;

/// Subscribe only while a paired browser holds the window. The handshake
/// is on the existing desk call worker (never the window's thread); once
/// it answers the first history request can take its cut without a gap.
pub fn watch(root:&Path, shared:bool, deliver:Deliver)->Result<Watch,String> {
    if shared {
        #[cfg(unix)]
        {return watch_remote(root,deliver);}
        #[cfg(not(unix))]
        {return Err("This engine's live browser feed is unavailable.".into());}
    }
    let (registration,rx)=subscribe(root);
    let lost=registration.lost.clone();
    let cancel=Arc::new(AtomicBool::new(false));
    let worker=cancel.clone();
    std::thread::Builder::new().name("locust-desk-live".into()).spawn(move||{
        while let Ok(update)=rx.recv(){
            if worker.load(Ordering::Acquire)||lost.load(Ordering::Acquire){break;}
            deliver(Some(update));
        }
        if lost.load(Ordering::Acquire)&&!worker.load(Ordering::Acquire){deliver(None);}
    }).map_err(|_|"The live browser feed could not start.")?;
    Ok(Watch{cancel,registration:Some(registration),#[cfg(unix)]socket:None})
}

#[cfg(unix)]
fn watch_remote(root:&Path,deliver:Deliver)->Result<Watch,String>{
    use std::io::{BufRead,BufReader,Write};
    use std::os::unix::net::UnixStream;
    use std::time::Duration;
    let error=|_|"The engine's live browser feed could not open.".to_owned();
    let mut stream=UnixStream::connect(root.join(crate::engine_process::SOCKET)).map_err(error)?;
    let _=stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _=stream.set_write_timeout(Some(Duration::from_secs(3)));
    stream.write_all(b"{\"op\":\"watch-desk-events\"}\n").map_err(error)?;
    let keep=stream.try_clone().map_err(error)?;
    let mut reader=BufReader::new(stream);
    let mut ready=String::new();
    if reader.read_line(&mut ready).map_err(error)?==0||ready.trim_end()!=READY {
        return Err("This engine does not know the live browser feed.".into());
    }
    let _=reader.get_ref().set_read_timeout(None);
    let cancel=Arc::new(AtomicBool::new(false));
    let worker=cancel.clone();
    std::thread::Builder::new().name("locust-desk-live".into()).spawn(move||{
        while let Ok(Some(update))=read_update(&mut reader) {
            if worker.load(Ordering::Acquire){break;}
            deliver(Some(update));
        }
        if !worker.load(Ordering::Acquire){deliver(None);}
    }).map_err(|_|"The live browser feed could not start.")?;
    Ok(Watch{cancel,registration:None,socket:Some(keep)})
}

#[cfg(unix)]
fn read_update(reader:&mut impl std::io::BufRead)->std::io::Result<Option<Value>>{
    use std::io::{BufRead,Read};
    let mut line=Vec::new();
    let n=reader.take(UPDATE_BYTES+1).read_until(b'\n',&mut line)?;
    if n==0{return Ok(None);}
    if n as u64>UPDATE_BYTES||line.last()!=Some(&b'\n'){return Err(std::io::Error::other("Invalid desk event"));}
    serde_json::from_slice(&line).map(Some).map_err(std::io::Error::other)
}

/// The separate private engine connection carries the very same post-write
/// projection. A quiet (or away) browser leaves no subscriber or timer:
/// the existing socket close wakes the sender and removes the registration.
#[cfg(unix)]
pub(crate) fn serve(root:&Path,mut stream:std::os::unix::net::UnixStream,reader:&mut impl std::io::BufRead){
    use std::io::Write;
    let (registration,rx)=subscribe(root);
    let lost=registration.lost.clone();
    let _=stream.set_write_timeout(Some(std::time::Duration::from_secs(3)));
    let _=stream.set_read_timeout(None);
    if writeln!(stream,"{READY}").is_err(){return;}
    let close=match stream.try_clone(){Ok(s)=>s,Err(_)=>return};
    if std::thread::Builder::new().name("locust-desk-live-send".into()).spawn(move||{
        while let Ok(update)=rx.recv(){
            if lost.load(Ordering::Acquire)||writeln!(stream,"{update}").is_err(){break;}
        }
        let _=stream.shutdown(std::net::Shutdown::Both);
    }).is_err(){return;}
    let _=reader.read(&mut [0]);
    drop(registration);
    let _=close.shutdown(std::net::Shutdown::Both);
}

#[cfg(test)]
#[path="desk_live_tests.rs"]
mod tests;
