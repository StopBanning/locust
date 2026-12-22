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
};

const CLOSED: &str = "Voice typing has closed. Your message is unchanged.";
const BUSY: &str = "Voice typing is already working. Your message is unchanged.";
const CANCELLED: &str = "Voice typing was cancelled. Nothing was inserted.";

#[derive(Default)]
struct State {
    closed: bool,
    saving: usize,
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
        }
    }

    fn voice(&self) -> VoiceSettings<'_> {
        VoiceSettings::new(&self.store, self.secrets.as_ref(), self.platform)
    }

    pub fn ready(&self, mode: Mode) -> bool {
        self.ready_selected(Some(mode))
    }

    pub fn ready_selected(&self, mode: Option<Mode>) -> bool {
        let state = lock(&self.state);
        !state.closed && self.voice().ready_selected(mode)
    }

    pub fn settings(&self) -> Result<Settings, String> {
        let state = lock(&self.state);
        if state.closed {
            return Err(CLOSED.into());
        }
        Ok(self.voice().settings())
    }

    pub fn save(&self, change: &Value) -> Result<Settings, String> {
        // Electron main/index.ts:4791–4795 cancels before changing settings.
        let mut state = lock(&self.state);
        if state.closed {
            return Err(CLOSED.into());
        }
        state.saving += 1;
        if let Some(active) = &state.active {
            active.store(true, Ordering::Release);
        }
        let mut state = self
            .idle
            .wait_while(state, |state| state.active.is_some())
            .unwrap_or_else(|error| error.into_inner());
        state.saving -= 1;
        if state.closed {
            return Err(CLOSED.into());
        }
        self.voice().save(change)
    }

    pub fn consent(&self) -> Result<Settings, String> {
        let state = lock(&self.state);
        if state.closed {
            return Err(CLOSED.into());
        }
        self.voice().consent()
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
        {
            let mut state = lock(&self.state);
            if state.closed {
                return Err(CLOSED.into());
            }
            if cancel.load(Ordering::Acquire) {
                return Err(CANCELLED.into());
            }
            if state.saving > 0 || state.active.is_some() {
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

    /// Stop only the job that was active at this press. Does not close the host.
    pub fn cancel(&self) {
        self.stop(false);
    }

    /// Refuse fresh work before cancelling and waiting for the outstanding job.
    pub fn dispose(&self) {
        self.stop(true);
    }

    fn stop(&self, close: bool) {
        let mut state = lock(&self.state);
        state.closed |= close;
        let Some(active) = state.active.clone() else {
            return;
        };
        active.store(true, Ordering::Release);
        // The transport must observe cancellation or finish within its own timeout.
        drop(
            self.idle
                .wait_while(state, |state| {
                    state
                        .active
                        .as_ref()
                        .is_some_and(|job| Arc::ptr_eq(job, &active))
                })
                .unwrap_or_else(|error| error.into_inner()),
        );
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
