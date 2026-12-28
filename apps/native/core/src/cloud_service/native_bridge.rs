//! The engine's native admission rendezvous. The service keeps the same
//! mission/task scopes from prepare through the ordinary driver's ending.
//! A native ledger acknowledgement, not target preparation, permits launch.
//! There is no retry: losing either side leaves the durable Working receipt.
use super::*;
use crate::runtime::{codex::Codex, claude::Claude, opencode_serve::Serve};
use std::sync::mpsc::{self, Receiver, Sender};

enum Notice {
    Prepared(CloudTarget, Option<String>),
    Changed,
}

#[cfg(test)]
pub(crate) type Launch = Arc<dyn Fn(&CloudComputerHost<'_>, &CloudTarget, &str, Option<&str>, &Path) -> Result<Codex, String> + Send + Sync>;

pub(crate) enum NativeDriver {
    Codex(Codex),
    Claude(Claude),
    OpenCode(Serve),
}
pub(crate) type NativeLaunch = Arc<dyn Fn(&CloudComputerHost<'_>, &CloudTarget, Option<&str>, Option<&str>, &Path) -> Result<NativeDriver, String> + Send + Sync>;

struct NativeRuntime {
    exact: Dispatch,
    stop: Arc<AtomicBool>,
    owner: Weak<Inner>,
    notices: Sender<Notice>,
    admission: Mutex<Receiver<bool>>,
    driver: Sender<Result<NativeDriver, String>>,
    ended: Mutex<Receiver<bool>>,
    settling: Sender<()>,
    launch: NativeLaunch,
}

impl DispatchRuntime for NativeRuntime {
    fn preflight(&self, input: &Dispatch) -> Result<(), CloudDispatchError> {
        // Only native admission can construct this private per-request bridge,
        // after common policy/spend/slot gates, and only for its exact Send.
        if input != &self.exact || !matches!(input.runtime.as_str(), "codex" | "claude" | "opencode") || self.requested_stop() {
            return Err(CloudDispatchError::RuntimeStartFailed { message: CLOSED.into() });
        }
        Ok(())
    }
    fn requested_stop(&self) -> bool { self.stop.load(Ordering::Acquire) }
    fn settlement_started(&self) { let _ = self.settling.send(()); }
    fn record_mission(&self, mission: &str, target: &CloudTarget, prompt: &str, warning: Option<&str>) -> Result<(), String> {
        if mission != self.exact.mission_id || prompt != self.exact.prompt {
            return Err("That is not the prepared cloud mission.".into());
        }
        self.notices.send(Notice::Prepared(target.clone(), warning.map(str::to_owned))).map_err(|_| CLOSED)?;
        // Native's ordinary ledger writer must confirm the record first.
        // There is no provider launch if the local write fails or disappears.
        let admission = self.admission.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if self.requested_stop() || self.owner.upgrade().is_none_or(|owner| owner.closed.load(Ordering::Acquire)) {
                return Err(CLOSED.into());
            }
            match admission.recv_timeout(Duration::from_millis(25)) {
                Ok(true) => return Ok(()),
                Ok(false) | Err(mpsc::RecvTimeoutError::Disconnected) => return Err("The cloud mission was not confirmed in the local ledger.".into()),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
    fn brief_hint(&self, _: Option<&str>) {} // the native brief uses PreparedNativeCloud::target
    fn claude(&self, _: &CloudComputerHost<'_>, _: &CloudTarget, _: CloudSpawnCall, _: &CloudRunControl<'_>) -> bool { false }
    fn codex(&self, _: &CloudComputerHost<'_>, _: &CloudTarget, _: &str, _: &[String], _: &CloudRunControl<'_>) -> bool { false }
    fn opencode(&self, _: &CloudComputerHost<'_>, _: &CloudTarget, _: &[String], _: &CloudRunControl<'_>) -> bool { false }
    fn codex_with_gh(&self, host: &CloudComputerHost<'_>, target: &CloudTarget, bin: &str, _: &[String], gh: &Path, control: &CloudRunControl<'_>) -> bool {
        self.launch_driver(host, target, Some(bin), gh, control)
    }
    fn opencode_with_gh(&self, host: &CloudComputerHost<'_>, target: &CloudTarget, _: &[String], gh: &Path, control: &CloudRunControl<'_>) -> bool {
        self.launch_driver(host, target, None, gh, control)
    }
    fn claude_with_gh(&self, host: &CloudComputerHost<'_>, target: &CloudTarget, call: CloudSpawnCall, gh: &Path, control: &CloudRunControl<'_>) -> bool {
        self.launch_driver(host, target, Some(&call.path), gh, control)
    }
}
impl NativeRuntime {
    fn launch_driver(&self, host: &CloudComputerHost<'_>, target: &CloudTarget, bin: Option<&str>, gh: &Path, control: &CloudRunControl<'_>) -> bool {
        if control.closing() || control.stop_requested() { return false; }
        let driver = (self.launch)(host, target, bin, self.exact.version.as_deref(), gh);
        let launched = driver.is_ok();
        if self.driver.send(driver).is_err() || !launched { return false; }
        // Once the driver is handed to the native turn, only that driver
        // can establish a terminal notification AND its durable ledger write.
        // A disconnected or panicking native worker drops the sender: unknown.
        self.ended.lock().unwrap_or_else(|e| e.into_inner()).recv().unwrap_or(false)
    }
}

pub(crate) struct PreparedNativeCloud {
    pub(crate) target: CloudTarget,
    pub(crate) carry_warning: Option<String>,
    admission: Option<Sender<bool>>,
    driver: Receiver<Result<NativeDriver, String>>,
    ended: Option<Sender<bool>>,
    settling: Receiver<()>,
    ticket: Ticket,
}

impl PreparedNativeCloud {
    pub(crate) fn recorded(&mut self) -> Result<(), CloudDispatchError> {
        self.admission.take().ok_or_else(uncertain)?.send(true).map_err(|_| uncertain())
    }

    /// Only the ordinary native runtime worker may wait here, after the
    /// durable ledger acknowledgement. Never called by a window.
    pub(crate) fn take_driver(&mut self) -> Result<NativeDriver, String> {
        self.driver.recv().map_err(|_| "The cloud runtime did not start.".to_owned())?
    }
    #[cfg(test)]
    pub(crate) fn take_codex(&mut self) -> Result<Codex, String> {
        match self.take_driver()? {
            NativeDriver::Codex(driver) => Ok(driver),
            _ => Err("That is not a Codex connection.".into()),
        }
    }

    /// Wait only for the local scope transition, not the remote change
    /// read. Native releases its registered run slot AFTER this handshake,
    /// so a follow-up can never see a still-Active scope on an ended turn.
    pub(crate) fn report_end(&mut self, confirmed: bool) -> Result<(), String> {
        if let Some(ended) = self.ended.take() {
            ended.send(confirmed).map_err(|_| "Locust could not record the cloud ending.")?;
            if confirmed {
                self.settling.recv().map_err(|_| "Locust could not confirm that the cloud copy is settling.")?;
            }
        }
        Ok(())
    }

    pub(crate) fn finish(mut self, confirmed: bool) -> Result<(), String> {
        self.report_end(confirmed)?;
        // No reason to hold a quitting engine for an unknown remote end.
        if !confirmed { return Ok(()); }
        let (send, recv) = mpsc::channel();
        self.ticket.on_answer(Arc::new(move || { let _ = send.send(()); }));
        loop {
            if let Some(answer) = self.ticket.poll() {
                return match answer {
                    Ok(Reply::Dispatch(Ok(()))) => Ok(()),
                    Err(error) => Err(error.words()),
                    _ => Err("Locust could not confirm the cloud change.".into()),
                };
            }
            recv.recv().map_err(|_| "Locust could not confirm the cloud change.".to_owned())?;
        }
    }
}

impl Drop for PreparedNativeCloud {
    fn drop(&mut self) {
        if let Some(sender) = self.admission.take() { let _ = sender.send(false); }
        if let Some(sender) = self.ended.take() { let _ = sender.send(false); }
    }
}

fn uncertain() -> CloudDispatchError {
    CloudDispatchError::AdmissionUncertain { message: "Locust could not confirm the cloud mission. It was not started again.".into() }
}

/// Refusals the service gives before it opens a provider: nothing was sent, so the draft may be sent again.
fn never_started(words: &str) -> bool {
    [MISSING_GH, CLOSED, STOPPED, crate::cloud_computer::receipts::UNREADABLE].contains(&words)
}

pub(crate) fn begin_native(
    input: Dispatch, stop: Arc<AtomicBool>, say: impl Fn(CloudStartPhase) + Send + Sync + 'static,
    mode: crate::approval::Mode, effort: Option<String>, resume: Option<String>,
) -> Result<PreparedNativeCloud, CloudDispatchError> {
    let service = owner().map_err(|message| CloudDispatchError::RuntimeStartFailed { message })?;
    begin_on_native(service, input, stop, say, mode, effort, resume)
}

pub(crate) fn begin_on_native(
    service: &CloudService, input: Dispatch, stop: Arc<AtomicBool>, say: impl Fn(CloudStartPhase) + Send + Sync + 'static,
    mode: crate::approval::Mode, effort: Option<String>, resume: Option<String>,
) -> Result<PreparedNativeCloud, CloudDispatchError> {
    let model = input.model.clone();
    let runtime = input.runtime.clone();
    begin_on_driver(service, input, stop, say, Arc::new(move |host, target, bin, version, gh| {
        // OpenCode 1 is installed to the cloud host's known npm prefix and
        // speaks HTTP over its authenticated local forward, never a local
        // executable. Claude/Codex require their installation receipt's bin.
        if runtime == "opencode" {
            let port = crate::cloud_computer::runner::free_port().map_err(|_| "No port was free.")?;
            return host.open_code_transport(target, mode, port)?.start_open_code(host, gh).map(NativeDriver::OpenCode);
        }
        let bin = bin.ok_or("Your cloud computer did not say where its copy of the agent is.")?;
        match runtime.as_str() {
            "codex" => host.codex_transport(target, bin, version)?.start_codex(host, gh).map(NativeDriver::Codex),
            "claude" => host.claude_transport(target, bin, mode, model.as_deref(), effort.as_deref(), resume.as_deref())?
                .start_claude(host, gh).map(NativeDriver::Claude),
            _ => Err("Cloud is not available in this window.".into()),
        }
    }))
}

#[cfg(test)]
pub(crate) fn begin_on(
    service: &CloudService, input: Dispatch, stop: Arc<AtomicBool>,
    say: impl Fn(CloudStartPhase) + Send + Sync + 'static, launch: Launch,
) -> Result<PreparedNativeCloud, CloudDispatchError> {
    begin_on_driver(service, input, stop, say, Arc::new(move |host,target,bin,version,gh|
        launch(host,target,bin.ok_or("Missing Codex executable.")?,version,gh).map(NativeDriver::Codex)))
}

pub(crate) fn begin_on_driver(
    service: &CloudService, input: Dispatch, stop: Arc<AtomicBool>,
    say: impl Fn(CloudStartPhase) + Send + Sync + 'static, launch: NativeLaunch,
) -> Result<PreparedNativeCloud, CloudDispatchError> {
    let Some(owner) = &service.0 else {
        return Err(CloudDispatchError::RuntimeStartFailed { message: OFF_REASON.into() });
    };
    let (notices, receive) = mpsc::channel();
    let (admit, admission) = mpsc::channel();
    let (driver, runtime) = mpsc::channel();
    let (end, ended) = mpsc::channel();
    let (settling, settled) = mpsc::channel();
    let bridge = Arc::new(NativeRuntime {
        exact: input.clone(), stop, owner: Arc::downgrade(owner),
        notices: notices.clone(), admission: Mutex::new(admission), driver, ended: Mutex::new(ended), settling, launch,
    });
    let ticket = service.request_with_dispatch(Request::Dispatch(input), Some(bridge)).map_err(|message| {
        // Refused before it was queued, except where this very mission is already there.
        if message == crate::cloud_turns::ALREADY_ADMITTED { uncertain() } else { CloudDispatchError::RuntimeStartFailed { message } }
    })?;
    ticket.on_answer(Arc::new(move || { let _ = notices.send(Notice::Changed); }));
    while let Ok(notice) = receive.recv() {
        match notice {
            Notice::Prepared(target, carry_warning) => return Ok(PreparedNativeCloud { target, carry_warning, admission:Some(admit), driver:runtime, ended:Some(end), settling:settled, ticket }),
            Notice::Changed => {
                if let Some(Progress::Prepare(phase)) = ticket.progress() { say(phase); }
                if let Some(answer) = ticket.poll() {
                    return match answer {
                        Ok(Reply::Dispatch(Err(error))) => Err(error),
                        Err(error) => {
                            let message = error.words();
                            Err(if never_started(&message) { CloudDispatchError::RuntimeStartFailed { message } } else { uncertain() })
                        }
                        _ => Err(uncertain()),
                    };
                }
            }
        }
    }
    Err(uncertain())
}
