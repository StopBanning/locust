use super::*;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use crate::cloud_turns::CloudSignInStep;

fn socket() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    (client, server)
}
fn receive(ticket: &Ticket) -> Result<Reply, CloudComputerError> {
    let (tx, rx) = mpsc::channel();
    ticket.on_answer(Arc::new(move || { let _ = tx.send(()); }));
    loop {
        if let Some(answer) = ticket.poll() { return answer; }
        rx.recv_timeout(Duration::from_secs(30)).expect("cloud answer");
    }
}
fn client(stream: TcpStream, request: CloudRequest) -> Ticket {
    Ticket::remote(move |ticket| {
        if let Err(error) = exchange(stream, request_value(request), &ticket) { ticket.complete(Err(error)); }
    }).unwrap()
}
fn server(stream: TcpStream, ask: impl FnOnce(CloudRequest) -> Result<Ticket, String> + std::marker::Send + 'static) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let request = serde_json::from_str(&line).unwrap();
        serve(ask, &request, stream, reader);
    })
}

#[test]
fn job213_cloud_wire_held_sign_in_does_not_hold_another_request_and_stop_is_exact() {
    let (a, b) = socket();
    let (seen, start) = mpsc::sync_channel(1);
    let (stopped, stop) = mpsc::sync_channel(1);
    let held = server(b, move |request| {
        assert!(matches!(request, CloudRequest::SignIn { name, .. } if name == "one"));
        Ticket::remote(move |ticket| {
            ticket.publish_progress(Progress::SignIn(CloudSignInStep::Waiting));
            let (tx, rx) = mpsc::sync_channel(1);
            ticket.on_cancel(Arc::new(move || { let _ = tx.try_send(()); }));
            seen.send(()).unwrap();
            rx.recv_timeout(Duration::from_secs(30)).unwrap();
            stopped.send(()).unwrap();
            ticket.complete(Err(refusal("Signing in was stopped.")));
        })
    });
    let sign = client(a, CloudRequest::SignIn { name: "one".into(), version: None, agent: crate::cloud_turns::CloudAgent::Codex });
    start.recv_timeout(Duration::from_secs(30)).unwrap();
    let (tx, rx) = mpsc::channel();
    sign.on_answer(Arc::new(move || { let _ = tx.send(()); }));
    while sign.progress().is_none() { rx.recv_timeout(Duration::from_secs(30)).unwrap(); }
    assert_eq!(sign.progress(), Some(Progress::SignIn(CloudSignInStep::Waiting)));
    assert!(sign.poll().is_none());

    let (a, b) = socket();
    let other = server(b, |request| {
        assert!(matches!(request, CloudRequest::Of(id) if id == "other"));
        Ticket::remote(|ticket| ticket.complete(Ok(Reply::Of(Some(("task".into(), "place".into()))))))
    });
    let read = client(a, CloudRequest::Of("other".into()));
    assert!(matches!(receive(&read), Ok(Reply::Of(Some((task, place)))) if task == "task" && place == "place"));
    other.join().unwrap();
    assert!(sign.poll().is_none(), "the separate answer does not end sign-in");
    sign.cancel();
    stop.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(matches!(receive(&sign), Err(CloudComputerError::Other(words)) if words == "Signing in was stopped."));
    held.join().unwrap();
}

#[test]
fn a_cloud_request_stopped_before_it_reached_the_engine_is_never_written() {
    let (a, mut b) = socket();
    let ticket = Ticket::remote(|_| {}).unwrap();
    ticket.cancel();
    let refused = exchange(a, request_value(CloudRequest::Remove("one".into())), &ticket);
    assert!(matches!(refused, Err(CloudComputerError::Other(words)) if words.contains("stopped before it started")));
    let mut sent = String::new();
    b.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    b.read_to_string(&mut sent).unwrap();
    assert_eq!(sent, "");
}

#[test]
fn job213_old_engine_names_the_cloud_operation_and_no_local_send_follows() {
    let (a, mut b) = socket();
    let seen = Arc::new(AtomicUsize::new(0));
    let count = seen.clone();
    let old = std::thread::spawn(move || {
        let mut reader = BufReader::new(b.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let request: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(request["op"], "cloud-request");
        count.fetch_add(1, Ordering::SeqCst);
        let reply = answer(&InProcess, &request); // old ordinary dispatch table: no cloud operation
        writeln!(b, "{reply}").unwrap();
        line.clear();
        assert_eq!(reader.read_line(&mut line).unwrap(), 0, "no second send on this connection");
    });
    let ticket = client(a, CloudRequest::Of("m".into()));
    assert!(matches!(receive(&ticket), Err(CloudComputerError::Other(words)) if words.contains("does not know the request cloud-request")));
    old.join().unwrap();
    assert_eq!(seen.load(Ordering::SeqCst), 1);
}

#[test]
fn job213_cloud_wire_disconnect_does_not_cancel_or_replay_an_admitted_change() {
    let (a, b) = socket();
    let (tx, rx) = mpsc::sync_channel(1);
    let (finish, release) = mpsc::sync_channel(1);
    let (proved, proof) = mpsc::sync_channel(1);
    let server = server(b, move |request| {
        assert!(matches!(request, CloudRequest::Remove(name) if name == "one"));
        Ticket::remote(move |ticket| {
            tx.send(()).unwrap();
            release.recv_timeout(Duration::from_secs(30)).unwrap();
            proved.send(!ticket.was_cancelled()).unwrap();
            ticket.complete(Ok(Reply::Done));
        })
    });
    let mut a = a;
    writeln!(a, "{}", request_value(CloudRequest::Remove("one".into()))).unwrap();
    rx.recv_timeout(Duration::from_secs(30)).unwrap();
    a.close();
    server.join().unwrap();
    finish.send(()).unwrap();
    assert!(proof.recv_timeout(Duration::from_secs(30)).unwrap());
}

#[test]
fn job213_cloud_wire_refuses_raw_prepare_before_the_owner() {
    let (a, b) = socket();
    let server = server(b, |_| panic!("unadmitted cloud preparation reached owner"));
    let ticket = client(a, CloudRequest::Prepare(crate::cloud_turn_dispatch::CloudPrepareRequest {
        mission_id: "m".into(), folder: "fixture".into(), follows: None, open_code_version: None, agent: None, set_up: true,
    }));
    assert!(matches!(receive(&ticket), Err(CloudComputerError::Other(words)) if words.contains("unadmitted cloud turns")));
    server.join().unwrap();
}

#[test]
fn job213_unreadable_or_lost_cloud_answer_is_unknown_not_success() {
    let (a, b) = socket();
    let old = std::thread::spawn(move || {
        let mut b = BufReader::new(b);
        let mut line = String::new();
        b.read_line(&mut line).unwrap();
        assert!(line.contains("Remove"));
    });
    let ticket = client(a, CloudRequest::Remove("one".into()));
    assert!(matches!(receive(&ticket), Err(CloudComputerError::Other(words)) if words.contains("did not confirm")));
    old.join().unwrap();
}

#[cfg(unix)]
#[test]
fn job213_cloud_switch_off_refuses_the_actual_client_entry_before_connecting() {
    assert!(!crate::cloud_service::enabled(), "run the offline test with the switch off");
    // No service, no listener or stand-in needed: the refusal happens before
    // a socket, worker, read, or provider can be constructed.
    let client = Client::new(PathBuf::from("not-an-engine-socket"));
    assert!(matches!(client.cloud_request(CloudRequest::Computers), Err(words) if words == crate::cloud_service::OFF_REASON));
    assert!(matches!(InProcess.cloud_request(CloudRequest::Computers), Err(words) if words == crate::cloud_service::OFF_REASON));
}

#[test]
fn job213_cloud_send_is_a_separate_full_origin_operation_and_only_admitted_started_is_success() {
    use crate::cloud_turn_dispatch::CloudDispatchError;
    let job = Send { teammate: native::nobody(Some("codex".into()), Some("model".into())),
        conversation: Some("mission_anchor".into()), prompt: "A message and its attachment".into(),
        model: Some("model".into()), effort: Some("high".into()) };
    let origin = Origin {
        mode: Some(Mode::AcceptEdits),
        folder: Some(PathBuf::from("fixture")),
        started_by: Some(json!({"kind":"fixture"})),
        window_send_id: Some("window_fixture".into()),
        runtime: Some("codex".into()),
        account: Some(None),
        reference_ids: Some(vec!["ref_fixture".into()]),
        slot: Some(native::SlotOrigin {
            key: "slot".into(), cwd: Some(PathBuf::from("copy")), instructions: Some("Instructions".into()),
            skill: Some(crate::tune::TuneSkill { name:"sample".into(), description:"description".into(), body:"body".into() }),
            sealed:true,
        }),
        include_messages: vec!["message_fixture".into()],
        relay: Some(json!({"kind":"relay"})),
        rewind: Some(native::Rewind { tip:"mission_tip".into(), before:Some("mission_before".into()), set_aside:vec!["mission_set_aside".into()] }),
        allow_cut_off: true,
        as_runtime_command: true,
        picked_files: vec!["/fixture/two words.pdf".into()],
        ..Default::default()
    };
    let request = cloud_send_request(&job, &origin);
    assert_eq!(request["op"], "cloud-send");
    assert_eq!(request["kind"], "cloud-computer");
    assert_eq!(send_json(&send_from(&request["job"]).unwrap()), request["job"]);
    let round = cloud_origin_from(&request["origin"]).unwrap();
    assert_eq!(round.slot.as_ref().unwrap().skill, origin.slot.as_ref().unwrap().skill);
    assert!(round.allow_cut_off);
    assert_eq!(round.picked_files, origin.picked_files);
    let mut unreadable = request["origin"].clone();
    unreadable["pickedFiles"] = json!("/fixture/two words.pdf");
    assert!(cloud_origin_from(&unreadable).is_err(), "a list that cannot be read never becomes an empty one");
    assert_eq!(cloud_origin_json(&round), request["origin"]);
    let started = Started { conversation_id:"mission_anchor".into(), turn:Some("mission_new".into()), mode:"accept-edits".into() };
    assert_eq!(cloud_send_result(Ok(cloud_send_answer(Ok(started.clone())))), Ok(started));
    let refusal = CloudDispatchError::CloudSignInNeeded { message:"Sign in there first.".into(), sign_in:crate::cloud_turns::CloudSignIn {
        computer:"owned-space".into(), repo:"acme/hearth".into(), agent:crate::cloud_turns::CloudAgent::Codex
    }};
    assert_eq!(cloud_send_result(Ok(cloud_send_answer(Err(refusal.clone())))), Err(refusal));
    assert!(matches!(cloud_send_result(Err("The engine does not know the request cloud-send.".into())),
        Err(CloudDispatchError::RuntimeStartFailed { message }) if message.contains("cloud-send")));
    assert!(matches!(cloud_send_result(Err("lost socket".into())), Err(CloudDispatchError::AdmissionUncertain { .. })));
    assert!(matches!(cloud_send_result(Ok(json!({"started":{"conversationId":"mission_anchor"}}))),
        Err(CloudDispatchError::AdmissionUncertain { .. })));
}

#[test]
fn job214_d3_cloud_receipt_revision_wakes_the_existing_presentation_only_when_on() {
    let base = json!({"running":[], "running_checks":[], "waiting":[], "start_labels":{}});
    let mut off = base.clone();
    assert!(!crate::cloud_service::enabled(), "run the offline test with the switch off");
    attach_cloud_revision(&mut off, InProcess.cloud_revision());
    assert_eq!(off, base, "the switched-off owner sends no new field");
    attach_cloud_revision(&mut off, None);
    assert_eq!(off, base, "an older engine also sends no new field");
    let (previous, _) = decode_reads(&base);
    let (same, _) = decode_reads(&off);
    assert!(previous.same_presentation(&same));
    let mut receipt = base.clone();
    attach_cloud_revision(&mut receipt, Some(1));
    let (working, _) = decode_reads(&receipt);
    attach_cloud_revision(&mut receipt, Some(2));
    let (settled, _) = decode_reads(&receipt);
    assert_eq!(settled.cloud_revision, Some(2));
    assert!(!working.same_presentation(&settled), "a saved receipt changes the existing reader even after the run ended");
    let mut local_working = Reads::default();
    local_working.cloud_revision = Some(1);
    let mut local_settled = Reads::default();
    local_settled.cloud_revision = Some(2);
    assert!(!local_working.same_presentation(&local_settled), "the in-process engine also wakes on the revision");
}

#[test]
fn job214_d4_queue_address_travels_only_on_the_explicit_cloud_wire() {
    let local = Origin::default();
    let queued = Origin { cloud_queue: true, cloud_after: Some("mission_cloud".into()), ..Origin::default() };
    assert_eq!(origin_json(&queued), origin_json(&local), "ordinary Send is unchanged");
    assert!(cloud_origin_json(&local).get("cloudQueue").is_none());
    assert!(cloud_origin_json(&local).get("cloudAfter").is_none());
    let wire = cloud_origin_json(&queued);
    assert_eq!(wire["cloudQueue"], true);
    assert_eq!(wire["cloudAfter"], "mission_cloud");
    let received = cloud_origin_from(&wire).unwrap();
    assert!(received.cloud_queue);
    assert_eq!(received.cloud_after.as_deref(), Some("mission_cloud"));
    let mut invalid = wire;
    invalid["cloudQueue"] = json!(false);
    assert!(cloud_origin_from(&invalid).is_err());
}
