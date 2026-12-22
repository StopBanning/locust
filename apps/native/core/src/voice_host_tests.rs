use super::*;
use crate::voice_typing::{self, TranscriptionRequest};
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::AtomicUsize,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(30);
const KEY: &str = "fake-host-key-for-a-local-fixture";

struct Fixture {
    root: PathBuf,
    store: Store,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "locust-voice-host-{}",
            crate::invariants::unique_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let store = Store::with_codex(root.join("native"), root.join("electron"), vec![]).unwrap();
        Self { root, store }
    }

    fn host(&self, http: impl TranscriptionTransport + 'static) -> VoiceHost {
        VoiceHost::new(
            self.store.clone(),
            Arc::new(FixtureBox),
            "darwin",
            Arc::new(http),
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct UnusedBox;
impl SecretBox for UnusedBox {
    fn available(&self) -> bool {
        panic!("unexpected keychain access")
    }
    fn seal(&self, _: &str) -> Result<String, String> {
        panic!("unexpected keychain access")
    }
    fn open(&self, _: &str) -> Result<String, String> {
        panic!("unexpected keychain access")
    }
}

struct FixtureBox;
impl SecretBox for FixtureBox {
    fn available(&self) -> bool {
        true
    }
    fn seal(&self, text: &str) -> Result<String, String> {
        Ok(text.chars().rev().collect())
    }
    fn open(&self, sealed: &str) -> Result<String, String> {
        self.seal(sealed)
    }
}

struct NoRequest;
impl TranscriptionTransport for NoRequest {
    fn send(&self, _: TranscriptionRequest<'_>) -> Result<(u16, Vec<u8>), ()> {
        panic!("host must not send any audio on this path")
    }
}

fn short_wav() -> Vec<u8> {
    voice_typing::wav(&[0, 8, -8]).unwrap()
}

// case: constructs and disposes without creating a voice directory
#[test]
fn constructs_and_disposes_without_creating_a_voice_directory() {
    // Electron voice-typing-refuses-unchecked-files.test.ts:89–96; the fixture
    // exercises the actual host, not a stand-in local whisper installation.
    let f = Fixture::new();
    let host = VoiceHost::new(
        f.store.clone(),
        Arc::new(UnusedBox),
        "darwin",
        Arc::new(NoRequest),
    );
    assert!(!f.store.root().exists());
    host.dispose();
    assert!(!host.ready(Mode::OpenAi));
    assert_eq!(
        host.transcribe(&short_wav(), Mode::OpenAi).unwrap_err(),
        CLOSED
    );
    assert_eq!(host.settings().unwrap_err(), CLOSED);
    assert_eq!(host.save(&json!({"key": KEY})).unwrap_err(), CLOSED);
    assert_eq!(host.consent().unwrap_err(), CLOSED);
    assert!(!f.store.root().exists());
}

struct Answers(Arc<AtomicUsize>);
impl TranscriptionTransport for Answers {
    fn send(&self, request: TranscriptionRequest<'_>) -> Result<(u16, Vec<u8>), ()> {
        self.0.fetch_add(1, Ordering::Relaxed);
        assert!(request.url == "https://api.openai.com/v1/audio/transcriptions");
        assert!(request.authorization == format!("Bearer {KEY}"));
        Ok((200, br#"{"text":"fixture words"}"#.to_vec()))
    }
}

#[test]
fn live_host_delegates_to_settings_consent_and_the_private_transport() {
    let f = Fixture::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let host = f.host(Answers(calls.clone()));
    assert_eq!(host.settings().unwrap().mode, Mode::OpenAi);
    assert!(!host.ready(Mode::OpenAi));
    assert!(!f.store.root().exists());
    fs::create_dir(f.store.root()).unwrap();
    assert!(host.save(&json!({"key": KEY})).unwrap().has_key);
    assert!(
        host.transcribe(&short_wav(), Mode::OpenAi)
            .unwrap_err()
            .contains("Allow sending")
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let allowed = host.consent().unwrap();
    assert_eq!(
        allowed,
        Settings {
            mode: Mode::OpenAi,
            has_key: true,
            openai_consent: true
        }
    );
    assert_eq!(host.settings().unwrap(), allowed);
    assert!(host.ready(Mode::OpenAi));
    assert!(!host.ready(Mode::Fast));
    assert_eq!(
        host.transcribe(&short_wav(), Mode::Fast).unwrap_err(),
        "Voice typing changed in Settings. Your message is unchanged; press the microphone again."
    );
    let pre_cancelled = Arc::new(AtomicBool::new(true));
    assert_eq!(
        host.transcribe_with_cancel(&short_wav(), Mode::OpenAi, pre_cancelled)
            .unwrap_err(),
        CANCELLED
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert_eq!(
        host.transcribe(&short_wav(), Mode::OpenAi).unwrap(),
        "fixture words"
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    host.save(&json!({"key": ""})).unwrap();
    assert!(!host.ready(Mode::OpenAi));
}

struct Held {
    entered: SyncSender<()>,
    cancelled: SyncSender<()>,
    release: Mutex<Receiver<()>>,
}

impl TranscriptionTransport for Held {
    fn send(&self, request: TranscriptionRequest<'_>) -> Result<(u16, Vec<u8>), ()> {
        self.entered.try_send(()).unwrap();
        let limit = Instant::now() + WAIT;
        while !request.cancel.load(Ordering::Acquire) {
            assert!(
                Instant::now() < limit,
                "transport did not receive cancellation"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        self.cancelled.try_send(()).unwrap();
        lock(&self.release).recv_timeout(WAIT).unwrap();
        // A service that has already replied may race the cancellation.
        Ok((200, br#"{"text":"must not be inserted"}"#.to_vec()))
    }
}

fn stop_while_worker_is_held(close: bool) {
    let f = Fixture::new();
    fs::create_dir(f.store.root()).unwrap();
    let (entered, saw_start) = sync_channel(1);
    let (cancelled, saw_cancel) = sync_channel(1);
    let (release, can_return) = sync_channel(1);
    let host = f.host(Held {
        entered,
        cancelled,
        release: Mutex::new(can_return),
    });
    host.save(&json!({"key": KEY})).unwrap();
    host.consent().unwrap();
    std::thread::scope(|scope| {
        let work = scope.spawn(|| host.transcribe(&short_wav(), Mode::OpenAi));
        saw_start.recv_timeout(WAIT).unwrap();
        assert_eq!(
            host.transcribe(&short_wav(), Mode::OpenAi).unwrap_err(),
            BUSY
        );
        let (returned, stop_returned) = sync_channel(1);
        let shared = &host;
        let stop = scope.spawn(move || {
            if close {
                shared.dispose()
            } else {
                shared.cancel()
            }
            returned.send(()).unwrap();
        });
        saw_cancel.recv_timeout(WAIT).unwrap();
        let still_waiting = matches!(
            stop_returned.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        );
        release.send(()).unwrap();
        assert!(still_waiting);
        assert_eq!(work.join().unwrap().unwrap_err(), CANCELLED);
        stop.join().unwrap();
    });
    assert_eq!(host.ready(Mode::OpenAi), !close);
}

#[test]
fn cancel_waits_discards_late_words_and_does_not_dispose() {
    stop_while_worker_is_held(false);
}

#[test]
fn dispose_waits_discards_late_words_and_closes_the_host() {
    stop_while_worker_is_held(true);
}

#[test]
fn settings_save_cancels_old_audio_before_replacing_its_key() {
    // Electron main/index.ts:4791–4795 waits for voice.cancel() before saving.
    let f = Fixture::new();
    fs::create_dir(f.store.root()).unwrap();
    let (entered, saw_start) = sync_channel(1);
    let (cancelled, saw_cancel) = sync_channel(1);
    let (release, can_return) = sync_channel(1);
    let host = f.host(Held {
        entered,
        cancelled,
        release: Mutex::new(can_return),
    });
    host.save(&json!({"key": KEY})).unwrap();
    host.consent().unwrap();
    std::thread::scope(|scope| {
        let work = scope.spawn(|| host.transcribe(&short_wav(), Mode::OpenAi));
        saw_start.recv_timeout(WAIT).unwrap();
        let saving = scope.spawn(|| host.save(&json!({"key": ""})).unwrap());
        saw_cancel.recv_timeout(WAIT).unwrap();
        let old_settings = host.settings().unwrap();
        let racing = host.transcribe(&short_wav(), Mode::OpenAi);
        release.send(()).unwrap();
        assert!(old_settings.has_key);
        assert_eq!(racing.unwrap_err(), BUSY);
        assert_eq!(work.join().unwrap().unwrap_err(), CANCELLED);
        let saved = saving.join().unwrap();
        assert!(!saved.has_key);
        assert!(!saved.openai_consent);
    });
    assert!(!host.ready(Mode::OpenAi));
}

#[test]
fn omitted_mode_resolves_the_current_selection_in_the_host() {
    // Electron main/voice-host.ts:122–134,187–193.
    let f = Fixture::new();
    fs::create_dir(f.store.root()).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let host = f.host(Answers(calls.clone()));
    assert!(!host.ready_selected(None));
    host.save(&json!({"key": KEY})).unwrap();
    host.consent().unwrap();
    assert!(host.ready_selected(None));
    assert_eq!(
        host.transcribe_selected_with_cancel(&short_wav(), None, Arc::new(AtomicBool::new(false)))
            .unwrap(),
        "fixture words"
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}
