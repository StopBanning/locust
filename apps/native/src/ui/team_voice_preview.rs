//! Cancellable kept greetings for the New/Edit teammate and Talk voice pickers.
use super::*;
use locust_core::{runtime::codex_voice::CallOptions, voice_greeting};
use std::path::PathBuf;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

enum Sample {
    /// The voice said its first hello, on a call that is over.
    Called,
    /// Why it did not, in a person's words.
    Refused(String),
    Failed,
    Ready(Box<dyn locust_core::voice_audio::Playback>),
}

#[derive(Default)]
pub(crate) struct Preview {
    sample: Latest<Sample>,
    cancel: Option<Arc<AtomicBool>>,
    profile: Option<PathBuf>,
    voice: Option<&'static str>,
    playing: Option<Box<dyn locust_core::voice_audio::Playback>>,
    /// The voice has begun to answer its first hello.
    speaking: Arc<AtomicBool>,
    said_speaking: bool,
    message: Option<String>,
}

impl Preview {
    pub(super) fn set_waker(&self, wake: rune::Waker) {
        self.sample.set_waker(wake);
    }

    pub(super) fn reset(&mut self) -> bool {
        let changed = self.voice.take().is_some() | self.message.take().is_some();
        if let Some(cancel) = self.cancel.take() { cancel.store(true, Ordering::Release); }
        self.sample.cancel();
        self.profile = None;
        self.playing = None;
        self.speaking = Arc::default();
        self.said_speaking = false;
        changed
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Picker {
    Teammate,
    Talk,
}

impl Picker {
    fn other(self) -> Self {
        match self {
            Self::Teammate => Self::Talk,
            Self::Talk => Self::Teammate,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Teammate => "team-voice-play",
            Self::Talk => "settings-talk-voice-play",
        }
    }

    fn supported(self, s: &State) -> bool {
        let desktop = match self {
            Self::Talk => crate::voice_settings::show_talk(s),
            Self::Teammate => {
                let platform = locust_core::machine_words::this_platform();
                #[cfg(test)]
                let platform = s.voice.stated_platform().unwrap_or(platform);
                locust_core::voice_audio::talk_runs_on(platform)
            }
        };
        desktop && s.voice.audio.is_some() && s.data.is_some()
    }

    fn on_screen(self, s: &State) -> bool {
        match self {
            Self::Teammate => teammate_dialog_open(s),
            Self::Talk => crate::voice_settings::talk_preview_on_screen(s),
        }
    }

    fn selected(self, s: &State) -> Option<&'static str> {
        let value = match self {
            Self::Teammate => s.people_panel.entry["voice"].as_str(),
            Self::Talk => s.settings_panel.voice.talk_choice.as_deref(),
        }?;
        VOICES.iter().map(|(id, _)| *id).find(|&id| id == value)
    }

    fn preview(self, s: &State) -> &Preview {
        match self {
            Self::Teammate => &s.people_panel.voice_preview,
            Self::Talk => &s.settings_panel.voice.talk_preview,
        }
    }

    fn preview_mut(self, s: &mut State) -> &mut Preview {
        match self {
            Self::Teammate => &mut s.people_panel.voice_preview,
            Self::Talk => &mut s.settings_panel.voice.talk_preview,
        }
    }
}

fn name(id: &str) -> String {
    let mut name = id.to_owned();
    name[..1].make_ascii_uppercase();
    name
}

// VoicePlay.tsx:25–38: a second press aborts; the next separate press starts a fresh greeting.
fn press(picker: Picker, s: &mut State, tx: &mut Tx) {
    if !picker.supported(s) || !picker.on_screen(s) {
        return;
    }
    let selected = picker.selected(s);
    if let Some(previous) = picker.preview(s).voice {
        let same = selected == Some(previous)
            && picker.preview(s).profile.as_deref() == s.data.as_ref().map(|store| store.root());
        picker.preview_mut(s).reset();
        if same { return; }
    }
    let (Some(voice), Some(store), Some(audio)) = (selected, s.data.clone(), s.voice.audio.clone()) else { return };
    // VoicePlay.tsx:20–21 aborts the previous screen's playback on unmount.
    // Do not overlap leases if a different picker is pressed before that poll.
    picker.other().preview_mut(s).reset();
    let preview = picker.preview_mut(s);
    preview.message = None;
    preview.voice = Some(voice);
    preview.profile = Some(store.root().to_path_buf());
    let cancel = Arc::new(AtomicBool::new(false));
    preview.cancel = Some(cancel.clone());
    let speaking = preview.speaking.clone();
    let calls = crate::voice_panel::hello_calls(s);
    picker.preview_mut(s).sample.request(store, move |store| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let Some(sample) = locust_core::voice_preview::saved_for_desktop(&store, voice) else {
                return match first_hello(&store, voice, audio.as_ref(), calls, &cancel, &speaking) {
                    Ok(()) => Sample::Called,
                    Err(why) => Sample::Refused(why),
                };
            };
            match audio.prepare_play(&sample, cancel) {
                Ok(lease) => Sample::Ready(lease),
                Err(_) => Sample::Failed,
            }
        })).unwrap_or(Sample::Failed)
    });
    tx.wake_after(std::time::Duration::ZERO);
}

/// The first play of a voice, on this worker (voicePreview.ts:91-199): a short call it answers, kept for next time.
fn first_hello(
    store: &locust_core::store::Store, voice: &str, audio: &dyn locust_core::voice_audio::Audio,
    calls: Option<(Arc<locust_core::runtime::codex_voice::VoiceCalls>, PathBuf)>, cancel: &AtomicBool, speaking: &AtomicBool,
) -> Result<(), String> {
    let shown = name(voice);
    let Some((calls, folder)) = calls.filter(|_| audio.can_call()) else {
        return Err(format!("{shown} cannot be played here."));
    };
    let platform = locust_core::machine_words::this_platform();
    let hello = locust_core::voice_preview::trigger(store, |path| voice_greeting::say_hello_into(platform, path, cancel));
    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    let hello = hello.map_err(|_| format!("Locust could not make the hello {shown} answers. The computer’s own speech is needed for it."))?;
    let place = |offer: String| calls.start_leased(CallOptions {
        folder: folder.clone(), offer, teammate: None, voice: None, preview: Some(voice.to_owned()), connectors: false,
        anchor_turn: None,
    });
    let greeter = voice_greeting::Greeter {
        name: &shown, audio, place: &place, cancel, speaking, pause: &|for_| std::thread::sleep(for_),
    };
    if let Some(greeting) = greeter.greet(&hello)? {
        // One that cannot be kept was still heard (voicePreview.ts:186).
        let _ = locust_core::voice_preview::save(store, voice, &greeting);
    }
    Ok(())
}

pub(super) fn poll(picker: Picker, s: &mut State, tx: &mut Tx) -> bool {
    let on_screen = picker.on_screen(s) && picker.supported(s);
    if !on_screen {
        let preview = picker.preview_mut(s);
        return if preview.voice.is_some() || preview.message.is_some() { preview.reset() } else { false };
    }
    let Some(voice) = picker.preview(s).voice else { return false };
    let same = picker.selected(s) == Some(voice)
        && picker.preview(s).profile.as_deref() == s.data.as_ref().map(|store| store.root());
    let preview = picker.preview_mut(s);
    if !same { return preview.reset(); }
    let mut changed = false;
    if let Some(sample) = preview.sample.take() {
        match sample {
            Sample::Ready(lease) => {
                lease.enable();
                preview.playing = Some(lease);
            }
            Sample::Failed => {
                preview.reset();
                preview.message = Some("The kept greeting could not play.".into());
            }
            Sample::Called => _ = preview.reset(),
            Sample::Refused(why) => {
                preview.reset();
                preview.message = Some(why);
            }
        }
        changed = true;
    }
    if let Some(play) = &preview.playing {
        if play.finished() {
            preview.reset();
            changed = true;
        } else {
            // Observe the Playback lease's completion. Only the playing preview wakes.
            tx.wake_after(crate::look::motion::VOICE_PREVIEW_COMPLETION_POLL);
        }
    } else if preview.voice.is_some() {
        // A first hello: "Getting Sol…" becomes "Stop" when the voice begins (VoicePlay.tsx:37 `onPlaying`).
        let speaking = preview.speaking.load(Ordering::Acquire);
        changed |= speaking != std::mem::replace(&mut preview.said_speaking, speaking);
        tx.wake_after(crate::look::motion::VOICE_PREVIEW_COMPLETION_POLL);
    }
    changed
}

// VoicePlay.tsx:40–52; .lc-control, .lc-control--boxed (shell.css:9095–9155),
// .lc-voiceplay and .lc-voiceplay__note (shell.css:20059–20061).
pub(crate) fn control(picker: Picker, s: &State, l: &crate::look::controls::Look) -> Option<El> {
    if !picker.supported(s) {
        return None;
    }
    let preview = picker.preview(s);
    let current = picker.selected(s).map(name);
    let disabled = current.is_none();
    let running = preview.voice.is_some();
    let (label, tip) = match current.as_ref() {
        None => ("Pick a voice to hear it".to_owned(), "Pick a voice to hear it".to_owned()),
        Some(name) if running => (format!("Stop {name}"), format!("Stop {name}")),
        Some(name) => (format!("Hear {name}"), format!("Hear {name} say hello. The first time takes a few seconds, on your ChatGPT plan.")),
    };
    let words = match (preview.voice, preview.playing.is_some() || running && preview.said_speaking) {
        (_, true) => "Stop".to_owned(),
        (Some(voice), false) => format!("Getting {}…", current.unwrap_or_else(|| name(voice))),
        _ => "Hear it".to_owned(),
    };
    let icon = if running { &crate::look::icons::PAUSE } else { &crate::look::icons::PLAY };
    let ink = l.c(if disabled { "text-muted" } else { "text-secondary" });
    let mut button = row().key(picker.key()).center_y().shrink_weight(0.0)
        .py(l.t.px("space-2")).px(l.t.px("space-3")).gap(l.t.px("space-3"))
        .radius(l.t.px("radius-control")).fill(l.c("bg-control"))
        .border(1.0, l.c(if disabled { "border-hairline" } else { "border-control" })).border_layout()
        .role("button").label(label).help(tip).focusable(!disabled).disabled(disabled)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(crate::look::controls::glyph(l, icon, 13.0, Some(ink)).a11y_hidden())
        .child(text(words).font(l.ty.control.lh(l.t.px("text-control") * type_::LEADING)).color(ink));
    if !disabled {
        button = button.hover(l.c("hover-surface")).hover_border(l.c("border-hover")).on_press_tx(move |s, tx| press(picker, s, tx));
    }
    let mut wrap = row().center_y().gap(l.t.px("space-3")).shrink_weight(0.0).child(button);
    if let Some(message) = &preview.message {
        let description = l.t.px("text-description");
        let style = rune::TextStyle { size: description, ..l.ty.body }.lh(description * type_::LEADING);
        wrap = wrap.child(text(message.clone()).key("team-voice-preview-note").font(style).color(l.c("text-muted")).role("status"));
    }
    Some(wrap)
}
