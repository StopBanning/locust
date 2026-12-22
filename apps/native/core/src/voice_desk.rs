//! Shelf wiring for the computer side of browser voice typing.
//! Electron shared/desk-calls.ts:244,269,345–346 / main/desk-host.ts:106–119.
use crate::{
    desk_host::DeskValue,
    voice_host::VoiceHost,
    voice_typing::{MAX_PCM_SAMPLES, Mode, Settings, valid_wav},
};
use serde_json::json;
use std::sync::{Arc, atomic::AtomicBool};

pub(crate) const READY: &str = "voice:ready";
pub(crate) const SETTINGS: &str = "voice:settings-read";
pub(crate) const TRANSCRIBE: &str = "voice:transcribe";
pub(crate) const CANCEL: &str = "voice:cancel";
pub(crate) const PROGRESS: &str = "voice:progress";
pub(crate) const CANCELLED: &str = "Voice typing was cancelled. Nothing was inserted.";
const MODE_CHANGED: &str =
    "Voice typing changed in Settings. Your message is unchanged; press the microphone again.";
const BAD_AUDIO: &str =
    "Voice typing needs a recording of at most one minute. Your message is unchanged.";

// Bound the encoded argument before JSON parsing/base64 decoding. The slack
// covers the envelope and the short mode, not another waveform.
pub(crate) const MAX_WIRE_ARGS: usize = (44 + 2 * MAX_PCM_SAMPLES).div_ceil(3) * 4 + 128;

pub(crate) fn handles(channel: &str) -> bool {
    matches!(channel, READY | SETTINGS | TRANSCRIBE | CANCEL)
}

pub(crate) trait DeskVoice: Send + Sync {
    fn settings(&self) -> Result<Settings, String>;
    fn ready(&self, mode: Option<Mode>) -> bool;
    fn capture_generation(&self) -> u64;
    fn transcribe(
        &self,
        wav: &[u8],
        mode: Option<Mode>,
        cancel: Arc<AtomicBool>,
        generation: u64,
    ) -> Result<String, String>;
}

impl DeskVoice for VoiceHost {
    fn settings(&self) -> Result<Settings, String> {
        VoiceHost::settings(self)
    }

    fn ready(&self, mode: Option<Mode>) -> bool {
        self.ready_selected(mode)
    }

    fn capture_generation(&self) -> u64 {
        VoiceHost::capture_generation(self)
    }

    fn transcribe(
        &self,
        wav: &[u8],
        mode: Option<Mode>,
        cancel: Arc<AtomicBool>,
        generation: u64,
    ) -> Result<String, String> {
        self.transcribe_at_generation(wav, mode, cancel, generation)
    }
}

fn requested_mode(arg: Option<&DeskValue>) -> Result<Option<Mode>, ()> {
    match arg {
        None | Some(DeskValue::Undefined) => Ok(None),
        Some(DeskValue::Json(v)) => v.as_str().and_then(Mode::parse).map(Some).ok_or(()),
        _ => Err(()),
    }
}

pub(crate) fn public_settings(s: Settings) -> DeskValue {
    DeskValue::Json(json!({
        "mode": s.mode.as_str(),
        "hasKey": s.has_key,
        "openaiConsent": s.openai_consent,
    }))
}

pub(crate) fn ready(host: &dyn DeskVoice, args: &[DeskValue]) -> DeskValue {
    let answer = args.len() <= 1 && requested_mode(args.first()).is_ok_and(|mode| host.ready(mode));
    DeskValue::Json(json!(answer))
}

pub(crate) fn transcription_result(result: Result<String, String>) -> DeskValue {
    DeskValue::Json(match result {
        Ok(text) => json!({"ok": true, "text": text}),
        Err(message) => json!({"ok": false, "message": message}),
    })
}

pub(crate) fn capture(args: Vec<DeskValue>) -> Result<(Vec<u8>, Option<Mode>), DeskValue> {
    let mut args = args.into_iter();
    let Some(DeskValue::Bytes(wav)) = args
        .next()
        .filter(|arg| matches!(arg, DeskValue::Bytes(wav) if valid_wav(wav)))
    else {
        return Err(transcription_result(Err(BAD_AUDIO.into())));
    };
    let mode = args.next();
    if args.next().is_none()
        && let Ok(mode) = requested_mode(mode.as_ref())
    {
        return Ok((wav, mode));
    }
    Err(transcription_result(Err(MODE_CHANGED.into())))
}
