//! Lifecycle for the voice typing work, not a microphone or a runtime installer.
//! Electron: main/voice-host.ts:116–151, 187–210.

use crate::{
    invariants::lock,
    own_models::SecretBox,
    store::Store,
    voice_typing::{Mode, Settings, TranscriptionTransport, VoiceSettings},
};
use serde_json::Value;
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
};
use std::{borrow::Borrow, collections::VecDeque};

const CLOSED: &str = "Voice typing has closed. Your message is unchanged.";
const BUSY: &str = "Voice typing is already working. Your message is unchanged.";
const CANCELLED: &str = "Voice typing was cancelled. Nothing was inserted.";

#[derive(Default)]
struct State {
    closed: bool,
    saves: VecDeque<u64>,
    next_save: u64,
    capture_generation: u64,
    active: Option<Arc<AtomicBool>>,
}

/// Construction and an idle dispose do not open the store, create a directory,
/// query the keychain, or call the transport. All ports are supplied by the owner.
pub struct VoiceHost {
    store: Store,
    secrets: Arc<dyn SecretBox>,
    platform: &'static str,
    http: Arc<dyn TranscriptionTransport>,
    state: Mutex<State>,
    idle: Condvar,
    // Window-side admission/cancellation only needs state, never this I/O lock.
    settings_io: Mutex<()>,
}

impl VoiceHost {
    pub fn new(
        store: Store,
        secrets: Arc<dyn SecretBox>,
        platform: &'static str,
        http: Arc<dyn TranscriptionTransport>,
    ) -> Self {
        Self {
            store,
            secrets,
            platform,
            http,
            state: Mutex::default(),
            idle: Condvar::new(),
            settings_io: Mutex::new(()),
        }
    }

    fn voice(&self) -> VoiceSettings<'_> {
        VoiceSettings::new(&self.store, self.secrets.as_ref(), self.platform)
    }

    pub fn ready(&self, mode: Mode) -> bool {
        self.ready_selected(Some(mode))
    }

    /// Reads disk and may open the keychain. Run on a worker.
    pub fn ready_selected(&self, mode: Option<Mode>) -> bool {
        if self.is_closed() {
            return false;
        }
        let _io = crate::invariants::gate(&self.settings_io);
        !self.is_closed() && self.voice().ready_selected(mode) && !self.is_closed()
    }

    /// Reads disk, but never opens the keychain. Run on a worker.
    pub fn settings(&self) -> Result<Settings, String> {
        let _io = crate::invariants::gate(&self.settings_io);
        self.require_open()?;
        Ok(self.voice().settings())
    }

    /// Synchronous worker API. Cancels and drains before writing settings.
    pub fn save(&self, change: &Value) -> Result<Settings, String> {
        Self::reserve_save(self)?.write(change, true)
    }

    /// Window API: reserve the save and cancel the exact old job before returning.
    /// The worker writes once the settings snapshot lock is available, without
    /// joining HTTP. Poll the receiver for the result.
    pub fn save_async(self: &Arc<Self>, change: Value) -> Receiver<Result<Settings, String>> {
        let (send, receive) = mpsc::channel();
        match Self::reserve_save(Arc::clone(self)) {
            Ok(save) => {
                let result = send.clone();
                if std::thread::Builder::new()
                    .name("voice-settings-save".into())
                    .spawn(move || {
                        let _ = result.send(save.write(&change, false));
                    })
                    .is_err()
                {
                    let _ = send.send(Err(
                        "Voice typing settings could not be saved. Your message is unchanged."
                            .into(),
                    ));
                }
            }
            Err(why) => {
                let _ = send.send(Err(why));
            }
        }
        receive
    }

    fn reserve_save<H: Borrow<Self>>(host: H) -> Result<Saving<H>, String> {
        // Electron main/index.ts:4791–4795 cancels before changing settings.
        let ticket = {
            let mut state = lock(&host.borrow().state);
            if state.closed {
                return Err(CLOSED.into());
            }
            let ticket = state.next_save;
            state.next_save = ticket.wrapping_add(1);
            state.saves.push_back(ticket);
            Self::invalidate_capture(&mut state);
            ticket
        };
        Ok(Saving { host, ticket })
    }

    /// Reads/writes disk but does not open the keychain. Run on a worker.
    pub fn consent(&self) -> Result<Settings, String> {
        let _io = crate::invariants::gate(&self.settings_io);
        self.require_open()?;
        self.voice().consent()
    }

    fn is_closed(&self) -> bool {
        lock(&self.state).closed
    }

    fn require_open(&self) -> Result<(), String> {
        if self.is_closed() {
            Err(CLOSED.into())
        } else {
            Ok(())
        }
    }

    /// A bounded WAV captured under the given mode. Its key, mode and consent
    /// are checked by the same settings/transport boundary as native typing.
    pub fn transcribe(&self, wav: &[u8], captured_as: Mode) -> Result<String, String> {
        self.transcribe_with_cancel(wav, captured_as, Arc::new(AtomicBool::new(false)))
    }

    /// An owner's worker may be cancelled before it reaches this call; share its
    /// latch with the active job and the actual transport, without polling a proxy.
    pub fn transcribe_with_cancel(
        &self,
        wav: &[u8],
        captured_as: Mode,
        cancel: Arc<AtomicBool>,
    ) -> Result<String, String> {
        self.transcribe_selected_with_cancel(wav, Some(captured_as), cancel)
    }

    pub fn transcribe_selected_with_cancel(
        &self,
        wav: &[u8],
        captured_as: Option<Mode>,
        cancel: Arc<AtomicBool>,
    ) -> Result<String, String> {
        self.transcribe_at_generation(wav, captured_as, cancel, self.capture_generation())
    }

    /// Take this on the capture/request owner before handing audio to a worker.
    /// Save or stop invalidates all old captures, including jobs not yet admitted.
    pub fn capture_generation(&self) -> u64 {
        lock(&self.state).capture_generation
    }

    pub fn transcribe_at_generation(
        &self,
        wav: &[u8],
        captured_as: Option<Mode>,
        cancel: Arc<AtomicBool>,
        generation: u64,
    ) -> Result<String, String> {
        {
            let mut state = lock(&self.state);
            if state.closed {
                return Err(CLOSED.into());
            }
            if generation != state.capture_generation || cancel.load(Ordering::Acquire) {
                return Err(CANCELLED.into());
            }
            if !state.saves.is_empty() || state.active.is_some() {
                return Err(BUSY.into());
            }
            state.active = Some(Arc::clone(&cancel));
        }
        let running = Running { host: self, cancel };
        let answer = self.voice().transcribe_for_host(
            wav,
            captured_as,
            running.cancel.as_ref(),
            self.http.as_ref(),
        );
        running.finish(answer)
    }

    /// Window API: mark only the job that was active at this press.
    /// A new recording remains busy until that job drains (voice-host.ts:139–151).
    pub fn cancel_now(&self) {
        self.mark_stopped(false);
    }

    /// Window shutdown API: refuse new work and drop any late answer without
    /// waiting for the network. An already-started settings write may finish.
    pub fn dispose_now(&self) {
        self.mark_stopped(true);
    }

    /// Worker API when the caller must observe the old job drained.
    pub fn cancel(&self) {
        self.wait_for(self.mark_stopped(false));
    }

    /// Worker API when teardown must observe the old job drained.
    pub fn dispose(&self) {
        self.wait_for(self.mark_stopped(true));
    }

    fn mark_stopped(&self, close: bool) -> Option<Arc<AtomicBool>> {
        let mut state = lock(&self.state);
        state.closed |= close;
        if close {
            self.idle.notify_all();
        }
        Self::invalidate_capture(&mut state);
        state.active.clone()
    }

    fn invalidate_capture(state: &mut State) {
        state.capture_generation = state.capture_generation.wrapping_add(1);
        if let Some(active) = &state.active {
            active.store(true, Ordering::Release);
        }
    }

    fn wait_for(&self, active: Option<Arc<AtomicBool>>) {
        let Some(active) = active else { return };
        drop(
            self.idle
                .wait_while(lock(&self.state), |state| {
                    state
                        .active
                        .as_ref()
                        .is_some_and(|job| Arc::ptr_eq(job, &active))
                })
                .unwrap_or_else(|error| error.into_inner()),
        );
    }
}

// Unwind/spawn failure cannot leave admission permanently blocked.
struct Saving<H: Borrow<VoiceHost>> {
    host: H,
    ticket: u64,
}

impl<H: Borrow<VoiceHost>> Saving<H> {
    fn write(self, change: &Value, drain: bool) -> Result<Settings, String> {
        let host = self.host.borrow();
        let state = host
            .idle
            .wait_while(lock(&host.state), |s| {
                !s.closed
                    && ((drain && s.active.is_some()) || s.saves.front() != Some(&self.ticket))
            })
            .unwrap_or_else(|error| error.into_inner());
        if state.closed {
            return Err(CLOSED.into());
        }
        drop(state);
        let _io = crate::invariants::gate(&host.settings_io);
        host.voice().save_with_guard(change, || host.require_open())
    }
}

impl<H: Borrow<VoiceHost>> Drop for Saving<H> {
    fn drop(&mut self) {
        let host = self.host.borrow();
        let mut state = lock(&host.state);
        state.saves.retain(|ticket| *ticket != self.ticket);
        host.idle.notify_all();
    }
}

struct Running<'a> {
    host: &'a VoiceHost,
    cancel: Arc<AtomicBool>,
}

impl Running<'_> {
    fn finish(self, result: Result<String, String>) -> Result<String, String> {
        // Linearize completion against cancel/dispose before exposing the result.
        let mut state = lock(&self.host.state);
        let discarded = self.cancel.load(Ordering::Acquire) || state.closed;
        self.clear(&mut state);
        if discarded {
            Err(CANCELLED.into())
        } else {
            result
        }
    }

    fn clear(&self, state: &mut State) {
        if state
            .active
            .as_ref()
            .is_some_and(|job| Arc::ptr_eq(job, &self.cancel))
        {
            state.active = None;
            self.host.idle.notify_all();
        }
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        // Do not strand the waiters even if an injected port unwinds.
        self.clear(&mut lock(&self.host.state));
    }
}

#[cfg(test)]
#[path = "voice_host_tests.rs"]
mod tests;
