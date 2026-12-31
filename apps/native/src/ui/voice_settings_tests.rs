//! Settings › General › Voice typing, drawn and pressed through rune: the picker, the key field and where the key goes.
//! A stand-in keychain throughout; no real key is ever used.
use super::*;
use crate::settings_pages::SettingsPageId;
use rune::{ElementInfo, Env, Runtime};
use std::sync::{Arc, Mutex};

/// A stand-in for the keychain: it keeps what it is given in memory and hands back a handle, never the key.
struct Keychain(Mutex<Vec<String>>);
impl locust_core::own_models::SecretBox for Keychain {
    fn available(&self) -> bool {
        true
    }
    fn seal(&self, text: &str) -> Result<String, String> {
        let mut kept = self.0.lock().unwrap();
        kept.push(text.to_owned());
        Ok(format!("keychain:stand-in-{}", kept.len()))
    }
    fn open(&self, sealed: &str) -> Result<String, String> {
        let n: usize = sealed.strip_prefix("keychain:stand-in-").and_then(|n| n.parse().ok()).ok_or("not ours")?;
        self.0.lock().unwrap().get(n - 1).cloned().ok_or_else(|| "gone".into())
    }
}

const MADE_UP: &str = "sk-made-up-for-a-test-not-a-key"; // public-guard: allow

fn view(s: &State, _: &mut Cx<State>) -> El {
    crate::settings_panel::view(s, &Palette::new(true))
}

/// Settings opened as the app opens it (`settings_panel::open`, which asks voice typing's owner to read), on
/// `platform`, with the owner's read answered.
fn window(root: &std::path::Path, platform: &'static str) -> (Runtime<State>, Arc<Keychain>) {
    let keychain = Arc::new(Keychain(Mutex::new(vec![])));
    let rt = window_with(root, platform, keychain.clone());
    (rt, keychain)
}

fn window_with(root: &std::path::Path, platform: &'static str, keychain: Arc<dyn locust_core::own_models::SecretBox>) -> Runtime<State> {
    let mut s = State::default();
    crate::voice_panel::use_for_test(&mut s, keychain, platform);
    s.data = Some(crate::store::Store::new(root.join("native"), root.join("electron")).unwrap());
    s.settings_panel.voice.platform = Some(platform);
    crate::settings_panel::open(&mut s);
    s.settings_panel.page = Some(SettingsPageId::App);
    let mut rt = Runtime::new(s, view, (1200.0, 9000.0), Env::new(true, 1.0));
    rt.poll = Some(|s: &mut State, _: f64, _: &mut rune::Tx| poll(s));
    rt.frame(0.0);
    answered(&mut rt);
    rt
}

/// Until the owner has answered every read and save the line asked (they run on workers now).
fn answered(rt: &mut Runtime<State>) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut time = 0.0;
    loop {
        time += 0.016;
        rt.frame(time);
        if !waiting(&rt.state) {
            rt.frame(time + 0.016);
            return;
        }
        assert!(std::time::Instant::now() < until, "the owner never answered");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn dir(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("voice-settings-{name}-{}", locust_core::invariants::unique_nanos()))
}

fn shown(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn keyed(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    shown(rt).into_iter().find(|e| e.key.as_deref() == Some(key))
}

/// The accessibility tree's states for `key` ("checked", "disabled", ...), as a screen reader is told them.
fn states(rt: &Runtime<State>, key: &str) -> Vec<String> {
    fn find(node: &serde_json::Value, key: &str) -> Option<serde_json::Value> {
        if node["key"] == key {
            return Some(node.clone());
        }
        node["children"].as_array()?.iter().find_map(|n| find(n, key))
    }
    let node = find(&rt.accessibility_json(), key).unwrap_or_else(|| panic!("no {key} in the accessibility tree"));
    node["states"].as_array().map(|s| s.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect()).unwrap_or_default()
}

fn has_state(rt: &Runtime<State>, key: &str, state: &str) -> bool {
    states(rt, key).iter().any(|s| s == state)
}

fn said(rt: &Runtime<State>) -> Vec<String> {
    shown(rt).into_iter().filter_map(|e| e.text).collect()
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    answered(rt);
}

/// What voice typing reads (the microphone's own reader), on `platform`.
fn saved(root: &std::path::Path, platform: &str, keychain: &Keychain) -> locust_core::voice_typing::Settings {
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    locust_core::voice_typing::VoiceSettings::new(&store, keychain, platform).settings()
}

// Not an Electron case of its own (the one-line case holds the line's shape): VoiceSettings.tsx's picker on a Mac, where
// Fast and Accurate say they are Windows only and cannot be picked, and the key is asked for.
#[test]
fn on_a_mac_only_your_openai_account_can_be_picked_and_the_key_is_asked_for() {
    let root = dir("mac");
    let (mut rt, _) = window(&root, "darwin");
    let all = said(&rt);
    assert!(all.iter().any(|t| t == HEADING) && all.iter().any(|t| t == LEDE), "{all:?}");
    let picker = shown(&rt).into_iter().find(|e| e.label.as_deref() == Some("Voice typing model")).expect("the model picker");
    // VoiceSettings.tsx:34 and Select.tsx:327–352: a combobox; its options draw only when opened.
    assert_eq!(picker.role, "combobox");
    assert_eq!(picker.expanded, Some(false));
    press(&mut rt, "settings-voice-mode");
    for (key, words, off) in [
        ("settings-voice-mode-fast", "Fast \u{2014} 41 MB (Windows only for now)", true),
        ("settings-voice-mode-accurate", "Accurate \u{2014} 69 MB, slower (Windows only for now)", true),
        ("settings-voice-mode-openai", "Your OpenAI account", false),
    ] {
        let choice = keyed(&rt, key).unwrap_or_else(|| panic!("no {key}"));
        assert_eq!(choice.label.as_deref(), Some(words));
        assert_eq!(has_state(&rt, key, "disabled"), off, "{key}");
    }
    // A Mac reads Your OpenAI account whatever was saved (voice_typing.rs `public`).
    assert!(has_state(&rt, "settings-voice-mode-openai", "checked"));
    assert!(all.iter().any(|t| t == "Add your OpenAI API key. A ChatGPT subscription does not include API usage."));
    let field = keyed(&rt, "settings-voice-key").expect("the key field");
    assert_eq!(field.label.as_deref(), Some("OpenAI voice API key"));
    assert!(has_state(&rt, "settings-voice-save-key", "disabled"), "nothing typed, nothing to save");
    assert!(keyed(&rt, "settings-voice-remove-key").is_none(), "no key kept, nothing to remove");
    let _ = std::fs::remove_dir_all(&root);
}

// Not an Electron case of its own: Save key sends the key to the keychain (a stand-in here), the file keeps only the
// handle, the field is cleared and the key is never on screen; a new key needs consent again; Remove key forgets it.
#[test]
fn a_saved_key_goes_to_the_keychain_and_the_file_keeps_only_its_handle() {
    let root = dir("key");
    let (mut rt, keychain) = window(&root, "darwin");
    // Consent given for an earlier key does not carry over to a new one.
    {
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let voice = locust_core::voice_typing::VoiceSettings::new(&store, keychain.as_ref(), "darwin");
        voice.save(&serde_json::json!({"key": "sk-an-earlier-made-up-one"})).unwrap(); // public-guard: allow
        voice.consent().unwrap();
        keychain.0.lock().unwrap().clear();
    }
    press(&mut rt, "settings-voice-key");
    rt.paste(MADE_UP);
    rt.frame(0.016);
    assert!(!said(&rt).iter().any(|t| t.contains(MADE_UP)), "masked as it is typed");
    press(&mut rt, "settings-voice-save-key");
    assert_eq!(keychain.0.lock().unwrap().clone(), vec![MADE_UP.to_owned()], "the key went to the keychain");
    let file = std::fs::read_to_string(root.join("native").join("voice-settings.json")).unwrap();
    assert!(!file.contains(MADE_UP) && file.contains("keychain:stand-in-1"), "{file}");
    let now = saved(&root, "darwin", &keychain);
    assert!(now.has_key && !now.openai_consent, "{now:?}");
    assert!(rt.state.settings_panel.voice.key.text.is_empty(), "the field is cleared once saved");
    let all = said(&rt);
    assert!(all.iter().any(|t| t == "API key saved on this computer."), "{all:?}");
    assert!(all.iter().any(|t| t == "API key saved. It is locked to this Mac's keychain."), "{all:?}");
    assert!(!all.iter().any(|t| t.contains(MADE_UP)), "never on screen");
    assert_eq!(keyed(&rt, "settings-voice-message").unwrap().role, "status");

    press(&mut rt, "settings-voice-remove-key");
    assert!(!saved(&root, "darwin", &keychain).has_key);
    let all = said(&rt);
    assert!(all.iter().any(|t| t == "API key removed."), "{all:?}");
    assert!(keyed(&rt, "settings-voice-remove-key").is_none());
    let _ = std::fs::remove_dir_all(&root);
}

// Not an Electron case of its own: on Windows Fast is the first choice, and a pick is saved where the microphone reads it.
#[test]
fn on_windows_a_pick_is_saved_where_voice_typing_reads_it() {
    let root = dir("win");
    let (mut rt, keychain) = window(&root, "win32");
    press(&mut rt, "settings-voice-mode");
    assert!(has_state(&rt, "settings-voice-mode-fast", "checked"));
    assert_eq!(keyed(&rt, "settings-voice-mode-fast").unwrap().label.as_deref(), Some("Fast \u{2014} 41 MB"));
    assert!(!has_state(&rt, "settings-voice-mode-accurate", "disabled"));
    assert!(keyed(&rt, "settings-voice-key").is_none(), "no key field until Your OpenAI account is picked");
    press(&mut rt, "settings-voice-mode-accurate");
    assert_eq!(saved(&root, "win32", &keychain).mode, locust_core::voice_typing::Mode::Accurate);
    press(&mut rt, "settings-voice-mode");
    press(&mut rt, "settings-voice-mode-openai");
    assert_eq!(saved(&root, "win32", &keychain).mode, locust_core::voice_typing::Mode::OpenAi);
    assert!(keyed(&rt, "settings-voice-key").is_some(), "the key is asked for");
    press(&mut rt, "settings-voice-mode");
    assert!(has_state(&rt, "settings-voice-mode-openai", "checked"));
    assert!(said(&rt).iter().any(|t| t == "Add your OpenAI API key. A ChatGPT subscription does not include API usage."));
    let _ = std::fs::remove_dir_all(&root);
}

// Code-only: VoiceSettings.tsx:34–46 and the pinned style for the picker, key box and note.
#[test]
fn voice_typing_draws_the_electron_field_and_quieter_note() {
    const CSS: &str = include_str!("../../tests/fixtures/settings-theme-voice-3f8b2e0b2.css");
    let prop = |selector: &str, name: &str| {
        CSS.split_once(selector).unwrap().1.split('}').next().unwrap().lines().map(str::trim)
            .find_map(|line| line.strip_prefix(name).and_then(|v| v.strip_prefix(':')))
            .unwrap().trim().trim_end_matches(';')
    };
    let px = |selector: &str, name: &str| prop(selector, name).trim_end_matches("px").parse::<f32>().unwrap();
    let root = dir("css");
    let (rt, _) = window(&root, "darwin");
    let field = keyed(&rt, "settings-voice-key").unwrap();
    let picker = keyed(&rt, "settings-voice-mode").unwrap();
    let tip = keyed(&rt, "settings-voice-key-note").unwrap();
    let save = keyed(&rt, "settings-voice-save-key").unwrap();
    let colours = crate::look::tokens(true);
    assert_eq!(field.rect[3], px(".lc-input {", "height"));
    assert_eq!(picker.rect[2], px(".lc-voice-settings {", "width"));
    assert_eq!(field.rect[2], picker.rect[2]);
    assert_eq!(field.border, colours.color("border-card"));
    assert_eq!(field.fill, colours.color("bg-raised"));
    assert_eq!(tip.text_color, Some(colours.color("text-secondary")));
    assert_eq!(prop(".lc-settings__note {", "font-size"), "12px");
    assert_eq!(save.border_width, 1.0);
    assert!(tip.rect[1] < field.rect[1] && field.rect[1] < save.rect[1]);
    assert!(keyed(&rt, "settings-voice-mode-openai").is_none(), "collapsed");
    let _ = std::fs::remove_dir_all(root);
}

// case: says where a saved voice key is locked on each machine
#[test]
fn a_saved_voice_key_names_the_machines_secret_store() {
    let root = dir("named-key-box");
    for (platform, expected) in [
        ("darwin", "API key saved. It is locked to this Mac's keychain."),
        ("win32", "API key saved. It is locked to your Windows account."),
    ] {
        let (mut rt, keychain) = window(&root, platform);
        let store = rt.state.data.as_ref().unwrap();
        locust_core::voice_typing::VoiceSettings::new(store, keychain.as_ref(), platform)
            .save(&serde_json::json!({"key": MADE_UP, "mode": "openai"})).unwrap();
        rt.update(|s, _| read(s));
        // The owner reads on a worker (round 43 B): the note is drawn once its answer is in.
        answered(&mut rt);
        assert_eq!(keyed(&rt, "settings-voice-key-note").unwrap().text.as_deref(), Some(expected));
        assert!(!said(&rt).iter().any(|t| t.contains(MADE_UP)));
    }
    let _ = std::fs::remove_dir_all(root);
}

// Code-only: TalkVoice.tsx:21,31–41 and shell.css:13457–13535.
#[test]
fn talk_voice_closes_to_its_full_choice_and_says_when_it_could_not_be_read() {
    const CSS: &str = include_str!("../../tests/fixtures/settings-theme-voice-3f8b2e0b2.css");
    assert!(CSS.contains(".lc-select__menu.lc-menu {\n  position: fixed;"));
    let root = dir("talk-css");
    let (mut rt, _) = window(&root, "darwin");
    let trigger = keyed(&rt, "settings-talk-voice").unwrap();
    assert_eq!(trigger.role, "combobox");
    assert_eq!(trigger.expanded, Some(false));
    assert!(said(&rt).iter().any(|v| v == "Cove — Composed and direct"));
    assert!(keyed(&rt, "settings-talk-voice-cove").is_none());
    press(&mut rt, "settings-talk-voice");
    let menu = keyed(&rt, "settings-talk-voice-menu").unwrap();
    assert_eq!(menu.radius, 11.0, "the .lc-menu card");
    assert!(keyed(&rt, "settings-talk-voice-cove").is_some());
    press(&mut rt, "settings-talk-voice-sol");
    assert_eq!(keyed(&rt, "settings-talk-voice").unwrap().expanded, Some(false));
    assert!(said(&rt).iter().any(|v| v == "Sol — Savvy and relaxed"));
    // TalkVoice.tsx:36–39: the picked voice is kept, and nothing says it could not be.
    assert!(!said(&rt).iter().any(|v| v.contains("could not be kept")), "{:?}", said(&rt));
    let saved_path = rt.state.data.as_ref().unwrap().root().join("voice-call.json");
    assert!(std::fs::read_to_string(&saved_path).unwrap().contains("\"sol\""), "the pick is saved");
    std::fs::remove_file(&saved_path).unwrap();
    std::fs::create_dir(&saved_path).unwrap(); // Same read path with a file the computer cannot read.
    rt.update(|s, _| read(s));
    rt.frame(0.05);
    assert!(has_state(&rt, "settings-talk-voice", "disabled"));
    let note = keyed(&rt, "settings-talk-voice-message").unwrap();
    assert_eq!(note.role, "status");
    assert_eq!(note.text.as_deref(), Some("Talk’s voice could not be read. Calls use ChatGPT’s default."));
    let _ = std::fs::remove_dir_all(root);
}

#[derive(Default)]
struct GreetingTrace {
    started: std::sync::atomic::AtomicUsize,
    stopped: std::sync::atomic::AtomicUsize,
}

struct GreetingSound(Arc<GreetingTrace>);
struct GreetingLease(Arc<GreetingTrace>);

impl locust_core::voice_audio::Playback for GreetingLease {
    fn finished(&self) -> bool { false }
}

impl Drop for GreetingLease {
    fn drop(&mut self) {
        self.0.stopped.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl locust_core::voice_audio::Audio for GreetingSound {
    fn record(&self, _: &std::sync::atomic::AtomicBool) -> Result<Box<dyn locust_core::voice_audio::Recording>, String> {
        panic!("a kept greeting does not open the microphone")
    }

    fn call(&self, _: &std::sync::atomic::AtomicBool) -> Result<Box<dyn locust_core::voice_audio::AudioPeer>, String> {
        panic!("a kept greeting does not start a live call")
    }

    fn prepare_play(&self, audio: &[u8], _: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Result<Box<dyn locust_core::voice_audio::Playback>, String> {
        assert!(locust_core::voice_preview::valid_greeting(audio));
        assert_eq!(audio[4], 37, "play the cached greeting for the selected voice");
        self.0.started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Box::new(GreetingLease(Arc::clone(&self.0))))
    }
}

/// TalkVoice.tsx:24,31–44 and shell.css:20057–20058: Hear it sits beside Talk's voice.
#[test]
fn job185_sits_beside_talks_voice_in_settings() {
    // case: sits beside Talk's voice in Settings
    use std::sync::atomic::Ordering::SeqCst;
    use std::time::{Duration, Instant};
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    let root = Temp(dir("settings-talk-preview"));
    let (mut rt, _) = window(&root.0, "win32");
    // State::default can supply NativeAudio. Explicitly remove it for this fixture's absent-host state.
    rt.update(|s, _| s.voice.audio = None);
    rt.frame(0.05);
    assert!(keyed(&rt, "settings-talk-voice").is_some());
    assert!(keyed(&rt, "settings-talk-voice-play").is_none(), "no playback host offers no button");
    let trace = Arc::new(GreetingTrace::default());
    rt.update(|s, _| {
        let store = s.data.as_ref().unwrap();
        locust_core::talk_shortcut::choose_voice(store, "sol").unwrap();
        let mut bytes = vec![0; 1000];
        bytes[..5].copy_from_slice(&[0x1a, 0x45, 0xdf, 0xa3, 37]);
        locust_core::voice_preview::save(store, "sol", &bytes).unwrap();
        super::read(s);
        s.browser.initialized = true;
        s.voice.audio = Some(Arc::new(GreetingSound(Arc::clone(&trace))));
    });
    rt.frame(0.05);

    let right = keyed(&rt, "settings-talk-voice-pick").expect("Talk's own voice picker and preview share a row");
    let pick = keyed(&rt, "settings-talk-voice").expect("the actual voice picker");
    let play = keyed(&rt, "settings-talk-voice-play").expect("Hear it beside it");
    for element in [&pick, &play] {
        assert!(element.path.starts_with(&format!("{}/", right.path)));
    }
    assert!(play.rect[0] >= pick.rect[0] + pick.rect[2] - 0.1);
    assert_eq!(play.label.as_deref(), Some("Hear Sol"));
    assert!(said(&rt).iter().any(|t| t == "Hear it"));

    press(&mut rt, "settings-talk-voice-play");
    assert_eq!(keyed(&rt, "settings-talk-voice-play").unwrap().label.as_deref(), Some("Stop Sol"));
    assert!(said(&rt).iter().any(|t| t == "Getting Sol…"));
    let until = Instant::now() + Duration::from_secs(30);
    while trace.started.load(SeqCst) != 1 || !said(&rt).iter().any(|t| t == "Stop") {
        assert!(Instant::now() < until, "the real poll did not land the saved greeting");
        rt.update_if(|s, tx| crate::poll_data(s, 0.0, tx));
        rt.frame(0.05);
        std::thread::sleep(Duration::from_millis(1));
    }
    // VoicePlay.tsx:20–21: leaving Settings aborts the preview.
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Home));
    rt.update_if(|s, tx| crate::poll_data(s, 0.0, tx));
    assert_eq!(trace.stopped.load(SeqCst), 1);
}

// case: leaves no Windows-only gate on a call, a preview or the microphone; Talk's keys stay Windows' for now
// The call's own gate and the microphone's are in voice_hw.rs (`call_peer`) and core voice_audio.rs; the teammate's
// "Hear it" in new_teammate_dialog_ported_tests.rs; Talk's keys, on Windows alone, in job180_settings_basics_tests.rs.
#[test]
fn talk_and_its_hello_are_offered_on_windows_and_a_mac_alike() {
    for (platform, talks) in [("darwin", true), ("win32", true), ("linux", false)] {
        let root = dir(&format!("talk-{platform}"));
        let (mut rt, _) = window(&root, platform);
        rt.update(|s, _| s.voice.audio = Some(Arc::new(GreetingSound(Arc::default()))));
        rt.frame(0.05);
        for key in ["settings-talk-voice", "settings-talk-voice-play"] {
            assert_eq!(keyed(&rt, key).is_some(), talks, "{key} on {platform}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A keychain whose sealing waits until the test opens it.
struct HeldKeychain(Mutex<bool>, std::sync::Condvar);
impl locust_core::own_models::SecretBox for HeldKeychain {
    fn available(&self) -> bool {
        true
    }
    fn seal(&self, _: &str) -> Result<String, String> {
        let open = self.0.lock().unwrap();
        let _ = self.1.wait_timeout_while(open, std::time::Duration::from_secs(20), |open| !*open).unwrap();
        Ok("keychain:stand-in-held".into())
    }
    fn open(&self, _: &str) -> Result<String, String> {
        Ok("synthetic-only".into())
    }
}

// Round 43 B: two saves are answered in the order they were made, from the window's poll, and the press on each waits
// on nothing while the keychain is held.
#[test]
fn saves_are_answered_in_the_order_they_were_made_and_no_press_waits_on_the_keychain() {
    let root = dir("order");
    let held = Arc::new(HeldKeychain(Mutex::new(false), std::sync::Condvar::new()));
    let mut rt = window_with(&root, "darwin", held.clone());
    let started = std::time::Instant::now();
    rt.update(|s, _| {
        save(s, serde_json::json!({"key": "synthetic-only"}));
        save(s, serde_json::json!({"key": ""}));
    });
    rt.frame(0.1);
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "a save waited on the keychain");
    assert!(waiting(&rt.state));
    *held.0.lock().unwrap() = true;
    held.1.notify_all();
    answered(&mut rt);
    let all = said(&rt);
    assert!(all.iter().any(|t| t == "API key removed."), "the last save's answer is the one that stands: {all:?}");
    assert!(rt.state.settings_panel.voice.settings.as_ref().is_some_and(|v| !v.has_key));
    let _ = std::fs::remove_dir_all(&root);
}

/// A read asked for before a save would put back what the save changed, so the save drops it.
#[test]
fn a_save_drops_the_read_made_before_it() {
    let root = dir("older-read");
    let (mut rt, _) = window(&root, "darwin");
    assert!(rt.state.settings_panel.voice.settings.as_ref().is_some_and(|v| !v.has_key));
    let (late, reading) = std::sync::mpsc::channel();
    rt.state.settings_panel.voice.reading = Some(reading);
    save(&mut rt.state, serde_json::json!({"key": MADE_UP}));
    assert!(late.send(Err("an older answer".into())).is_err(), "nobody waits for the older read any more");
    answered(&mut rt);
    assert!(rt.state.settings_panel.voice.settings.as_ref().is_some_and(|v| v.has_key));
    let _ = std::fs::remove_dir_all(&root);
}
