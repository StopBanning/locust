//! A real admitted turn and NativeRelayHost use the same delayed receipt.
//! The process-shared gate is held before the exact mission's ownership write;
//! channels order the repair rather than hoping to win a timed race.
use super::*;
use std::sync::{Arc, Mutex, mpsc};
use crate::relay::RelayHost;

struct Paused {
    resume: Option<mpsc::Sender<()>>,
    ready: mpsc::Receiver<()>,
    done: mpsc::Receiver<()>,
}

impl Paused {
    fn next() -> Self {
        let (ready_tx, ready) = mpsc::channel();
        let (resume, resume_rx) = mpsc::channel();
        let (done_tx, done) = mpsc::channel();
        crate::people::on_owner_repair_for_test(move || {
            ready_tx.send(()).unwrap();
            let _ = resume_rx.recv();
        }, move || { let _ = done_tx.send(()); });
        Self { resume: Some(resume), ready, done }
    }
    fn on_busy(budget: Duration) -> Self {
        let (ready_tx, ready) = mpsc::channel();
        let (resume, resume_rx) = mpsc::channel();
        let (done_tx, done) = mpsc::channel();
        crate::people::on_owner_repair_for_test(|| {}, move || { let _ = done_tx.send(()); });
        crate::people::on_owner_repair_busy_for_test(move || {
            ready_tx.send(()).unwrap();
            let _ = resume_rx.recv();
        }, budget);
        Self { resume: Some(resume), ready, done }
    }
    fn waiting(&self) {
        self.ready.recv_timeout(crate::load_waits::UNDER_LOAD).expect("the held ownership receipt reached its worker");
    }
    fn land(mut self) {
        self.resume.take().unwrap().send(()).unwrap();
        self.done.recv_timeout(crate::load_waits::UNDER_LOAD).expect("ownership repair completed");
    }
}
impl Drop for Paused {
    fn drop(&mut self) {
        // A failed assertion must not strand even a stand-in worker.
        if let Some(tx) = self.resume.take() { let _ = tx.send(()); }
    }
}

fn seed(t: &Temp) {
    t.store().save_json("teammates.json", &json!({
        "schemaVersion":1,
        "teammates":[{"teammateId":"tm_codec","name":"Codec","role":"Code & Migrations"},
                     {"teammateId":"tm_second","name":"Peer","role":"Custom"}],
        "missionOwners":{}, "settings":{}
    })).unwrap();
}

fn held_start(t: &Temp) -> (String, crate::shared_write::Locked, Paused) {
    held_start_with(t, Paused::next())
}

fn held_start_with(t: &Temp, paused: Paused) -> (String, crate::shared_write::Locked, Paused) {
    let slot = Arc::new(Mutex::new(None));
    let held = slot.clone();
    let store = t.store();
    *crate::invariants::lock(&hooks::BEFORE_PEER_LINKS) = Some(Box::new(move |_| {
        *held.lock().unwrap() = Some(crate::people::hold_writes_for(&store).unwrap());
        // If admission takes the blocking road at all, this actual process
        // gate notifies on contention. No seconds-based timing assertion.
        crate::shared_write::on_contention_for_test(|| panic!("start waited for the owner's file gate"));
    }));
    let result = send(job(t,None,"Synthetic prompt")).unwrap();
    paused.waiting();
    let id = result.turn.unwrap_or(result.conversation_id);
    let gate = slot.lock().unwrap().take().unwrap();
    assert_eq!(crate::people::owner_of(&t.store(), &id), None);
    assert_eq!(ledgers(t).len(), 1);
    assert_eq!(turn_header(&id).unwrap()["ownerRepairEpoch"], 0);
    (id, gate, paused)
}

#[test]
fn job241_named_start_does_not_wait_for_the_held_owner_gate_and_lands_once() {
    let t=Temp::new();
    seed(&t);
    let _installed=hooks::install(t.store(),fake("success"));
    let (id, gate, paused)=held_start(&t);
    drop(gate);
    paused.land();
    assert_eq!(crate::people::owner_of(&t.store(), &id).as_deref(),Some("tm_codec"));
    assert_eq!(crate::people::team(&t.store()).unwrap()["teammates"][0]["route"]["runtime"], "codex");
    finished(&id);
    assert_eq!(ledgers(&t).len(),1);
    let terminal = kinds(&path_of(&t,&id));
    assert!(terminal.iter().any(|k|k=="run.completed"), "the actual fake run must complete: {terminal:?}");
}

#[test]
fn job241_a_delayed_owner_and_route_cannot_replace_deliberate_choices() {
    let t=Temp::new();
    seed(&t);
    let _installed=hooks::install(t.store(),fake("success"));
    let (id,gate,paused)=held_start(&t);
    drop(gate);
    crate::people::assign_mission(&t.store(),"tm_second",&id).unwrap();
    let route=json!({"runtime":"codex","model":"fixture-other","mode":"ask"});
    crate::people::remember_route(&t.store(),"tm_codec",&route).unwrap();
    paused.land();
    assert_eq!(crate::people::owner_of(&t.store(),&id).as_deref(),Some("tm_second"));
    assert_eq!(crate::people::team(&t.store()).unwrap()["teammates"][0]["route"],route);
    finished(&id);
}

#[test]
fn job241_a_peer_assigned_then_removed_does_not_restore_the_original_owner() {
    let t=Temp::new();
    seed(&t);
    let _installed=hooks::install(t.store(),fake("success"));
    let (id,gate,paused)=held_start(&t);
    drop(gate);
    crate::people::assign_mission(&t.store(),"tm_second",&id).unwrap();
    // Empty fixture key store: real profile removal, no secret opened/forgotten.
    crate::people::remove_teammate(&t.store(),"tm_second").unwrap();
    assert_eq!(crate::people::team(&t.store()).unwrap()["ownerRemovalEpoch"],1);
    paused.land();
    assert_eq!(crate::people::owner_of(&t.store(),&id),None);
    assert!(relay_live_state(&[id.clone()]).notices.iter().any(|n|n.message.contains("teammate could not be recorded")));
    // The relay's later assign_owner has to use the same admission epoch too.
    NativeRelayHost.assign_owner("tm_codec",&id);
    assert_eq!(crate::people::owner_of(&t.store(),&id),None);
    finished(&id);
}

#[test]
fn job241_removed_original_teammate_is_not_resurrected_by_a_waiting_start() {
    let t=Temp::new();
    seed(&t);
    let _installed=hooks::install(t.store(),fake("success"));
    let (id,gate,paused)=held_start(&t);
    drop(gate);
    crate::people::remove_teammate(&t.store(),"tm_codec").unwrap();
    paused.land();
    assert_eq!(crate::people::owner_of(&t.store(),&id),None);
    finished(&id);
}

#[test]
fn job241_relay_assign_owner_itself_retries_the_held_gate_from_the_admitted_receipt() {
    let t=Temp::new();
    seed(&t);
    let _installed=hooks::install(t.store(),fake("success"));
    let (id,gate,native)=held_start(&t);
    let relay=Paused::next();
    NativeRelayHost.assign_owner("tm_codec",&id);
    relay.waiting();
    drop(gate);
    // Relay::start_recipient writes its hub after assign_owner returns. Both
    // genuine owner workers are paused, and the hub writer can now take the
    // process-shared gate. The hub is not an ownership receipt.
    NativeRelayHost.remember_hub("tm_codec", &id, true);
    assert_eq!(crate::people::hub_of(&t.store(), "tm_codec").as_deref(), Some(id.as_str()));
    assert_eq!(crate::people::owner_of(&t.store(), &id), None);
    assert_eq!(hooks::relay_owner_receipt(&t.store(), "tm_codec"), None,
        "the mounted witness must not finish its receipt wait at the earlier hub write");
    relay.land(); // before the original pending start can write anything
    assert_eq!(crate::people::owner_of(&t.store(),&id).as_deref(),Some("tm_codec"));
    assert_eq!(hooks::relay_owner_receipt(&t.store(), "tm_codec").as_deref(), Some(id.as_str()));
    native.land();
    assert_eq!(ledgers(&t).len(),1);
    finished(&id);
}

#[test]
fn job241_a_malformed_owner_map_or_epoch_is_not_absence() {
    for (field,bad) in [("missionOwners",json!("unreadable")),("ownerRemovalEpoch",json!("unreadable"))] {
        let t=Temp::new();
        seed(&t);
        let _installed=hooks::install(t.store(),fake("success"));
        let (id,gate,paused)=held_start(&t);
        drop(gate);
        let mut file=crate::people::team(&t.store()).unwrap();
        file[field]=bad.clone();
        t.store().save_json("teammates.json",&file).unwrap();
        paused.land();
        assert_eq!(crate::people::team(&t.store()).unwrap()[field],bad);
        assert_eq!(crate::people::team(&t.store()).unwrap()["missionOwners"][&id],Value::Null);
        assert!(relay_live_state(&[id.clone()]).notices.iter().any(|n|n.message.contains("teammate could not be recorded")));
        finished(&id);
    }
}

#[test]
fn job241_a_removed_ledger_is_not_reowned() {
    let t=Temp::new();
    seed(&t);
    let _installed=hooks::install(t.store(),fake("success"));
    let (id,gate,paused)=held_start(&t);
    drop(gate);
    finished(&id);
    assert!(crate::trash::delete_mission(&t.store().ledger_dir().unwrap(),&id,&[]).unwrap());
    assert_eq!(crate::trash::empty_trash(&t.store()).unwrap(),1);
    paused.land();
    assert_eq!(crate::people::owner_of(&t.store(),&id),None);
}

// The previous witnesses pause before the worker enters the file gate.
// This one reaches a real WouldBlock inside the worker itself.
#[test]
fn job241_the_repair_worker_waits_out_actual_contention_but_has_a_deadline() {
    for (budget, expected) in [(crate::load_waits::UNDER_LOAD, Some("tm_codec")), (Duration::ZERO, None)] {
        let t=Temp::new();
        seed(&t);
        let _installed=hooks::install(t.store(),fake("success"));
        let paused=Paused::on_busy(budget);
        let (id,gate,paused)=held_start_with(&t,paused);
        drop(gate);
        paused.land();
        assert_eq!(crate::people::owner_of(&t.store(),&id).as_deref(),expected);
        assert_eq!(relay_live_state(&[id.clone()]).notices.iter().any(|n|n.message.contains("teammate could not be recorded")),expected.is_none());
        finished(&id);
    }
}
