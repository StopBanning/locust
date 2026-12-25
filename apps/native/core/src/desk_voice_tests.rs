//! Computer-side calls only. These do not claim Electron's browser renderer cases.
use super::*;
use crate::{
    desk::WINDOW_ONLY_SAYS,
    voice_typing::{self, Mode, Settings},
};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(30);
type Told = Arc<Mutex<Vec<(String, DeskTell)>>>;

struct Port {
    entered: Sender<(Mode, Arc<AtomicBool>)>,
    hold: Mutex<Receiver<Result<String, String>>>,
}
impl DeskVoice for Port {
    fn settings(&self) -> Result<Settings, String> {
        Ok(Settings {
            mode: Mode::OpenAi,
            has_key: true,
            openai_consent: false,
        })
    }
    fn ready(&self, mode: Option<Mode>) -> bool {
        // Settings are read on the computer, not according to the browser OS.
        mode.unwrap_or(Mode::OpenAi) == Mode::OpenAi
    }
    fn capture_generation(&self) -> u64 {
        0
    }

    fn transcribe(
        &self,
        wav: &[u8],
        mode: Option<Mode>,
        cancel: Arc<AtomicBool>,
        _generation: u64,
    ) -> Result<String, String> {
        assert_eq!(wav, voice_typing::wav(&[0, 16, -16]).unwrap());
        self.entered
            .send((mode.unwrap_or(Mode::OpenAi), cancel))
            .unwrap();
        self.hold.lock().unwrap().recv_timeout(WAIT).unwrap()
    }
}

struct Fixture {
    host: DeskHost,
    told: Told,
    alive: Arc<AtomicBool>,
    entered: Receiver<(Mode, Arc<AtomicBool>)>,
    // If the fixture unwinds, dropping this wakes its fake transport.
    release: Sender<Result<String, String>>,
    wake: Receiver<()>,
}

impl Fixture {
    fn new() -> Self {
        let (entered, heard) = mpsc::channel();
        let (release, hold) = mpsc::channel();
        let (wake, woken) = mpsc::channel();
        let told: Told = Arc::default();
        let wire = told.clone();
        let alive = Arc::new(AtomicBool::new(true));
        let open = alive.clone();
        let mut handlers: HashMap<String, DeskHandler> = HashMap::new();
        for channel in [
            "voice:download",
            "voice:openai-consent",
            "voice:settings-save",
        ] {
            handlers.insert(
                channel.into(),
                Arc::new(|_, _| panic!("computer-only handler must not run")),
            );
        }
        let host = DeskHost::new(DeskHostDeps {
            handlers: Arc::new(Mutex::new(handlers)),
            window: Arc::new(move || {
                open.load(Ordering::Acquire).then_some(DeskWindow {
                    destroyed: false,
                    web_contents: DeskSender {
                        id: 1,
                        main_frame_id: 2,
                        process_id: 3,
                        destroyed: false,
                    },
                })
            }),
            tell: Arc::new(move |device, items| {
                wire.lock()
                    .unwrap()
                    .extend(items.iter().cloned().map(|answer| (device.into(), answer)));
                true
            }),
            cover: Arc::new(|_| {}),
            hello: Arc::new(|| unreachable!()),
            waiting: Arc::new(Vec::new),
            changed: None,
        })
        .with_voice_port(
            Arc::new(Port {
                entered,
                hold: Mutex::new(hold),
            }),
            Arc::new(move || {
                let _ = wake.send(());
            }),
        );
        Self {
            host,
            told,
            alive,
            entered: heard,
            release,
            wake: woken,
        }
    }

    fn take(&self, device: &str) {
        self.host
            .handle(device, &[DeskAsk::Take { id: "take".into() }]);
    }

    fn ask(&self, device: &str, id: &str, channel: &str, args: &[DeskValue]) {
        self.host.handle(
            device,
            &[DeskAsk::Call {
                id: id.into(),
                channel: channel.into(),
                args: desk_encode_args(args),
            }],
        );
    }

    fn reply(&self, id: &str) -> Option<DeskTell> {
        self.host.flush();
        self.told
            .lock()
            .unwrap()
            .iter()
            .find_map(|(_, item)| match item {
                DeskTell::ResOk { id: actual, .. } | DeskTell::ResErr { id: actual, .. }
                    if actual == id =>
                {
                    Some(item.clone())
                }
                _ => None,
            })
    }

    fn value(&self, id: &str) -> DeskValue {
        let Some(DeskTell::ResOk { value, .. }) = self.reply(id) else {
            panic!("{id} did not succeed")
        };
        desk_decode(&value).unwrap()
    }
}

fn recording() -> DeskValue {
    DeskValue::Bytes(voice_typing::wav(&[0, 16, -16]).unwrap())
}

#[test]
fn browser_voice_reads_public_status_but_cannot_grant_consent_or_write_settings() {
    let f = Fixture::new();
    f.take("browser");
    f.ask("other-browser", "public", voice_desk::SETTINGS, &[]);
    assert_eq!(
        f.value("public"),
        DeskValue::Json(json!({
            "mode": "openai", "hasKey": true, "openaiConsent": false
        }))
    );
    f.ask("browser", "default-mode", voice_desk::READY, &[]);
    assert_eq!(f.value("default-mode"), DeskValue::Json(json!(true)));
    f.ask(
        "browser",
        "fast-mode",
        voice_desk::READY,
        &[DeskValue::Json(json!("fast"))],
    );
    assert_eq!(f.value("fast-mode"), DeskValue::Json(json!(false)));
    for channel in [
        "voice:download",
        "voice:openai-consent",
        "voice:settings-save",
    ] {
        f.ask("browser", channel, channel, &[]);
        assert_eq!(
            f.reply(channel),
            Some(DeskTell::ResErr {
                id: channel.into(),
                message: WINDOW_ONLY_SAYS.into(),
                refused: true
            })
        );
    }
    assert!(f.entered.try_recv().is_err());
}

#[test]
fn browser_voice_only_passes_bounded_wav_from_the_active_browser_and_an_open_window() {
    let f = Fixture::new();
    f.take("active");
    f.ask("passive", "blocked", voice_desk::TRANSCRIBE, &[recording()]);
    assert!(matches!(
        f.reply("blocked"),
        Some(DeskTell::ResErr { refused: true, .. })
    ));
    f.ask(
        "active",
        "path",
        voice_desk::TRANSCRIBE,
        &[DeskValue::Json(json!("/tmp/audio.wav"))],
    );
    assert!(
        f.value("path").to_json_lossy()["message"]
            .as_str()
            .unwrap()
            .contains("at most one minute")
    );
    f.ask(
        "active",
        "bad-mode",
        voice_desk::TRANSCRIBE,
        &[recording(), DeskValue::Json(json!("wrong"))],
    );
    assert_eq!(
        f.value("bad-mode").to_json_lossy()["message"],
        "Voice typing changed in Settings. Your message is unchanged; press the microphone again."
    );
    let big = format!("[\"{}\"]", "x".repeat(voice_desk::MAX_WIRE_ARGS));
    f.host.handle(
        "active",
        &[DeskAsk::Call {
            id: "too-large".into(),
            channel: voice_desk::TRANSCRIBE.into(),
            args: big,
        }],
    );
    assert_eq!(
        f.reply("too-large"),
        Some(DeskTell::ResErr {
            id: "too-large".into(),
            message: "That call could not be read.".into(),
            refused: false
        })
    );
    f.alive.store(false, Ordering::Release);
    f.ask("active", "closed", voice_desk::TRANSCRIBE, &[recording()]);
    assert!(
        matches!(f.reply("closed"), Some(DeskTell::ResErr { message, .. }) if message.contains("window"))
    );
    assert!(f.entered.try_recv().is_err());
}

#[test]
fn voice_cancel_and_reads_do_not_wait_for_a_held_transcription_and_no_late_words_leave() {
    let f = Fixture::new();
    f.take("active");
    f.ask("active", "typing", voice_desk::TRANSCRIBE, &[recording()]);
    let (mode, cancel) = f.entered.recv_timeout(WAIT).unwrap();
    assert_eq!(mode, Mode::OpenAi);
    f.ask("active", "still-readable", voice_desk::SETTINGS, &[]);
    assert_eq!(f.value("still-readable").to_json_lossy()["hasKey"], true);
    f.ask("passive", "wrong-cancel", voice_desk::CANCEL, &[]);
    assert!(matches!(
        f.reply("wrong-cancel"),
        Some(DeskTell::ResErr { refused: true, .. })
    ));
    assert!(!cancel.load(Ordering::Acquire));
    f.ask("active", "cancel", voice_desk::CANCEL, &[]);
    assert!(cancel.load(Ordering::Acquire));
    assert!(
        f.reply("cancel").is_none(),
        "acknowledge only after the job drains"
    );
    f.release
        .send(Ok("private late transcript".into()))
        .unwrap();
    f.wake.recv_timeout(WAIT).unwrap();
    assert_eq!(
        f.value("typing").to_json_lossy(),
        json!({"ok":false,"message":voice_desk::CANCELLED})
    );
    assert_eq!(f.value("cancel"), DeskValue::Undefined);
    f.ask("active", "again", voice_desk::TRANSCRIBE, &[recording()]);
    f.entered.recv_timeout(WAIT).unwrap();
    f.release.send(Ok("Words.".into())).unwrap();
    f.wake.recv_timeout(WAIT).unwrap();
    assert_eq!(
        f.value("again").to_json_lossy(),
        json!({"ok":true,"text":"Words."})
    );
}

#[test]
fn giving_the_window_back_cancels_the_old_browser_and_drops_its_transcript() {
    for forget in [true, false] {
        let f = Fixture::new();
        f.take("active");
        f.ask("active", "old", voice_desk::TRANSCRIBE, &[recording()]);
        let (_, cancel) = f.entered.recv_timeout(WAIT).unwrap();
        if forget {
            f.host.forget("active");
        } else {
            f.host.take_back();
        }
        assert!(cancel.load(Ordering::Acquire));
        f.release
            .send(Ok("should not leave computer".into()))
            .unwrap();
        f.wake.recv_timeout(WAIT).unwrap();
        assert!(f.reply("old").is_none());
    }
}

#[test]
fn voice_progress_is_only_a_bounded_window_event_for_the_active_browser() {
    let f = Fixture::new();
    f.host.voice_progress(2);
    f.take("old");
    f.take("active");
    f.host.voice_progress(101);
    f.host.voice_progress(100);
    f.host.flush();
    let told = f.told.lock().unwrap();
    let events: Vec<_> = told
        .iter()
        .filter(|(_, item)| matches!(item, DeskTell::Ev { .. }))
        .collect();
    assert_eq!(
        events,
        [&(
            "active".into(),
            DeskTell::Ev {
                channel: "voice:progress".into(),
                args: "[100]".into()
            }
        )]
    );
}

#[test]
fn the_actual_computer_voice_host_requires_local_consent_before_any_upload() {
    use crate::{own_models::SecretBox, store::Store, voice_host::VoiceHost};
    use std::{fs, path::PathBuf, sync::atomic::AtomicUsize};
    use voice_typing::{TranscriptionRequest, TranscriptionTransport};

    const KEY: &str = "fixture_voice_key";
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    struct LocalKey;
    impl SecretBox for LocalKey {
        fn available(&self) -> bool {
            true
        }
        fn seal(&self, value: &str) -> Result<String, String> {
            Ok(value.chars().rev().collect())
        }
        fn open(&self, value: &str) -> Result<String, String> {
            self.seal(value)
        }
    }
    struct Upload(Arc<AtomicUsize>);
    impl TranscriptionTransport for Upload {
        fn send(&self, request: TranscriptionRequest<'_>) -> Result<(u16, Vec<u8>), ()> {
            self.0.fetch_add(1, Ordering::Relaxed);
            assert!(request.authorization.ends_with(KEY));
            Ok((200, br#"{"text":"Words."}"#.to_vec()))
        }
    }
    let root = Scratch(std::env::temp_dir().join(format!(
        "locust-desk-voice-{}",
        crate::invariants::unique_nanos()
    )));
    fs::create_dir_all(&root.0).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let voice = Arc::new(VoiceHost::new(
        Store::with_codex(root.0.join("native"), root.0.join("electron"), vec![]).unwrap(),
        Arc::new(LocalKey),
        "darwin",
        Arc::new(Upload(calls.clone())),
    ));
    voice.save(&json!({"key": KEY})).unwrap();
    let mut f = Fixture::new();
    let (wake, woke) = mpsc::channel();
    f.host = f.host.with_voice(
        voice.clone(),
        Arc::new(move || {
            let _ = wake.send(());
        }),
    );
    f.wake = woke;
    f.take("browser");
    f.ask(
        "browser",
        "no-consent",
        voice_desk::TRANSCRIBE,
        &[recording()],
    );
    f.wake.recv_timeout(WAIT).unwrap();
    assert_eq!(
        f.value("no-consent").to_json_lossy()["message"],
        "Allow sending audio to OpenAI at the microphone first. Your message is unchanged."
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    voice.consent().unwrap(); // The local computer, never a Desk IPC.
    f.ask("browser", "allowed", voice_desk::TRANSCRIBE, &[recording()]);
    f.wake.recv_timeout(WAIT).unwrap();
    assert_eq!(
        f.value("allowed").to_json_lossy(),
        json!({"ok":true,"text":"Words."})
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(!format!("{:?}", f.told.lock().unwrap()).contains(KEY));

    // Pause the real Desk request between scheduling its worker and host
    // admission. A local key replacement (same mode) must invalidate it.
    let window = f.host.deps.window.clone();
    let first_worker_call = AtomicBool::new(true);
    let (entered, paused) = mpsc::sync_channel(1);
    let (release, resume) = mpsc::channel();
    let resume = Mutex::new(resume);
    f.host.deps.window = Arc::new(move || {
        if std::thread::current().name() == Some("locust-desk-voice")
            && first_worker_call.swap(false, Ordering::AcqRel)
        {
            entered.send(()).unwrap();
            resume.lock().unwrap().recv_timeout(WAIT).unwrap();
        }
        window()
    });
    f.ask(
        "browser",
        "before-save",
        voice_desk::TRANSCRIBE,
        &[recording()],
    );
    paused.recv_timeout(WAIT).unwrap();
    voice
        .save_async(json!({"key": KEY}))
        .recv_timeout(WAIT)
        .unwrap()
        .unwrap();
    voice.consent().unwrap();
    release.send(()).unwrap();
    f.wake.recv_timeout(WAIT).unwrap();
    assert_eq!(
        f.value("before-save").to_json_lossy()["message"],
        voice_desk::CANCELLED
    );
    assert_eq!(
        calls.load(Ordering::Relaxed),
        1,
        "the delayed worker must not upload old audio"
    );
    f.ask(
        "browser",
        "after-save",
        voice_desk::TRANSCRIBE,
        &[recording()],
    );
    f.wake.recv_timeout(WAIT).unwrap();
    assert_eq!(
        f.value("after-save").to_json_lossy(),
        json!({"ok":true,"text":"Words."})
    );
    assert_eq!(calls.load(Ordering::Relaxed), 2);

    // The worker is done and queued a success, but the owner's poll has not
    // published it. The local save must still invalidate those queued words.
    f.ask(
        "browser",
        "queued-before-save",
        voice_desk::TRANSCRIBE,
        &[recording()],
    );
    f.wake.recv_timeout(WAIT).unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    voice
        .save_async(json!({"key": KEY}))
        .recv_timeout(WAIT)
        .unwrap()
        .unwrap();
    f.ask("browser", "settings-after-save", voice_desk::SETTINGS, &[]);
    assert_eq!(
        f.value("queued-before-save").to_json_lossy(),
        json!({"ok":false,"message":voice_desk::CANCELLED})
    );
    assert_eq!(
        f.value("settings-after-save").to_json_lossy(),
        json!({"mode":"openai","hasKey":true,"openaiConsent":false})
    );
}

/// "Ready" may open the keychain, and macOS may then ask the person: the phone link's own thread carries every other
/// call of the browser, so it never waits for that. A check that falls over is answered too, and the next one works.
#[test]
fn a_keychain_that_waits_or_falls_over_never_holds_the_phone_link() {
    struct Slow {
        asked: Mutex<Sender<()>>,
        answer: Mutex<Receiver<Option<bool>>>,
    }
    impl DeskVoice for Slow {
        fn settings(&self) -> Result<Settings, String> {
            Ok(Settings { mode: Mode::OpenAi, has_key: true, openai_consent: true })
        }
        fn ready(&self, _: Option<Mode>) -> bool {
            self.asked.lock().unwrap().send(()).unwrap();
            let said = crate::invariants::lock(&self.answer).recv_timeout(WAIT).unwrap();
            said.expect("the keychain fell over")
        }
        fn capture_generation(&self) -> u64 { 0 }
        fn transcribe(&self, _: &[u8], _: Option<Mode>, _: Arc<AtomicBool>, _: u64) -> Result<String, String> {
            unreachable!()
        }
    }
    let mut f = Fixture::new();
    let ((asked, heard), (say, answer)) = (mpsc::channel(), mpsc::channel());
    f.host = f.host.with_voice_port(Arc::new(Slow { asked: Mutex::new(asked), answer: Mutex::new(answer) }), Arc::new(|| {}));
    let call = |id: &str, channel: &str| json!({ "kind": "call", "id": id, "channel": channel, "args": "[]" });
    let link: &dyn crate::phone_anywhere::DeskCallbacks = &f.host;
    let wait = |id: &str| {
        let until = std::time::Instant::now() + WAIT;
        loop {
            let told = f.told.lock().unwrap().iter().find_map(|(_, t)| match t {
                DeskTell::ResOk { id: at, value } if at == id => Some(Ok(value.clone())),
                DeskTell::ResErr { id: at, message, .. } if at == id => Some(Err(message.clone())),
                _ => None,
            });
            if let Some(told) = told { return told; }
            assert!(std::time::Instant::now() < until, "{id} was never answered");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    // Returns while the keychain still waits, and the settings are answered past it.
    link.frame("browser", vec![call("held", voice_desk::READY)]);
    heard.recv_timeout(WAIT).unwrap();
    link.frame("browser", vec![call("settings", voice_desk::SETTINGS)]);
    assert!(wait("settings").unwrap().contains("hasKey"));
    assert!(!f.told.lock().unwrap().iter().any(|(_, t)| matches!(t, DeskTell::ResOk { id, .. } if id == "held")));
    say.send(Some(true)).unwrap();
    assert_eq!(wait("held").unwrap(), "true");

    say.send(None).unwrap();
    link.frame("browser", vec![call("fell", voice_desk::READY)]);
    assert_eq!(wait("fell").unwrap_err(), "Locust on your computer could not do that.");
    say.send(Some(true)).unwrap();
    link.frame("browser", vec![call("after", voice_desk::READY)]);
    assert_eq!(wait("after").unwrap(), "true");
}
