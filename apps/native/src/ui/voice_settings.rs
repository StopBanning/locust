//! Settings › General › Voice typing (Screens.tsx's `data-setting="voice-typing"` line and VoiceSettings.tsx): the name
//! and what each choice costs on the left; on the right, the model picker ("Voice typing model"), and once Your OpenAI
//! account is picked, where the key is and the masked field that saves or replaces it. Saved through
//! `voice_typing::VoiceSettings`, which the microphone reads; the key goes to the operating system's box
//! (`own_models::secrets()`, this Mac's keychain), and the settings file keeps only what the box handed back.

use super::*;
use crate::look::controls::Look;
use crate::settings_panel::components::{self, Select, SelectOption};
use locust_core::voice_typing::{Mode, Settings, VoiceSettings};

pub(super) const DEFAULT_TALK_VOICE: &str = "cove";
pub(super) const HEADING: &str = "Voice typing";
pub(super) const LEDE: &str = "Fast and Accurate run on this computer (a one-time 41 or 69 MB download; Accurate is slower). Your OpenAI account sends audio to OpenAI on your API key, which OpenAI bills.";
const NO_KEY: &str = "Add your OpenAI API key. A ChatGPT subscription does not include API usage.";

#[derive(Default)]
pub(super) struct Line {
    /// What was read back (None until read, as Electron's select waits disabled for `settings()`).
    pub settings: Option<Settings>,
    /// The key being typed; cleared after every save, as Electron's `finally { setKey('') }`.
    pub key: TextEdit,
    /// What the last save said (`role="status"`).
    pub message: String,
    /// The platform in Node's names; None is this computer (tests name one).
    pub platform: Option<&'static str>,
    #[cfg(test)]
    test_box: Option<std::sync::Arc<dyn locust_core::own_models::SecretBox>>,
    talk_choice: Option<String>,
    talk_error: String,
    talk_open: bool,
}

fn platform(s: &State) -> &'static str {
    s.settings_panel.voice.platform.unwrap_or_else(locust_core::machine_words::this_platform)
}

/// The box keys go to. The window's tests never reach the real keychain: without a stand-in, nothing keeps a key.
fn secrets(_line: &Line) -> std::sync::Arc<dyn locust_core::own_models::SecretBox> {
    #[cfg(test)]
    if let Some(box_) = &_line.test_box {
        return box_.clone();
    }
    #[cfg(test)]
    return std::sync::Arc::new(locust_core::own_models::NoBox);
    #[cfg(not(test))]
    locust_core::own_models::secrets()
}

/// Read what voice typing has saved (when Settings opens).
pub(super) fn read(s: &mut State) {
    s.settings_panel.voice.talk_error.clear();
    let Some(store) = s.data.clone() else { return };
    s.settings_panel.voice.talk_choice = locust_core::talk_shortcut::chosen_voice(&store);
    let box_ = secrets(&s.settings_panel.voice);
    s.settings_panel.voice.settings = Some(VoiceSettings::new(&store, box_.as_ref(), platform(s)).settings());
}

/// VoiceSettings.tsx `save`: a mode, or a key (empty removes it). Says what happened, and clears the field.
fn save(s: &mut State, change: serde_json::Value) {
    let Some(store) = s.data.clone() else { return };
    let box_ = secrets(&s.settings_panel.voice);
    let keyed = change.get("key").and_then(|k| k.as_str()).map(|k| !k.is_empty());
    let answer = VoiceSettings::new(&store, box_.as_ref(), platform(s)).save(&change);
    let line = &mut s.settings_panel.voice;
    match answer {
        Ok(settings) => {
            line.settings = Some(settings);
            line.message = match keyed {
                None => String::new(),
                Some(true) => "API key saved on this computer.".into(),
                Some(false) => "API key removed.".into(),
            };
        }
        Err(why) => line.message = why,
    }
    line.key = TextEdit::default();
}

const MODES: [Mode; 3] = [Mode::Fast, Mode::Accurate, Mode::OpenAi];

fn mode_options(s: &State) -> [SelectOption; 3] {
    // VoiceSettings.tsx:34–39 keeps the unavailable choices visible, and says why.
    let only = if platform(s) == "win32" { "" } else { " (Windows only for now)" };
    let words = [
        (format!("Fast — 41 MB{only}"), !only.is_empty()),
        (format!("Accurate — 69 MB, slower{only}"), !only.is_empty()),
        ("Your OpenAI account".to_owned(), false),
    ];
    let mut modes = MODES.into_iter();
    words.map(|(words, disabled)| SelectOption {
        key: format!("settings-voice-mode-{}", modes.next().expect("each voice mode").as_str()),
        words, disabled,
    })
}

fn mode_spec<'a>(s: &State, options: &'a [SelectOption]) -> Select<'a> {
    let settings = s.settings_panel.voice.settings.as_ref();
    let mode = settings.map(|v| v.mode).unwrap_or(Mode::Fast);
    Select {
        key: "settings-voice-mode", label: "Voice typing model",
        current: MODES.iter().position(|&m| mode == m), options,
        disabled: settings.is_none(), width: 260.0,
        choose: |s, i| save(s, serde_json::json!({"mode": MODES[i].as_str()})),
    }
}

pub(super) fn typing_menu(s: &State, l: &Look) -> Option<El> {
    let options = mode_options(s);
    components::select_menu(l, s, mode_spec(s, &options))
}

pub(super) fn typing_section(s: &State, p: &Palette) -> El {
    let l = Look::new(p.dark);
    let line = &s.settings_panel.voice;
    let options = mode_options(s);
    let picker = components::select(&l, s, mode_spec(s, &options));
    // The voice control column is 260 wide with --lc-space-2 from shell.css:13032–13042.
    let mut control = col().key("settings-voice-typing").w(260.0).gap(l.t.px("space-2")).child(picker);
    if let Some(settings) = line.settings.as_ref().filter(|v| v.mode == Mode::OpenAi) {
        let note = if settings.has_key {
            format!("API key saved. It is locked to {}.", locust_core::machine_words::voice_key_locked_to(Some(platform(s))))
        } else {
            NO_KEY.to_owned()
        };
        let typed = !line.key.text.trim().is_empty();
        let mut save_button = components::control(&l, "settings-voice-save-key", "Save key", true, !typed);
        if typed {
            save_button = save_button.on_press(|s: &mut State| {
                let key = s.settings_panel.voice.key.text.clone();
                save(s, serde_json::json!({"key": key}));
            });
        }
        let mut actions = row().center_y().child(save_button);
        if settings.has_key {
            actions = actions.child(components::control(&l, "settings-voice-remove-key", "Remove key", false, false)
                .on_press(|s: &mut State| save(s, serde_json::json!({"key": ""}))));
        }
        // VoiceSettings.tsx:40–45: note first, password field next, boxed Save and unboxed Remove after that.
        // .lc-input (shell.css:10821–10831) applies to the field even when the key already exists.
        control = control.child(col().items_start()
            // A nested paragraph keeps Chromium's 1em block margins (font 12px per shell.css:25730).
            .child(components::setting_lede(&l, "settings-voice-key-note", note).my(12.0))
            .child(text_input(&line.key, l.ty.control).key("settings-voice-key").single_line().secure()
                .label("OpenAI voice API key")
                .placeholder(if settings.has_key { "Replace saved key" } else { "API key" }, l.c("text-muted"))
                .w_full().h(34.0).px(11.0).radius(l.t.px("radius-button"))
                .border(1.0, l.c("border-card")).fill(l.c("bg-raised")).color(l.c("text-primary"))
                .focus_ring(3.0, 0.0, l.c("focus-glow")).on_edit(|s: &mut State| &mut s.settings_panel.voice.key))
            .child(actions));
    }
    if !line.message.is_empty() {
        control = control.child(components::setting_lede(&l, "settings-voice-message", &line.message).my(12.0).role("status"));
    }
    let row = components::setting_row("settings-line-voice-typing-row", components::line_words(&l, HEADING, LEDE), control);
    if show_talk(s) {
        components::joined_box(&l, "settings-line-voice-typing", true, 14.0, row)
    } else {
        components::settings_box(&l, "settings-line-voice-typing", row)
    }
}

pub(super) fn section(s: &State, p: &Palette, _first: bool) -> El {
    let typing = typing_section(s, p);
    if !locust_core::voice_audio::talk_runs_on(platform(s)) || s.demo || s.data.is_none() {
        return typing;
    }
    let l = Look::new(p.dark);
    col().w_full().child(typing).child(talk_section(s, &l))
}

fn talk_section(s: &State, l: &crate::look::controls::Look) -> El {
    use crate::look::controls::{button, Tone};
    use locust_core::{talk_shortcut, voice_call_rules::VOICES};
    let line = &s.settings_panel.voice;
    let chosen = line.talk_choice.as_deref().unwrap_or(DEFAULT_TALK_VOICE);
    let display = |id: &str| {
        // Valid voice IDs are ASCII, and the same nine display names are used in Electron.
        let mut name = id.to_owned();
        name[0..1].make_ascii_uppercase();
        name
    };
    let words = col().gap(4.0)
        .child(text("Talk’s voice").role("heading").level(2).font(l.ty.control).color(l.c("text-primary")))
        .child(text("The voice ChatGPT speaks in when you press Talk. The next call uses it; a call already on keeps its voice.")
            .font(l.ty.body).color(l.c("text-secondary")).wrap());
    let control = col().w(320.0).gap(6.0).child(
        button(l, &display(chosen), Tone::Neutral, false)
            .key("settings-talk-voice")
            .label("Talk’s voice")
            .expanded(line.talk_open)
            .on_press(|s: &mut State| {
                s.settings_panel.voice.talk_open = !s.settings_panel.voice.talk_open;
            }),
    );
    let mut control = if line.talk_open {
        let mut choices = col().gap(4.0).role("radiogroup").label("ChatGPT voices");
        for &(id, description) in VOICES {
            let on = id == chosen;
            choices = choices.child(button(l, &format!("{} — {description}", display(id)),
                if on { Tone::Active } else { Tone::Neutral }, false)
                .key(format!("settings-talk-voice-{id}")).role("radio").checked(on)
                .on_press(move |s: &mut State| {
                    let Some(store) = &s.data else { return };
                    let result = talk_shortcut::choose_voice(store, id);
                    if result.is_ok() {
                        s.settings_panel.voice.talk_choice = Some(id.into());
                    }
                    s.settings_panel.voice.talk_open = result.is_err();
                    s.settings_panel.voice.talk_error = result.err().unwrap_or_default();
                }));
        }
        control.child(choices)
    } else {
        control
    };
    if !line.talk_error.is_empty() {
        control = control.child(text(line.talk_error.clone()).role("status")
            .font(l.ty.body).color(l.c("text-muted")).wrap());
    }
    crate::settings_panel::line(l, "settings-line-talk-voice", 10.0, false, words, control)
}

#[cfg(test)]
#[path = "voice_settings_tests.rs"]
mod tests;
