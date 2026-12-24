//! One private, dedicated connection per cloud request. The ordinary engine
//! reads connection is never occupied by SSH, provisioning or sign-in.
//! Progress and completion push; an explicit cancel is the only input after
//! the request. EOF is not consent to cancel or retry a mutation.
use super::*;
use crate::cloud_service::{Progress, Reply, Request as CloudRequest, Ticket};
use crate::cloud_turns::CloudComputerError;
use std::io::{Read, Write};
use std::sync::mpsc;

#[derive(serde::Serialize, serde::Deserialize)]
enum CloudEvent {
    Phase(Progress),
    Answer(Result<Reply, CloudComputerError>),
}

trait Wire: Read + Write + std::marker::Send + Sync + 'static {
    fn duplicate(&self) -> std::io::Result<Self> where Self: Sized;
    fn close(&self);
    fn limits(&self);
}
#[cfg(unix)]
impl Wire for UnixStream {
    fn duplicate(&self) -> std::io::Result<Self> { self.try_clone() }
    fn close(&self) { let _ = self.shutdown(std::net::Shutdown::Both); }
    fn limits(&self) {
        // A remote sign-in can legitimately take ten minutes. The service
        // bounds provider commands; no window or shared reader waits here.
        let _ = self.set_read_timeout(Some(Duration::from_secs(30 * 60)));
        let _ = self.set_write_timeout(Some(REPLY_WAIT));
    }
}
#[cfg(test)]
impl Wire for std::net::TcpStream {
    fn duplicate(&self) -> std::io::Result<Self> { self.try_clone() }
    fn close(&self) { let _ = self.shutdown(std::net::Shutdown::Both); }
    fn limits(&self) {
        let _ = self.set_read_timeout(Some(Duration::from_secs(30)));
        let _ = self.set_write_timeout(Some(Duration::from_secs(30)));
    }
}

fn refusal(words: impl Into<String>) -> CloudComputerError { CloudComputerError::Other(words.into()) }

/// Only a UI's public operations are accepted here. Raw prepare/dispatch
/// cannot stand in for the engine's native mission admission.
fn public_request(request: &Value) -> Result<CloudRequest, String> {
    let request: CloudRequest = serde_json::from_value(request["request"].clone())
        .map_err(|_| "The engine could not read that cloud request.")?;
    if matches!(request, CloudRequest::Startup | CloudRequest::Prepare(_) | CloudRequest::Carry { .. }
        | CloudRequest::Settled(_) | CloudRequest::Dispatch(_)) {
        return Err("The engine does not accept unadmitted cloud turns.".into());
    }
    Ok(request)
}

enum Notice { Event(CloudEvent), Gone }

fn serve<W: Wire>(ask: impl FnOnce(CloudRequest) -> Result<Ticket, String>, request: &Value, mut out: W, mut input: BufReader<W>) {
    out.limits();
    let ticket = match public_request(request).and_then(ask) {
        Ok(ticket) => ticket,
        Err(error) => {
            let _ = writeln!(out, "{}", json!({"error":error}));
            out.close();
            return;
        }
    };
    let (tx, rx) = mpsc::channel();
    let cancelled = ticket.clone();
    let gone = tx.clone();
    // EOF only releases this connection. The owner may have already changed
    // something; it must finish and keep its receipt, not abort or reissue it.
    let reading = std::thread::Builder::new().name("cloud-wire-cancel".into()).spawn(move || {
        let mut line = String::new();
        if input.read_line(&mut line).is_ok() && line.trim() == "cancel" {
            cancelled.cancel();
            line.clear();
            let _ = input.read_line(&mut line);
        }
        let _ = gone.send(Notice::Gone);
    });
    if reading.is_err() { out.close(); return; }
    let observed = ticket.clone();
    let wake = Arc::new(move || {
        if let Some(answer) = observed.poll() {
            let _ = tx.send(Notice::Event(CloudEvent::Answer(answer)));
        } else if let Some(phase) = observed.progress() {
            let _ = tx.send(Notice::Event(CloudEvent::Phase(phase)));
        }
    });
    ticket.on_answer(wake);
    while let Ok(Notice::Event(event)) = rx.recv() {
        let terminal = matches!(event, CloudEvent::Answer(_));
        let Ok(json) = serde_json::to_string(&event) else { break };
        if writeln!(out, "{json}").is_err() || terminal { break; }
    }
    out.close();
    if let Ok(reader) = reading { let _ = reader.join(); }
}

#[cfg(unix)]
pub(super) fn serve_unix(engine: &dyn EngineApi, request: &Value, out: UnixStream, input: BufReader<UnixStream>) {
    serve(|request| engine.cloud_request(request), request, out, input)
}

fn exchange<W: Wire>(mut stream: W, request: Value, ticket: &Ticket) -> Result<(), CloudComputerError> {
    stream.limits();
    if ticket.was_cancelled() { return Err(refusal("That cloud request was stopped before it started.")); }
    let input = stream.duplicate().map_err(|_| refusal("Locust's engine could not be reached."))?;
    writeln!(stream, "{request}").map_err(|_| refusal("Locust's engine did not confirm the cloud request."))?;
    let out = Arc::new(stream);
    // A window's cancel press never writes a socket itself. The worker sends
    // one cancel on the same request connection, so a late cancel cannot stop
    // another request and a cancel before registration is not lost.
    let cancel = out.clone();
    ticket.on_cancel(Arc::new(move || {
        let cancel = cancel.clone();
        let _ = std::thread::Builder::new().name("cloud-wire-stop".into()).spawn(move || {
            if let Ok(mut writer) = cancel.duplicate() { let _ = writeln!(writer, "cancel"); }
        });
    }));
    let mut reader = BufReader::new(input);
    let result = loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok().filter(|n| *n != 0).is_none() {
            break Err(refusal("Locust's engine did not confirm the cloud request."));
        }
        // A named refusal is the old engine's ordinary error reply. No
        // attempt is made to downgrade this operation to ordinary Send.
        if let Ok(value) = serde_json::from_str::<Value>(&line)
            && let Some(error) = value["error"].as_str() {
            break Err(refusal(error));
        }
        match serde_json::from_str::<CloudEvent>(&line) {
            Ok(CloudEvent::Phase(phase)) => ticket.publish_progress(phase),
            Ok(CloudEvent::Answer(answer)) => { ticket.complete(answer); break Ok(()); }
            Err(_) => break Err(refusal("Locust's engine gave an unreadable cloud answer.")),
        }
    };
    out.close();
    result
}

fn request_value(request: CloudRequest) -> Value { json!({"op":"cloud-request", "request":request}) }

#[cfg(unix)]
pub(super) fn ask(inner: Arc<Inner>, request: CloudRequest) -> Result<Ticket, String> {
    if !crate::cloud_service::enabled() { return Err(crate::cloud_service::OFF_REASON.into()); }
    Ticket::remote(move |ticket| {
        // Even connect/restart happens on this worker, before any write. There
        // is no automatic retry after the request reached an engine.
        #[cfg(test)]
        let answer = if let Some(address) = inner.test_address {
            super::chat_owner_tests::connect(address).map_err(|_| refusal("Locust's engine could not be reached."))
                .and_then(|stream| exchange(stream, request_value(request.clone()), &ticket))
        } else {
            inner.connect().map_err(refusal).and_then(|stream| exchange(stream, request_value(request), &ticket))
        };
        #[cfg(not(test))]
        let answer = inner.connect().map_err(refusal).and_then(|stream| exchange(stream, request_value(request), &ticket));
        if let Err(error) = answer { ticket.complete(Err(error)); }
    })
}

#[cfg(test)]
#[path = "cloud_wire_tests.rs"]
mod tests;
