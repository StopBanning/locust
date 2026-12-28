//! The window side of dictation and Talk. Audio and transcription are supplied by the platform.

use super::*;
use locust_core::{
    runtime::codex_voice::{self, CallEvent, CallOptions, CallWindow, NativeHost, VoiceCalls},
    voice_audio::{self, Audio, AudioPeer, Recording},
    voice_call_rules::{Target, Teammate as VoiceTeammate},
    voice_transcript::{Speaker, Transcript},
    voice_host::VoiceHost,
    voice_typing::{self, Mode, TranscriptionTransport},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};

struct Capture {
    cancel: Arc<AtomicBool>,
    target: Option<String>,
    /// The owner's capture generation, taken on the window's thread when the audio was handed on: an answer from an
    /// older one is dropped before it reaches the box.
    generation: u64,
    state: CaptureState,
}

/// Allow's consent, written by a worker (voice_host.rs `consent`); the microphone opens only for the same box and
/// generation.
struct Consenting {
    target: Option<String>,
    generation: u64,
    answer: Receiver<Result<(), String>>,
}

enum CaptureOpening {
    Record(Mode, Box<dyn Recording>),
    AskConsent,
}

enum CaptureState {
    Opening(Receiver<Result<CaptureOpening, String>>),
    Recording(Mode, Box<dyn Recording>, RecordingClock),
    Transcribing(Receiver<Result<String, String>>),
}

struct RecordingClock {
    started: f64,
    seconds: u64,
}

struct Talk {
    cancel: Arc<AtomicBool>,
    target: Option<String>,
    conversation: Option<String>,
    state: TalkState,
}

enum TalkState {
    Opening(Receiver<Result<Box<dyn AudioPeer>, String>>, CallOptions),
    Connected(Box<dyn AudioPeer>, CallWindow, bool),
    Closing(CallWindow),
}

#[derive(Clone, Copy, Default, PartialEq)]
struct OrbFrame {
    shown: f32,
    time: f32,
    speaking: bool,
    moving: bool,
}

const CALL_SPEAKING_LEVEL: f32 = 0.08;

impl OrbFrame {
    fn sample(previous: Self, [you, voice]: [f32; 2], now: f64, reduced: bool) -> Self {
        // VoiceCall.tsx:294,331; VoiceOrb.tsx:25–27,48–59. Use the existing voice
        // media poll; no wake is installed by the drawing or while the call is idle.
        let speaking = voice > CALL_SPEAKING_LEVEL;
        let wanted = if speaking { voice } else { you * 0.6 };
        let gain = if wanted > previous.shown { 0.35 } else { 0.12 };
        let shown = if reduced {
            if !previous.moving && (wanted * 10.0).round() == (previous.shown * 10.0).round() {
                previous.shown
            } else {
                wanted
            }
        } else {
            previous.shown + (wanted - previous.shown) * gain
        };
        Self { shown, time: if reduced { 0.0 } else { now as f32 }, speaking, moving: !reduced }
    }
}

struct EndedCall {
    lease: Arc<AtomicBool>,
    target: Option<String>,
    name: Option<String>,
    seconds: u64,
    home: HomeCallWords,
}

#[derive(Default)]
struct HomeCallWords {
    lines: Vec<(&'static str, String)>,
    partial: [String; 2],
    handed: Vec<(String, String)>,
    started: Vec<(String, String, String)>,
}

// VoiceCall.tsx:341 and shell.css:23677,23681,23691,23705.
const CALL_MUTE_GLYPH: f32 = 15.0;
const CALL_STRIP_GAP: f32 = 8.0;
const CALL_HEAD_GAP: f32 = 10.0;
// .lc-call__strip and .lc-call__head/.lc-call__acts (shell.css:23674–23689).
const CALL_STRIP_MAX_WIDTH: f32 = 460.0;
const CALL_STRIP_PAD_X: f32 = 12.0;
const CALL_STRIP_PAD_Y: f32 = 10.0;
const CALL_STRIP_BORDER: f32 = 1.0;
const CALL_STRIP_RADIUS: f32 = 12.0;
const CALL_HEAD_MIN_HEIGHT: f32 = 28.0;
const CALL_ACTION_GAP: f32 = 6.0;
const CALL_TRANSCRIPT_MAX_HEIGHT: f32 = 168.0;
const CALL_SPEAKER_GAP: f32 = 6.0;

impl HomeCallWords {
    fn hear(&mut self, role: &'static str, text: String, said: bool) {
        let index = if role == "you" { 0 } else { 1 };
        if said {
            self.partial[index].clear();
            if !text.trim().is_empty() {
                self.lines.push((role, text.trim().to_owned()));
            }
        } else {
            self.partial[index].push_str(&text);
        }
    }

    fn record_started(&mut self, mission_id: String, name: String, task: String) {
        // liveCall.ts:107–112 only records each actual started task once, up to MAX_CALL_TURNS.
        const MAX_CALL_TURNS: usize = 40;
        if self.started.len() < MAX_CALL_TURNS && !self.started.iter().any(|(id, _, _)| id == &mission_id) {
            self.started.push((mission_id, name, task));
        }
    }

    fn into_box(&self) -> String {
        let lines: Vec<_> = self.lines.iter().map(|(role, words)| (*role, words.as_str())).collect();
        let handed: Vec<_> = self.handed.iter().map(|(to, task)| (to.as_str(), task.as_str())).collect();
        locust_core::voice_call_rules::call_text(&lines, &handed)
    }

    fn draw(&self, ended: Option<&EndedCall>, s: &State, p: &Palette) -> impl Iterator<Item = El> {
        // VoiceCall.tsx:303,354–359; shell.css:23691–23696,23705.
        let l = crate::look::controls::Look::of(p);
        let mut parts = Vec::new();
        if !self.started.is_empty() {
            let label = if ended.is_some() { "What the call handed out" } else { "Handed out on this call" };
            parts.push(col().w_full().key("voice-home-handoffs").role("region").label(label)
                .child(text(label).font(type_::LABEL.mono()).color(l.c("text-secondary")))
                .children(self.started.iter().map(|(id, to, task)| {
                    let status = crate::call_words::todo_status_for(s, id);
                    let mut row = row().key(format!("voice-home-handoff-{id}")).gap(l.t.px("space-2")).w_full().center_y()
                        .child(text(to.clone()).font(type_::VOICE_CALL_SPEAKER).color(l.c("text-primary")).wrap())
                        .child(text(task.clone()).font(type_::VOICE_CALL_LINE).color(l.c("text-secondary")).grow(1.0).wrap())
                        .child(crate::call_words::todo_pill(&l, status));
                    if let Some(ended) = ended {
                        let aria = format!("Open {to}’s conversation: {task}");
                        let lease = ended.lease.clone();
                        let target = ended.target.clone();
                        let id = id.clone();
                        row = row.child(crate::look::controls::button(&l, "Open", crate::look::controls::Tone::Neutral, false)
                            .key(format!("voice-home-handoff-open-{id}")).label(aria)
                            .on_press_tx(move |s: &mut State, tx| {
                                if conversation_draft_key(s) == target &&
                                    s.voice.ended_call.as_ref().is_some_and(|call| Arc::ptr_eq(&call.lease, &lease)
                                        && call.home.started.iter().any(|(mission, _, _)| mission == &id))
                                {
                                    peer_thread::open_mission_by_id(s, id.clone(), tx);
                                }
                            }));
                    }
                    row
                })));
        }
        let ended = ended.is_some();
        let start = if ended { 0 } else { self.lines.len().saturating_sub(3) };
        let mut lines = self.lines[start..].iter().map(|(role, text)| (*role, text.as_str(), false)).collect::<Vec<_>>();
        if !ended {
            lines.extend(["you", "voice"].into_iter().zip(self.partial.iter())
                .filter(|(_, words)| !words.trim().is_empty())
                .map(|(role, words)| (role, words.trim(), true)));
        }
        if !lines.is_empty() {
            // .lc-call__lines: at most 168px, with a scrollbar when the full ended transcript is taller.
            parts.push(col().key("voice-home-lines").max_h(CALL_TRANSCRIPT_MAX_HEIGHT)
                .scroll(rune::ScrollSpec { stick_bottom: true })
                .child(col().w_full().gap(l.t.px("space-2")).children(lines.into_iter().map(|(role, words, partial)| {
                    let (who, ink) = if role == "you" { ("You", "text-secondary") } else { ("ChatGPT", "lime-text") };
                    row().w_full().gap(CALL_SPEAKER_GAP)
                        .child(text(who).font(type_::VOICE_CALL_SPEAKER).color(l.c(ink)))
                        .child(text(words.to_owned()).font(type_::VOICE_CALL_LINE).color(l.c(if partial { "text-muted" } else { "text-primary" })).grow(1.0).wrap())
                }))));
        }
        parts.into_iter()
    }
}

struct LiveWords {
    transcript: Transcript,
    snapshot: serde_json::Value,
}

impl LiveWords {
    fn new(id: String, name: String, after: Option<String>, at: u64) -> Self {
        let transcript = Transcript::new(id, name, after, at);
        let snapshot = transcript.live_snapshot();
        Self { transcript, snapshot }
    }

    fn heard(&mut self, role: &str, words: &str, said: bool) {
        if let Some(speaker) = Speaker::from_wire(role) {
            let at = chrono::Utc::now().timestamp_millis().max(1) as u64;
            if said { self.transcript.said(speaker, words, at); }
            else { self.transcript.delta(speaker, words, at); }
            self.snapshot = self.transcript.live_snapshot();
        }
    }
}

struct PendingAsk {
    id: String,
    question: locust_core::runtime::codex_voice::ConnectorQuestion,
    at: std::time::Instant,
    sent: bool,
}

#[derive(Default)]
pub(super) struct Panel {
    platform: Option<&'static str>,
    pub(super) audio: Option<Arc<dyn Audio>>,
    pub(super) transcriber: Option<Arc<dyn TranscriptionTransport>>,
    secrets: Option<Arc<dyn locust_core::own_models::SecretBox>>,
    service: Option<Arc<VoiceCalls>>,
    capture: Option<Capture>,
    call: Option<Talk>,
    note: Option<String>,
    call_note: Option<String>,
    consent_for: Option<Option<String>>,
    consenting: Option<Consenting>,
    /// The window's one voice typing owner (core voice_host.rs), made once by `host`.
    host: Option<Arc<VoiceHost>>,
    words: Option<LiveWords>,
    questions: Vec<PendingAsk>,
    call_name: Option<String>,
    call_clock: Option<RecordingClock>,
    /// Codex's answer is in and the connection is coming up, or has: `AudioPeer::link` says which.
    call_answered: bool,
    call_working: bool,
    call_muted: bool,
    orb_frame: OrbFrame,
    home_words: HomeCallWords,
    ended_call: Option<EndedCall>,
}

impl Panel {
    /// The paired Electron scenes describe a Mac. Draw that host's mic without offering real audio.
    /// The platform this panel was told it runs on; `None` means the host's.
    #[cfg(test)]
    pub(crate) fn stated_platform(&self) -> Option<&'static str> {
        self.platform
    }

    #[cfg(test)]
    pub(crate) fn runs_on(&mut self, platform: &'static str) {
        self.platform = Some(platform);
    }

    #[cfg(test)]
    pub(crate) fn calls_through(&mut self, service: VoiceCalls) {
        self.service = Some(Arc::new(service));
    }

    /// A panel on `platform` with a stand-in service and keychain, and no audio.
    #[cfg(test)]
    pub(crate) fn typing_test(
        platform: &'static str,
        transcriber: Arc<dyn TranscriptionTransport>,
        secrets: Arc<dyn locust_core::own_models::SecretBox>,
    ) -> Self {
        let mut panel = Self::default();
        panel.platform = Some(platform);
        panel.transcriber = Some(transcriber);
        panel.secrets = Some(secrets);
        panel
    }

    #[cfg(any(test, feature = "tooling"))]
    pub(super) fn picture() -> Self {
        let mut panel = Self::default();
        panel.platform = Some("darwin");
        panel
    }

    /// Live app panel: wires real HTTPS transcription and native audio hardware.
    pub(super) fn live() -> Self {
        let mut panel = Self::default();
        panel.audio = Some(Arc::new(crate::voice_hw::NativeAudio::new()));
        panel.transcriber = Some(Arc::new(
            locust_core::voice_http::UreqTranscriptionTransport::new(),
        ));
        panel
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(capture) = &self.capture {
            capture.cancel.store(true, Ordering::Release);
        }
        if let Some(call) = &self.call {
            call.cancel.store(true, Ordering::Release);
        }
        if let Some(service) = &self.service {
            service.dispose();
        }
        if let Some(host) = &self.host {
            host.dispose_now();
        }
    }
}

/// The window's one voice typing owner (voice_host.rs), made once with the store, the keychain, the platform and the
/// transport this window already chose; making it opens no file, keychain or connection. None without a store or a
/// transcription service: then voice typing refuses as it did, and nothing reads the settings directly instead.
pub(super) fn host(s: &mut State) -> Option<Arc<VoiceHost>> {
    if s.voice.host.is_none() {
        let store = s.data.clone()?;
        let http = s.voice.transcriber.clone()?;
        let secrets = s.voice.secrets.clone().unwrap_or_else(locust_core::own_models::secrets);
        s.voice.host = Some(Arc::new(VoiceHost::new(store, secrets, platform(s), http)));
    }
    s.voice.host.clone()
}

/// Quit: the owner refuses new work and drops any late answer, without waiting on the network or a save.
pub(super) fn dispose(s: &mut State) {
    if let Some(capture) = s.voice.capture.take() {
        capture.cancel.store(true, Ordering::Release);
    }
    s.voice.consenting = None;
    if let Some(host) = &s.voice.host {
        host.dispose_now();
    }
}

/// Tests: the keychain and platform the owner is made with.
#[cfg(test)]
pub(crate) fn use_for_test(s: &mut State, secrets: Arc<dyn locust_core::own_models::SecretBox>, platform: &'static str) {
    s.voice.secrets = Some(secrets);
    s.voice.platform = Some(platform);
}

fn platform(s: &State) -> &'static str {
    s.voice.platform.unwrap_or(if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(windows) {
        "win32"
    } else {
        "linux"
    })
}

// VoiceButton.tsx:89, for both an empty result and a capture with no samples.
const NO_WORDS: &str = "No words were heard. Your message is unchanged; try again.";

fn mic(s: &mut State, tx: &mut Tx) {
    if s.data.is_none() {
        return;
    }
    if s.voice.call.is_some() || s.voice.consent_for.is_some() || s.voice.consenting.is_some() {
        return;
    }
    s.voice.note = None;
    match s.voice.capture.take() {
        Some(capture) => match capture.state {
            CaptureState::Recording(mode, recording, _) => {
                let Some(host) = host(s) else {
                    return;
                };
                // The generation is taken here, on the window's thread, before the audio leaves it.
                let generation = host.capture_generation();
                let cancel = capture.cancel.clone();
                let (send, receive) = mpsc::channel();
                std::thread::spawn(move || {
                    let outcome = recording.finish().and_then(|samples| {
                        let wav = voice_typing::wav(&samples).ok_or(NO_WORDS)?;
                        host.transcribe_at_generation(&wav, Some(mode), cancel, generation)
                    });
                    let _ = send.send(outcome);
                });
                s.voice.capture = Some(Capture {
                    state: CaptureState::Transcribing(receive),
                    generation,
                    ..capture
                });
            }
            _ => s.voice.capture = Some(capture),
        },
        None => {
            let Some(audio) = s.voice.audio.clone() else {
                s.voice.note = Some("Voice typing needs native microphone support.".into());
                return;
            };
            let Some(host) = host(s).filter(|_| s.voice.transcriber.is_some()) else {
                s.voice.note = Some("Voice typing needs a transcription service in Locust.".into());
                return;
            };
            let cancel = Arc::new(AtomicBool::new(false));
            let cancelled = cancel.clone();
            let platform = platform(s);
            let generation = host.capture_generation();
            let (send, receive) = mpsc::channel();
            std::thread::spawn(move || {
                // The owner reads the settings, on this worker (voice_host.rs `settings`).
                let settings = match host.settings() {
                    Ok(settings) => settings,
                    Err(why) => {
                        let _ = send.send(Err(why));
                        return;
                    }
                };
                let result = if settings.mode != Mode::OpenAi {
                    Err(voice_typing::local_only(platform))
                } else if !settings.has_key {
                    Err("Add your OpenAI API key in Settings > General. Your message is unchanged.".into())
                } else if !settings.openai_consent {
                    Ok(CaptureOpening::AskConsent)
                } else {
                    voice_audio::open_recording(audio.as_ref(), &cancelled)
                        .map(|recording| CaptureOpening::Record(settings.mode, recording))
                };
                let _ = send.send(result);
            });
            s.voice.capture = Some(Capture {
                cancel,
                target: conversation_draft_key(s),
                generation,
                state: CaptureState::Opening(receive),
            });
        }
    }
    tx.wake_after(Duration::from_millis(25));
}

const OPENAI_ASK: &str = "Voice typing will send your recordings to OpenAI using your API key. OpenAI API charges apply. Allow this for future recordings?";

fn allow_openai(s: &mut State, tx: &mut Tx) {
    let Some(target) = s.voice.consent_for.take() else { return };
    s.voice.note = None;
    if target != conversation_draft_key(s) || s.voice.call.is_some() {
        return;
    }
    let Some(host) = host(s) else { return };
    // Consent is written by a worker; the poll opens the microphone (`poll_consent`).
    let generation = host.capture_generation();
    let (send, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(host.consent().map(|_| ()));
    });
    s.voice.consenting = Some(Consenting { target, generation, answer });
    tx.wake_after(Duration::from_millis(25));
}

/// Allow's answer: the microphone opens only if the same box and the same generation are still there.
fn poll_consent(s: &mut State, tx: &mut Tx) -> bool {
    let Some(consenting) = &s.voice.consenting else { return false };
    let answer = match consenting.answer.try_recv() {
        Err(TryRecvError::Empty) => return false,
        Ok(answer) => answer,
        Err(TryRecvError::Disconnected) => Err("Voice typing could not open the microphone.".into()),
    };
    let Some(consenting) = s.voice.consenting.take() else { return false };
    match answer {
        Ok(()) => {
            let same = consenting.target == conversation_draft_key(s)
                && s.voice.host.as_ref().is_some_and(|host| host.capture_generation() == consenting.generation);
            if same && s.voice.call.is_none() && s.voice.capture.is_none() {
                mic(s, tx);
            }
        }
        Err(why) => s.voice.note = Some(why),
    }
    true
}

#[cfg(test)]
#[path = "voice_mic_consent_tests.rs"]
mod mic_consent_tests;

#[cfg(test)]
#[path = "voice_owner_tests.rs"]
mod voice_owner_tests;

pub(super) fn cancel(s: &mut State) -> bool {
    if s.voice.consent_for.take().is_some() || s.voice.consenting.take().is_some() {
        s.voice.note = None;
        return true;
    }
    let Some(capture) = s.voice.capture.take() else {
        return false;
    };
    capture.cancel.store(true, Ordering::Release);
    // Stop marks only the job running at this press, and waits for nothing (voice_host.rs `cancel_now`).
    if let Some(host) = &s.voice.host {
        host.cancel_now();
    }
    s.voice.note = None;
    true
}

fn poll_capture(s: &mut State, now: f64) -> bool {
    if s.voice.consent_for.as_ref().is_some_and(|target| *target != conversation_draft_key(s)) {
        s.voice.consent_for = None;
        s.voice.note = None;
        return true;
    }
    let Some(mut capture) = s.voice.capture.take() else {
        return false;
    };
    if capture.target != conversation_draft_key(s) {
        capture.cancel.store(true, Ordering::Release);
        return true;
    }
    let note = match &mut capture.state {
        CaptureState::Opening(receive) => match receive.try_recv() {
            Ok(Ok(CaptureOpening::Record(mode, recording))) => {
                capture.state = CaptureState::Recording(mode, recording, RecordingClock { started: now, seconds: 0 });
                s.voice.capture = Some(capture);
                return true;
            }
            Ok(Ok(CaptureOpening::AskConsent)) => {
                s.voice.consent_for = Some(capture.target);
                Some(OPENAI_ASK.into())
            }
            Ok(Err(why)) => Some(why),
            Err(TryRecvError::Disconnected) => {
                Some("Voice typing could not open the microphone.".into())
            }
            Err(TryRecvError::Empty) => {
                s.voice.capture = Some(capture);
                return false;
            }
        },
        CaptureState::Transcribing(receive) => match receive.try_recv() {
            // An answer from an older generation (a save or a Stop came since) puts nothing in the box.
            Ok(Ok(_)) if s.voice.host.as_ref().is_some_and(|host| host.capture_generation() != capture.generation) => None,
            Ok(Ok(words)) if words.trim().is_empty() => Some(NO_WORDS.into()),
            Ok(Ok(words)) => {
                let (start, end) = s.draft.range();
                let (text, cursor) = voice_typing::insert_text(
                    &s.draft.text,
                    &words,
                    start,
                    end,
                    native::MAX_PROMPT_LENGTH,
                );
                // Through the box's own insert, so its pills and marks around the words are kept.
                let inserted = &text[start..cursor];
                if !inserted.is_empty() {
                    s.draft.insert(inserted);
                    // Composer.tsx:2298–2303 returns focus with the caret after the new words.
                    s.draft.focused = true;
                }
                None
            }
            Ok(Err(why)) => Some(why),
            Err(TryRecvError::Disconnected) => {
                Some("Voice typing could not finish. Your message is unchanged.".into())
            }
            Err(TryRecvError::Empty) => {
                s.voice.capture = Some(capture);
                return false;
            }
        },
        CaptureState::Recording(_, _, clock) => {
            let seconds = (now - clock.started).max(0.0).floor() as u64;
            let changed = clock.seconds != seconds;
            clock.seconds = seconds;
            s.voice.capture = Some(capture);
            return changed;
        }
    };
    s.voice.note = note;
    true
}

#[cfg(test)]
#[path = "voice_talk_choice_tests.rs"]
mod talk_choice_tests;

fn call_options(s: &State, store: &store::Store) -> Option<CallOptions> {
    let (teammate, conversation) = selected_conversation(s)?;
    // Where the conversation runs, as its other panels have it (App.tsx hands the call its own workspace).
    let folder = crate::thread_view::conversation_folder(s)?;
    let voice_teammate = (!native::is_nobody(teammate)).then(|| {
        let voice = locust_core::people::team(store).ok().and_then(|team| {
            team["teammates"]
                .as_array()?
                .iter()
                .find(|entry| entry["teammateId"] == teammate.id)?["voice"]
                .as_str()
                .filter(|voice| locust_core::voice_call_rules::is_voice(voice))
                .map(str::to_owned)
        });
        VoiceTeammate {
            target: Target {
                teammate_id: teammate.id.clone(),
                conversation_id: conversation.conversation_id.clone(),
            },
            name: teammate.name.clone(),
            role: Some(teammate.role.clone()),
            runtime: teammate
                .runtime
                .as_deref()
                .map(engine::runtime_name)
                .unwrap_or("its own AI agent")
                .into(),
            voice,
        }
    });
    Some(CallOptions {
        folder,
        offer: String::new(),
        teammate: voice_teammate,
        voice: Some(locust_core::talk_shortcut::chosen_voice(store)
            .unwrap_or_else(|| crate::voice_settings::DEFAULT_TALK_VOICE.to_owned())),
        preview: None,
        connectors: true,
        anchor_turn: s
            .ledger
            .as_ref()
            .map(|pane| pane.snapshot.tip.clone())
            .filter(|tip| !tip.is_empty())
            .or(conversation.conversation_id.clone()),
    })
}

/// Why no call can be placed from here: voice-call.ts:231-239 `available()`, which VoiceCall.tsx:284-292 asks before it
/// draws Talk. First whether this window's audio can carry one, which in Electron is the browser's own WebRTC.
fn call_refusal(s: &State) -> Option<String> {
    if !s.voice.audio.as_ref().is_some_and(|audio| audio.can_call()) {
        return Some("Talk needs native microphone, playback and WebRTC support.".into());
    }
    if let Some(managed) = codex_voice::call_policy_refusal(false) {
        return Some(managed);
    }
    if !call_has_a_folder(s) {
        return Some("Pick a folder first.".into());
    }
    // Still being checked, or not asked yet, is not ready: Electron draws nothing until the answer is in.
    (codex_ready(s) != Some(true)).then(|| codex_voice::MISSING_CODEX.into())
}

fn call_has_a_folder(s: &State) -> bool {
    crate::thread_view::conversation_folder(s).is_some()
        || s.ledger.as_ref().is_some_and(|pane| pane.header.folder.is_some())
        || s.home.folder_path.is_some()
}

/// Whether Codex can carry a call; None until the look for agents has said.
fn codex_ready(s: &State) -> Option<bool> {
    s.settings_panel.agents.as_ref()
        .map(|found| found.iter().any(|agent| agent.id == "codex" && composer_wiring::usable(agent)))
}

/// The window's part of `call_refusal`, for a paired browser that asks whether Talk is ready.
pub(crate) fn talk_facts(s: &State) -> crate::phone_section::TalkFacts {
    crate::phone_section::TalkFacts {
        carries: locust_core::voice_audio::talk_runs_on(platform(s)) && s.voice.audio.as_ref().is_some_and(|audio| audio.can_call()),
        folder: call_has_a_folder(s),
        codex: codex_ready(s),
    }
}

/// What the last look for agents said of Codex, for a test.
#[cfg(test)]
pub(crate) fn codex_answered(s: &mut State, ready: bool) {
    use locust_core::agents::{Auth, Found, Probe};
    s.settings_panel.agents = Some(vec![Found {
        id: "codex".into(), display_name: "Codex CLI".into(), installed: true, version: Some("1.0.0".into()),
        auth: if ready { Auth::Authenticated } else { Auth::Unauthenticated }, ready,
        status: if ready { Probe::Ready } else { Probe::AuthRequired },
        unsupported_note: None, through_cli: false, checking: false,
    }]);
}

/// The window's one owner of calls, a voice's first hello among them: it holds a hello back while a call is on.
fn calls(s: &mut State) -> Option<Arc<VoiceCalls>> {
    if s.voice.service.is_none() {
        let host = NativeHost::new(s.data.clone()?, std::env::current_exe().ok()?);
        s.voice.service = Some(Arc::new(VoiceCalls::new(Arc::new(host))));
    }
    s.voice.service.clone()
}

/// What places a voice's first hello (voice-call.ts:241-259): the calls' owner, and the folder Codex starts in.
pub(super) fn hello_calls(s: &mut State) -> Option<(Arc<VoiceCalls>, std::path::PathBuf)> {
    let folder = crate::thread_view::conversation_folder(s)
        .or_else(|| s.home.folder_path.clone().map(Into::into)).unwrap_or_default();
    Some((calls(s)?, folder))
}

fn talk(s: &mut State, tx: &mut Tx) {
    if s.voice.consent_for.take().is_some() {
        s.voice.note = None;
    }
    if let Some(mut call) = s.voice.call.take() {
        call.cancel.store(true, Ordering::Release);
        if let Some(service) = &s.voice.service {
            service.stop();
        }
        if call.target == conversation_draft_key(s) && !matches!(call.state, TalkState::Closing(_)) {
            remember_ended_call(s, &call);
        }
        if let TalkState::Connected(_, window, _) = call.state {
            call.state = TalkState::Closing(window);
            s.voice.call = Some(call);
        }
        s.voice.questions.clear();
        s.voice.words = None;
        tx.wake_after(Duration::from_millis(25));
        return;
    }
    cancel(s);
    if let Some(why) = call_refusal(s) {
        s.voice.call_note = Some(why);
        return;
    }
    let Some(audio) = s.voice.audio.clone() else { return };
    let Some(store) = s.data.clone() else { return };
    let Some(options) = call_options(s, &store) else {
        s.voice.call_note = Some("Pick a folder first.".into());
        return;
    };
    if calls(s).is_none() {
        return;
    }
    s.voice.call_note = None;
    let (send, receive) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancelled = cancel.clone();
    std::thread::spawn(move || {
        let _ = send.send(audio.call(&cancelled));
    });
    s.voice.ended_call = None;
    s.voice.call_working = false;
    s.voice.call_muted = false;
    s.voice.home_words = HomeCallWords::default();
    s.voice.call_clock = None;
    s.voice.call_name = options.teammate.as_ref().map(|teammate| teammate.name.clone());
    s.voice.call = Some(Talk {
        cancel,
        target: conversation_draft_key(s),
        conversation: selected_conversation(s)
            .and_then(|(_, conversation)| conversation.conversation_id.clone()),
        state: TalkState::Opening(receive, options),
    });
    tx.wake_after(Duration::from_millis(25));
}

fn remember_ended_call(s: &mut State, call: &Talk) {
    s.voice.orb_frame = OrbFrame::default();
    s.voice.ended_call = Some(EndedCall {
        lease: call.cancel.clone(),
        target: call.target.clone(),
        name: s.voice.call_name.take(),
        seconds: s.voice.call_clock.take().map_or(0, |clock| clock.seconds),
        home: std::mem::take(&mut s.voice.home_words),
    });
}

fn poll_call(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if s.voice.ended_call.as_ref().is_some_and(|call| call.target != conversation_draft_key(s)) {
        s.voice.ended_call = None;
    }
    let Some(mut call) = s.voice.call.take() else {
        return false;
    };
    if call.target != conversation_draft_key(s) && !matches!(call.state, TalkState::Closing(_)) {
        s.voice.call = Some(call);
        talk(s, tx);
        return true;
    }
    let mut changed = false;
    let mut ended = false;
    match &mut call.state {
        TalkState::Opening(receive, options) => match receive.try_recv() {
            Ok(Ok(peer)) => {
                options.offer = peer.offer().to_owned();
                let Some(service) = &s.voice.service else {
                    return true;
                };
                match service.start(options.clone()) {
                    Ok(window) => {
                        s.voice.words = options.teammate.as_ref().map(|teammate| LiveWords::new(
                            teammate.target.teammate_id.clone(), teammate.name.clone(), options.anchor_turn.clone(),
                            chrono::Utc::now().timestamp_millis().max(1) as u64,
                        ));
                        s.voice.call_answered = false;
                        call.state = TalkState::Connected(peer, window, false);
                    }
                    Err(why) => {
                        s.voice.call_note = Some(why);
                        ended = true;
                    }
                }
                changed = true;
            }
            Ok(Err(why)) => {
                s.voice.call_note = Some(why);
                ended = true;
            }
            Err(TryRecvError::Disconnected) => {
                s.voice.call_note = Some("Talk could not open the microphone.".into());
                ended = true;
            }
            Err(TryRecvError::Empty) => {}
        },
        TalkState::Connected(peer, window, connected) => {
            if !*connected && !s.voice.call_answered {
                match window.started.try_recv() {
                    Ok(Ok(sdp)) => match peer.accept(&sdp) {
                        Ok(()) => s.voice.call_answered = true,
                        Err(why) => {
                            s.voice.call_note = Some(why);
                            ended = true;
                        }
                    },
                    Ok(Err(why)) => {
                        s.voice.call_note = Some(why);
                        ended = true;
                    }
                    Err(TryRecvError::Disconnected) => {
                        s.voice.call_note = Some("Talk could not start.".into());
                        ended = true;
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }
            if s.voice.call_answered {
                // voiceCall.ts:147-187. "Calling…" stays until the connection is up, and a lost one ends the call.
                match peer.link() {
                    voice_audio::CallLink::Connecting => {}
                    voice_audio::CallLink::Connected if !*connected => {
                        *connected = true;
                        changed = true;
                        s.voice.call_clock = Some(RecordingClock { started: now, seconds: 0 });
                    }
                    voice_audio::CallLink::Connected => {}
                    voice_audio::CallLink::Ended(why) => {
                        s.voice.call_note = Some(why.into());
                        ended = true;
                    }
                }
            }
            if *connected {
                let levels = peer.take_levels();
                if s.voice.call_name.is_none() {
                    let next = OrbFrame::sample(s.voice.orb_frame, levels, now, s.reduced_motion.get());
                    changed |= s.voice.orb_frame != next;
                    s.voice.orb_frame = next;
                } else {
                    // A named call needs only the face's responding bit, not the animated Home orb.
                    let speaking = levels[1] > CALL_SPEAKING_LEVEL;
                    changed |= s.voice.orb_frame.speaking != speaking;
                    s.voice.orb_frame.speaking = speaking;
                }
            }
            if let Some(clock) = &mut s.voice.call_clock {
                let seconds = (now - clock.started).max(0.0).floor() as u64;
                changed |= clock.seconds != seconds;
                clock.seconds = seconds;
            }
            while let Ok(event) = window.events.try_recv() {
                match event {
                    CallEvent::Partial(role, text) => {
                        if let Some(words) = &mut s.voice.words { words.heard(role, &text, false); }
                        if s.voice.call_name.is_none() { s.voice.home_words.hear(role, text, false); }
                    }
                    CallEvent::Said(role, text) => {
                        if let Some(words) = &mut s.voice.words { words.heard(role, &text, true); }
                        if s.voice.call_name.is_none() { s.voice.home_words.hear(role, text, true); }
                    }
                    CallEvent::Handed { to, task } => {
                        if s.voice.call_name.is_none() { s.voice.home_words.handed.push((to, task)); }
                    },
                    CallEvent::HandedStarted { mission_id, name, task } => {
                        if s.voice.call_name.is_none() {
                            s.voice.home_words.record_started(mission_id, name, task);
                        }
                    },
                    CallEvent::Working(working) => s.voice.call_working = working,
                    CallEvent::Asks { id, question } => s.voice.questions.push(PendingAsk { id, question, at: std::time::Instant::now(), sent: false }),
                    CallEvent::Asked { id, .. } => s.voice.questions.retain(|ask| ask.id != id),
                    CallEvent::Ended(why) => {
                        if why.is_some() {
                            s.voice.call_note = why;
                        }
                        ended = true;
                    }
                    CallEvent::Error(why) => s.voice.call_note = Some(why),
                }
                changed = true;
            }
        }
        TalkState::Closing(window) => {
            loop {
                match window.events.try_recv() {
                    Ok(CallEvent::Ended(_)) | Err(TryRecvError::Disconnected) => {
                        ended = true;
                        break;
                    }
                    Ok(CallEvent::HandedStarted { mission_id, name, task }) => {
                        if let Some(receipt) = s.voice.ended_call.as_mut().filter(|receipt|
                            receipt.name.is_none() && Arc::ptr_eq(&receipt.lease, &call.cancel))
                        {
                            receipt.home.record_started(mission_id, name, task);
                            changed = true;
                        }
                    }
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => break,
                }
            }
        }
    }
    if ended {
        if call.target == conversation_draft_key(s) && matches!(call.state, TalkState::Connected(_, _, true)) {
            remember_ended_call(s, &call);
        }
        call.cancel.store(true, Ordering::Release);
        if let Some(service) = &s.voice.service {
            service.stop();
        }
        s.voice.questions.clear();
        s.voice.words = None;
        wake_ledger_pane(s, now, tx);
    } else {
        s.voice.call = Some(call);
    }
    changed || ended
}

pub(super) fn tick(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let consent = poll_consent(s, tx);
    let capture = poll_capture(s, now);
    let call = poll_call(s, now, tx);
    let settings = crate::voice_settings::poll(s);
    if s.voice.capture.is_some() || s.voice.call.is_some() || s.voice.consenting.is_some()
        || crate::voice_settings::waiting(s)
    {
        tx.wake_after(Duration::from_millis(25));
    }
    consent || capture || call || settings
}

/// The live call belongs only to the conversation from which Talk was pressed.
pub(super) fn live_thread_call(s: &State) -> Option<&serde_json::Value> {
    let call = s.voice.call.as_ref()?;
    if call.target != conversation_draft_key(s) || !matches!(call.state, TalkState::Connected(_, _, true)) {
        return None;
    }
    s.voice.words.as_ref().map(|words| &words.snapshot)
}

pub(super) fn calling(s: &State, id: &str) -> bool {
    s.voice.call.as_ref().is_some_and(|call| {
        call.conversation.as_deref() == Some(id)
            && matches!(call.state, TalkState::Connected(_, _, true))
    })
}

/// VoiceCall.tsx `VOICE_CALL_TITLE`.
pub(super) const VOICE_CALL_TITLE: &str =
    "Talk with ChatGPT’s voice. It can read this folder and change nothing.";

pub(super) fn controls(s: &State, p: &Palette) -> Vec<El> {
    // VoiceButton.tsx:145–150 keeps the icon on macOS and Windows, even without a usable bridge.
    if !matches!(platform(s), "darwin" | "win32") {
        return Vec::new();
    }
    let unavailable = s.demo || s.voice.audio.is_none();
    let capture = s.voice.capture.as_ref().map(|capture| &capture.state);
    let recording = matches!(capture, Some(CaptureState::Recording(..)));
    let busy = matches!(capture, Some(CaptureState::Opening(_) | CaptureState::Transcribing(_)))
        || s.voice.consent_for.is_some() || s.voice.consenting.is_some();
    let queue_waiting = turn_running(s) && queue_key_now(s)
        .is_some_and(|key| s.queue_rows.iter().any(|row| row.key == key));
    let disabled = unavailable || s.voice.transcriber.is_none() || busy || queue_waiting;
    // VoiceButton.tsx keeps the accessible name stable while opening or typing. Only recording changes the action.
    let (mic_label, mic_help) = if recording {
        ("Stop voice typing", "Stop and insert the words. Esc cancels.")
    } else {
        ("Voice typing", "Type with your microphone")
    };
    let mic_word = match capture {
        Some(CaptureState::Opening(_)) => Some("Starting…".into()),
        Some(CaptureState::Transcribing(_)) => Some("Typing…".into()),
        Some(CaptureState::Recording(_, _, clock)) => Some(format!("{}:{:02}", clock.seconds / 60, clock.seconds % 60)),
        None => None,
    };
    let l = crate::look::controls::Look::of(p);
    let mic_look = if recording { VoiceLook::Recording } else if disabled { VoiceLook::Disabled } else { VoiceLook::Rest };
    let mic_button = voice_control(&l, &crate::look::icons::MIC, mic_word.as_deref(), mic_label, mic_help, mic_look)
        .key("voice-typing")
        .cursor(if disabled { rune::Cursor::Default } else { rune::Cursor::Pointer })
        // VoiceButton.tsx:150 prevents pointer focus theft, but keyboard activation still works.
        .keeps_text_selection().preserve_focus_on_press(true)
        .focusable(!disabled).checked(recording)
        // Off, it still takes its own press (`hit`), as a disabled button does: the box behind it starts typing on one.
        // The CSS flex gap still exists during consent: VoiceButton.tsx:152 emits an empty span.
        .children(s.voice.consent_for.is_some().then(|| el().size(0.0, 0.0)));
    let mut controls = vec![if disabled { mic_button.disabled(true).hit() } else { mic_button.on_press_tx(mic) }];
    // A call that is on keeps its button, which ends it.
    if !unavailable && (s.voice.call.is_some() || call_refusal(s).is_none()) {
        let on = s.voice.call.as_ref().is_some_and(|call| !matches!(call.state, TalkState::Closing(_)));
        let (label, help) = if on {
            ("End the voice call", "End the call".to_owned())
        } else if let Some((teammate, _)) =
            selected_conversation(s).filter(|(teammate, _)| !crate::pages::is(s, crate::pages::Page::Home) && !native::is_nobody(teammate))
        {
            let name = &teammate.name;
            ("Talk", format!("Talk to {name}. What you ask goes to {name} in this conversation; the voice is ChatGPT’s."))
        } else {
            ("Talk", VOICE_CALL_TITLE.to_owned())
        };
        let call_look = if on { VoiceLook::OnCall } else { VoiceLook::Rest };
        let target = conversation_draft_key(s);
        let lease = s.voice.call.as_ref().map(|call| call.cancel.clone());
        let closing = lease.is_some() && !on;
        controls.push(voice_control(&l, &crate::look::icons::WAVEFORM, None, label, &help, call_look)
            .key("talk")
            .focusable(!closing).checked(on).disabled(closing)
            .on_press_tx(move |s: &mut State, tx| {
                if target == conversation_draft_key(s) && same_call(s, lease.as_ref()) {
                    talk(s, tx);
                }
            }));
    }
    controls
}

/// How a voice button stands: at rest, recording (`.lc-voice__button.is-recording`) or on a call (`.lc-call__button.is-on`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum VoiceLook {
    Rest,
    Disabled,
    Recording,
    OnCall,
}

/// A voice button in the box, as Electron's `.lc-control` draws it (shell.css): a 17 glyph in `text-secondary` with 4 by
/// 6 of padding and the control's radius; recording, `text-primary` on the hover surface with a ring in the text's
/// colour; on a call, lime text on a lime tint with a lime ring. Its words are its name for a screen reader and its
/// hover; the glyph is all it draws, but for the word it says while busy.
pub(super) fn voice_control(
    l: &crate::look::controls::Look,
    glyph: &'static rune::Icon,
    busy_word: Option<&str>,
    label: &str,
    help: &str,
    look: VoiceLook,
) -> El {
    let (ink, fill, ring) = match look {
        VoiceLook::Rest => (l.c("text-secondary"), None, None),
        VoiceLook::Disabled => (l.c("text-muted"), None, None),
        VoiceLook::Recording => (l.c("text-primary"), Some(l.c("hover-surface")), Some(l.c("text-primary"))),
        VoiceLook::OnCall => (l.c("lime-text"), Some(l.c("lime-tint")), Some(l.c("lime-border"))),
    };
    // VoiceButton.tsx:151 and shell.css:9095–9108,23659.
    const GLYPH: f32 = 17.0;
    let mut button = row()
        .py(l.t.px("space-2"))
        .px(l.t.px("space-3"))
        .gap(l.t.px("space-2"))
        .center_y()
        .radius(l.t.px("radius-control"))
        // tokens.css:1006–1014, keyboard only.
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(crate::look::controls::glyph(l, glyph, GLYPH, Some(ink)))
        .children(busy_word.map(|word| text(word.to_owned()).font(l.ty.control.lh(l.ty.control.size * type_::LEADING).features("'tnum' 1")).color(ink)))
        .role("button")
        .label(label.to_owned())
        .description(help.to_owned())
        .help(help.to_owned());
    button = match fill {
        Some(fill) => button.fill(fill),
        None if look == VoiceLook::Disabled => button,
        None => button.hover(l.c("hover-surface")),
    };
    if let Some(ring) = ring {
        button = button.box_shadow(rune::Shadow { spread: 1.0, color: ring, inset: true, ..Default::default() });
    }
    button
}

fn same_call(s: &State, lease: Option<&Arc<AtomicBool>>) -> bool {
    match (s.voice.call.as_ref(), lease) {
        (None, None) => true,
        (Some(call), Some(lease)) => !matches!(call.state, TalkState::Closing(_)) && Arc::ptr_eq(&call.cancel, lease),
        _ => false,
    }
}

// shell.css:9095–9112,9123–9130,23688–23690.
fn strip_control(l: &crate::look::controls::Look, label: &str, ink: &str, boxed: bool, glyph: Option<&'static rune::Icon>) -> El {
    let mut control = row().center_y().gap(CALL_ACTION_GAP)
        .px(l.t.px("space-3")).py(l.t.px("space-2")).radius(l.t.px("radius-control"))
        .hover(l.c("hover-surface")).cursor(rune::Cursor::Pointer)
        .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring")).role("button").label(label.to_owned())
        .children(glyph.map(|icon| rune::icon(icon, CALL_MUTE_GLYPH).color(l.c(ink)).a11y_hidden()))
        .child(text(label.to_owned()).font(l.ty.control).color(l.c(ink)));
    if boxed {
        control = control.fill(l.c("bg-control")).border(CALL_STRIP_BORDER, l.c("border-control"))
            .border_layout().hover_border(l.c("border-hover"));
    }
    control
}

/// VoiceCall.tsx:301,327–331: only a named call wears its teammate's full face.
fn call_teammate_face(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    use crate::look::bot_stage::PresenceDot;
    use crate::look::faces::{self, BotFaceOpts};
    use locust_core::bot_rig::{BotMotionLevel, FaceActivity};

    s.voice.call_name.as_ref()?;
    let (mate, _) = selected_conversation(s).filter(|(mate, _)| !native::is_nobody(mate))?;
    let waiting = !s.voice.questions.is_empty();
    let (activity, presence) = if waiting {
        (FaceActivity::Waiting, Some(PresenceDot::Waiting))
    } else if s.voice.call_working {
        (FaceActivity::Working, Some(PresenceDot::Working))
    } else if s.voice.orb_frame.speaking {
        (FaceActivity::Responding, None)
    } else {
        (FaceActivity::Idle, None)
    };
    Some(faces::bot_face(s, "voice-call-teammate", &mate.id, CALL_HEAD_MIN_HEIGHT, BotFaceOpts {
        activity,
        presence,
        motion: BotMotionLevel::Full,
        a11y_label: Some(&mate.name),
        ..Default::default()
    }, l))
}

/// The same live piece that call_words mounts in the message column.
/// call_notices instead mounts the piece at the composer for an empty thread.
fn waiting_thread_card(s: &State) -> Option<String> {
    live_thread_call(s)?;
    if s.ledger.as_ref().is_none_or(|pane| pane.items.is_empty()) {
        return None;
    }
    s.voice.questions.first().map(|ask| format!("voice-question-{}", ask.id))
}

fn call_strip(s: &State, p: &Palette) -> Option<El> {
    let l = crate::look::controls::Look::of(p);
    let target = conversation_draft_key(s);
    // Reserving the strip in the stack keeps the same room above the composer that Electron's
    // --lc-call-room supplies to its absolutely positioned strip (shell.css:23672–23680).
    let strip = col().key("voice-call-strip").role("region").label("Voice call")
        .w_full().max_w(CALL_STRIP_MAX_WIDTH).self_end()
        .px(CALL_STRIP_PAD_X).py(CALL_STRIP_PAD_Y).gap(CALL_STRIP_GAP)
        .radius(CALL_STRIP_RADIUS).fill(l.c("bg-control")).border(CALL_STRIP_BORDER, l.c("border-control")).border_layout();
    let group = row().key("voice-call-head").w_full().gap(CALL_HEAD_GAP).min_h(CALL_HEAD_MIN_HEIGHT).center_y();
    let acts = row().key("voice-call-actions").gap(CALL_ACTION_GAP).center_y().shrink_weight(0.0);
    let status = |word: String| text(word).key("voice-call-status")
        .font(type_::LABEL.features("'tnum' 1")).color(l.c("text-secondary")).grow(1.0).shrink().min_w(0.0).truncate();
    if let Some(call) = s.voice.call.as_ref().filter(|call|
        call.target == target && !matches!(call.state, TalkState::Closing(_)))
    {
        let live = matches!(call.state, TalkState::Connected(_, _, true));
        let name = s.voice.call_name.as_deref();
        let word = if !live {
            name.map_or("Calling…".into(), |name| format!("Calling {name}…"))
        } else if !s.voice.questions.is_empty() {
            "Waiting for you to allow it".into()
        } else if s.voice.call_working {
            name.map_or("Working on it…".into(), |name| format!("{name} is on it…"))
        } else if name.is_none() && s.voice.orb_frame.speaking {
            "ChatGPT is speaking".into()
        } else if s.voice.call_muted {
            "Muted".into()
        } else {
            "Listening".into()
        };
        let word = if live {
            let seconds = s.voice.call_clock.as_ref().map_or(0, |clock| clock.seconds);
            format!("{word} · {}:{:02}", seconds / 60, seconds % 60)
        } else {
            word
        };
        let lease = call.cancel.clone();
        let show_target = target.clone();
        let show_lease = lease.clone();
        let mute_target = target.clone();
        let mute_lease = lease.clone();
        let muted = s.voice.call_muted;
        let status = status(word).role("status").live_region(rune::LiveRegion::Polite);
        // A media poll can redraw before Rune dispatches an already queued release. A new
        // call must not inherit that release via the old End/Mute slot. The old handler
        // retains the Arc, so its allocation can't be reused while it is still actionable.
        let live_lease_scope = col().w_full().key(format!("voice-call-lease:{:p}", Arc::as_ptr(&lease)));
        return Some(strip.child(live_lease_scope.child(group
            .children(call_teammate_face(s, &l))
            .children(name.is_none().then(|| home_voice_orb(p, if live { s.voice.orb_frame } else { OrbFrame::default() })))
            .child(status)
            .child(acts.children(live.then(|| {
                let label = if muted { "Unmute" } else { "Mute" };
                let icon = if muted { &crate::look::icons::MIC_OFF } else { &crate::look::icons::MIC };
                strip_control(&l, label, "text-secondary", false, Some(icon)).key("voice-call-mute").checked(muted)
                    .on_press(move |s: &mut State| {
                        if mute_target != conversation_draft_key(s) || !same_call(s, Some(&mute_lease)) {
                            return;
                        }
                        if let Some(Talk { state: TalkState::Connected(peer, _, true), .. }) = s.voice.call.as_mut() {
                            let next = !s.voice.call_muted;
                            peer.set_muted(next);
                            s.voice.call_muted = next;
                        }
                    })
            }))
            // VoiceCall.tsx:343: the card in the thread is already the answer
            // surface; Show merely centres the first waiting card. A card
            // alongside the composer has no jump to make.
            .children(waiting_thread_card(s).is_some().then(|| {
                strip_control(&l, "Show", "text-secondary", true, None).key("voice-call-show")
                    .on_press_tx(move |s: &mut State, tx| {
                        if show_target == conversation_draft_key(s) && same_call(s, Some(&show_lease))
                            && let Some(key) = waiting_thread_card(s)
                        {
                            tx.scroll_center_in_instant("messages", key);
                        }
                    })
            }))
            .child(strip_control(&l, "End", "red-text", false, None).key("voice-call-end")
                .on_press_tx(move |s: &mut State, tx| {
                    if target == conversation_draft_key(s) && same_call(s, Some(&lease)) {
                        talk(s, tx);
                    }
                })))))
            .children(name.is_none().then(|| s.voice.home_words.draw(None, s, p)).into_iter().flatten()));
    }
    let call = s.voice.ended_call.as_ref().filter(|call| call.target == target)?;
    let mut word = call.name.as_deref().map_or("Call ended".into(), |name| format!("Call with {name} ended"));
    if call.seconds > 0 {
        word.push_str(&format!(" · {}:{:02}", call.seconds / 60, call.seconds % 60));
    }
    if call.name.is_none() && !call.home.started.is_empty() {
        word.push_str(&format!(" · {}", locust_core::call_todos::todo_count(call.home.started.len())));
    }
    let draft = call.home.into_box();
    let lease = call.lease.clone();
    let draft_target = target.clone();
    let draft_lease = lease.clone();
    Some(strip.child(group
        .child(status(word))
        .child(acts.children((call.name.is_none() && !draft.is_empty()).then(|| {
            strip_control(&l, "Put it in the chat box", "text-secondary", true, None).key("voice-call-put-in-box")
                .on_press(move |s: &mut State| {
                    if conversation_draft_key(s) != draft_target ||
                        !s.voice.ended_call.as_ref().is_some_and(|call| Arc::ptr_eq(&call.lease, &draft_lease))
                    {
                        return;
                    }
                    let (start, end) = s.draft.range();
                    let (text, cursor) = voice_typing::insert_text(&s.draft.text, &draft, start, end, native::MAX_PROMPT_LENGTH);
                    if start < cursor {
                        s.draft.insert(&text[start..cursor]);
                    }
                    s.voice.ended_call = None;
                    s.draft.focused = true;
                })
        }))
        .child(strip_control(&l, "Close", "text-secondary", false, None).key("voice-call-close").on_press(move |s: &mut State| {
            if conversation_draft_key(s) == target &&
                s.voice.ended_call.as_ref().is_some_and(|call| Arc::ptr_eq(&call.lease, &lease))
            {
                s.voice.ended_call = None;
            }
        }))))
        .children(call.name.is_none().then(|| call.home.draw(Some(call), s, p)).into_iter().flatten()))
}

// VoiceButton.tsx:149–159; shell.css:23661–23663. The 300px box includes its own padding
// and edge (CSS global border-box). This overlay is not part of the composer's layout.
fn mic_popover(l: &crate::look::controls::Look, content: El) -> El {
    const WIDTH: f32 = 300.0;
    const OFFSET: f32 = 12.0;
    const PAD: f32 = 12.0;
    content.w(WIDTH).padding(PAD)
        .radius(crate::look::shape::VOICE_PANEL_NOTICES_VOICE_CONSENT)
        .fill(l.c("bg-control")).border(1.0, l.c("border-control")).border_layout()
        .anchored("voice-typing", rune::Side::Top, rune::Align::End, OFFSET)
        .raise()
}

// The composing ancestor changes Allow, not Not now. This later selector beats
// .lc-control--boxed: shell.css:21845–21863; the same radius/type as Home's chip.
fn mic_allow(l: &crate::look::controls::Look) -> El {
    const HEIGHT: f32 = 36.0;
    let rest = l.c("chip-bg");
    let hover = l.c("chip-bg-hover");
    // The two theme tokens are the same ink at different alphas. Rune overlays
    // hover on fill; solve source-over to match CSS's replacement exactly.
    let wash = hover.alpha((hover.a - rest.a) / (1.0 - rest.a));
    row().key("voice-consent-allow").role("button").label("Allow")
        .h(HEIGHT).pl(14.0).pr(10.0).center_y()
        .radius(crate::look::shape::HOME_PANEL_CHIP_BUTTON_PILL)
        .fill(rest).hover(wash)
        .box_shadow(rune::Shadow { spread: 1.0, color: l.c("chip-ring"), inset: true, ..Default::default() })
        .box_shadow(rune::Shadow { y: 1.0, color: l.c("chip-highlight"), inset: true, ..Default::default() })
        .child(text("Allow").font(type_::CHIP_BUTTON).color(l.c("chip-text")))
        .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring")).cursor(rune::Cursor::Pointer)
        .on_press_tx(allow_openai)
}

/// The key of what [`mic_notice`] shows.
pub(super) fn mic_notice_key(s: &State) -> Option<&'static str> {
    if s.voice.consent_for.is_some() { Some("voice-consent") } else { s.voice.note.as_ref().map(|_| "voice-note") }
}

pub(super) fn mic_notice(s: &State, p: &Palette) -> Option<El> {
    let l = crate::look::controls::Look::of(p);
    if s.voice.consent_for.is_some() {
        Some(mic_popover(&l,
            col().key("voice-consent").role("dialog").label("Allow OpenAI voice typing")
                .gap(10.0)
                .child(text(OPENAI_ASK).font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING)).color(p.text).wrap())
                .child(row().center_y().gap(4.0)
                    .child(mic_allow(&l))
                    .child(strip_control(&l, "Not now", "text-secondary", false, None)
                        .key("voice-consent-not-now").on_press(|s: &mut State| { cancel(s); }))),
        ))
    } else {
        s.voice.note.as_ref().map(|note| mic_popover(&l,
            text(note.clone()).key("voice-note")
                .role("status").live_region(rune::LiveRegion::Polite)
                .font(type_::LABEL).color(l.c("text-primary")).wrap(),
        ))
    }
}

pub(super) fn call_notices(s: &State, p: &Palette) -> Vec<El> {
    let mut notices = Vec::new();
    if let Some(note) = &s.voice.call_note {
        notices.push(text(note.clone()).key("voice-call-note").role("status")
            .live_region(rune::LiveRegion::Polite).font(type_::LABEL).color(p.muted).wrap());
    }
    notices.extend(call_strip(s, p));
    if let Some(live) = live_thread_call(s) {
        // A brand-new thread has no message column yet. Show the same live piece above its composer.
        if s.ledger.as_ref().is_none_or(|pane| pane.items.is_empty()) {
            let place = locust_core::call_log::Place::End;
            let piece = locust_core::call_log::Piece {
                call: live, lines: live["lines"].as_array().into_iter().flatten().collect(), first: true, last: true,
            };
            notices.extend(crate::call_words::draw(s, p, &place, &[piece]));
        }
    } else {
        notices.extend(connector_cards(s, p, None));
    }
    notices
}

#[cfg(test)]
fn notices(s: &State, p: &Palette) -> Vec<El> {
    call_notices(s, p).into_iter().chain(mic_notice(s, p)).collect()
}

// VoiceOrb.tsx:37–84: nine across at strip size, a true circle at each lit point.
fn home_voice_orb(p: &Palette, frame: OrbFrame) -> El {
    const SIZE: f32 = 28.;
    const ACROSS: usize = 9;
    let pitch = SIZE / ACROSS as f32;
    let center = SIZE / 2.;
    let breath = if frame.moving { 0.04 * (frame.time * 1.6).sin() } else { 0.0 };
    let reach = center * (0.8 + 0.2 * frame.shown + breath);
    let ink = if frame.speaking { crate::look::controls::Look::of(p).c("lime") } else { p.secondary };
    let mut orb = el().size(SIZE, SIZE).shrink_weight(0.0).key("voice-chatgpt-orb").label("Voice")
        .a11y_hidden().instant_changes();
    for row in 0..11 {
        for column in 0..=ACROSS {
            let x = (column as f32 + if row % 2 == 0 { 0.5 } else { 0. }) * pitch;
            let y = center + (row as f32 - 5.) * pitch * 0.866;
            let distance = (x - center).hypot(y - center) / reach;
            if distance >= 1. { continue; }
            let mut radius = pitch * 0.48 * (1. - distance * distance).powf(0.9);
            if frame.moving && frame.speaking {
                radius *= 1. + 0.22 * frame.shown * (frame.time * 7. - distance * 6.).sin();
            }
            radius *= 0.72 + 0.45 * frame.shown;
            let radius = radius.clamp(0.35, pitch * 0.5);
            let diameter = radius * 2.;
            let light = 1. - (x - center * 0.62).hypot(y - center * 0.62) / (SIZE * 1.05);
            orb = orb.child(el().absolute(x - radius, y - radius).size(diameter, diameter)
                .key(format!("voice-orb-dot-{row}-{column}"))
                .pixel_snap(false)
                // The canvas draws the sampled RGB/radius directly (VoiceOrb.tsx:57–77).
                // Do not add Rune's ordinary colour easing to this frame's media envelope.
                .motion(rune::Spring::NONE)
                .radius(crate::look::shape::disc_radius(diameter))
                .fill(ink.alpha((0.35 + 0.75 * light).clamp(0.18, 1.))));
        }
    }
    orb
}

fn owns_open_call(s: &State) -> bool {
    s.voice.call.as_ref().is_some_and(|call|
        call.target == conversation_draft_key(s) && matches!(call.state, TalkState::Connected(_, _, true)))
}

fn forward_answer(
    s: &mut State, id: &str, allowed: bool, at: std::time::Instant, send: impl FnOnce(String, bool),
) -> bool {
    if !owns_open_call(s) { return false; }
    let Some(ask) = s.voice.questions.iter_mut().find(|ask| ask.id == id) else { return false; };
    if ask.sent || at.saturating_duration_since(ask.at) < Duration::from_millis(500) { return false; }
    ask.sent = true;
    send(ask.id.clone(), allowed);
    true
}

fn answer_connector(s: &mut State, id: &str, allowed: bool) {
    let Some(service) = s.voice.service.clone() else { return; };
    forward_answer(s, id, allowed, std::time::Instant::now(), |id, allowed| service.answer(id, allowed));
}

/// Drawn after the words in the final live piece, or in the composer strip on Home.
pub(super) fn connector_cards(s: &State, p: &Palette, name: Option<&str>) -> Vec<El> {
    if !owns_open_call(s) { return Vec::new(); }
    s.voice.questions.iter().map(|ask| {
        let question = &ask.question;
        let id = &ask.id;
        let facts = |label: &str, value: &str| row().gap(8.0)
            .child(text(label.to_owned()).font(type_::LABEL).color(p.muted))
            .child(text(value.to_owned()).font(type_::LABEL).color(p.text).wrap());
        let mut card = col().key(format!("voice-question-{id}")).role("group")
            .label(format!("Allow {}?", question.what))
            .gap(6.0).padding(10.0).radius(crate::look::shape::VOICE_PANEL_CONNECTOR_CARDS_VOICE_QUESTION).fill(p.raised)
            .child(text("Approval required — exact action").font(type_::LABEL).color(p.amber));
        if let Some(name) = name {
            card = card.child(text(format!("On the call with {name}")).font(type_::LABEL).color(p.muted));
        }
        card = card.child(facts("Action", &question.what));
        if question.fields.is_empty() && !question.detail.is_empty() {
            card = card.child(facts("Exact", &question.detail));
        }
        for (name, value) in &question.fields {
            let mut chars = name.chars();
            let label = chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect());
            card = card.child(facts(&label, value));
        }
        let allow = id.clone();
        let deny = id.clone();
        let l = crate::look::controls::Look::of(p);
        card.child(facts("Data sent", "The input above, to the service the connector reaches. It acts there, not on this machine."))
            .child(facts("Reversible", "Unknown — a connector acts on the service it reaches, and Locust cannot undo what happens there."))
            .child(row().gap(12.0)
                .child(crate::look::controls::button(&l, "Deny", crate::look::controls::Tone::Neutral, ask.sent)
                    .key(format!("voice-deny-{id}")).on_press(move |s: &mut State| answer_connector(s, &deny, false)))
                .child(crate::look::controls::primary_button(&l, "Allow once", ask.sent)
                    .key(format!("voice-allow-{id}")).on_press(move |s: &mut State| answer_connector(s, &allow, true))))
            .child(text("Nothing has happened yet. Saying yes on the call does not allow it; Allow once does.")
                .font(type_::LABEL).color(p.muted).wrap())
    }).collect()
}

#[cfg(test)]
#[path = "voice_panel_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "b09_live_call_tests.rs"]
mod b09_live_call_tests;

#[cfg(test)]
#[path = "voice_connector_owner_tests.rs"]
mod voice_connector_owner_tests;

#[cfg(test)]
#[path = "voice_buttons_look_like_electrons_tests.rs"]
mod voice_buttons_look_like_electrons_tests;
