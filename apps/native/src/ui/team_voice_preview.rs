//! Cancellable kept greetings for the New/Edit teammate and Talk voice pickers.
use super::*;
use std::path::PathBuf;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

enum Sample {
    Missing,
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
                let mac = cfg!(target_os = "macos");
                #[cfg(test)]
                let mac = mac || s.voice.stated_platform() == Some("darwin");
                mac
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
    preview.sample.request(store, move |store| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let Some(sample) = locust_core::voice_preview::saved_for_desktop(&store, voice) else { return Sample::Missing };
            match audio.prepare_play(&sample, cancel) {
                Ok(lease) => Sample::Ready(lease),
                Err(_) => Sample::Failed,
            }
        })).unwrap_or(Sample::Failed)
    });
    tx.wake_after(std::time::Duration::ZERO);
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
            Sample::Missing => {
                preview.reset();
                preview.message = Some(format!("{} cannot be played here.", name(voice)));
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
    let words = match (preview.voice, preview.playing.is_some()) {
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
