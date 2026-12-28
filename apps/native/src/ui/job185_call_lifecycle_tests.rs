use super::*;
use locust_core::runtime::codex_voice::CallHost;
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicUsize,
    time::Instant,
};

struct CodexFixture(PathBuf, &'static str);

impl Drop for CodexFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl CallHost for CodexFixture {
    fn discover(&self) -> Option<Command> {
        let mut command = Command::new("python3");
        command
            .env_clear()
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/scripts/fixtures/voice-app-server.py"
            ))
            .arg(&self.0)
            .arg(self.1);
        Some(command)
    }
}

#[derive(Default)]
struct Media {
    offered: AtomicUsize,
    answered: AtomicUsize,
    released: AtomicUsize,
    /// What the connection says of itself; a fixture that is not asked to say anything is connected.
    link: std::sync::Mutex<Option<voice_audio::CallLink>>,
}

struct MediaFixture(Arc<Media>, bool);

impl Audio for MediaFixture {
    fn record(&self, _: &AtomicBool) -> Result<Box<dyn Recording>, String> {
        panic!("Talk must open a call, not start dictation");
    }

    fn call(&self, _: &AtomicBool) -> Result<Box<dyn AudioPeer>, String> {
        self.0.offered.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(MediaPeer(self.0.clone(), self.1)))
    }

    fn can_call(&self) -> bool { true }

    fn prepare_play(&self, _: &[u8], _: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Result<Box<dyn locust_core::voice_audio::Playback>, String> {
        panic!("Talk must use the call peer, not a sample player");
    }
}

struct MediaPeer(Arc<Media>, bool);

impl Drop for MediaPeer {
    fn drop(&mut self) {
        self.0.released.fetch_add(1, Ordering::SeqCst);
    }
}

impl AudioPeer for MediaPeer {
    fn offer(&self) -> &str {
        "v=0\r\noffer"
    }

    fn accept(&mut self, sdp: &str) -> Result<(), String> {
        assert_eq!(sdp, "v=0\r\nanswer");
        self.0.answered.fetch_add(1, Ordering::SeqCst);
        if self.1 {
            return Err("The call could not start. Try again.".into());
        }
        Ok(())
    }

    fn link(&self) -> voice_audio::CallLink {
        self.0.link.lock().unwrap().unwrap_or(voice_audio::CallLink::Connected)
    }

    fn set_muted(&mut self, _: bool) {}
}

fn window(case: &'static str, refuse: bool) -> (Runtime<State>, Arc<CodexFixture>, Arc<Media>) {
    let root = std::env::temp_dir().join(format!(
        "locust-job185-call-{}",
        locust_core::invariants::unique_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("notifications"), b"").unwrap();
    let host = Arc::new(CodexFixture(root.clone(), case));
    let service = Arc::new(VoiceCalls::new(host.clone()));
    let (mut s, _events) = fixture();
    s.voice = Panel::default();
    s.voice.platform = Some("darwin");
    s.voice.service = Some(service);
    s.data = Some(store::Store::new(root.join("app"), root.join("electron")).unwrap());
    s.ledger.as_mut().unwrap().header.folder = Some(root.to_string_lossy().into_owned());
    let media = Arc::<Media>::default();
    s.voice.audio = Some(Arc::new(MediaFixture(media.clone(), refuse)));
    codex_answered(&mut s, true);

    let mut rt = Runtime::new(
        s,
        |s, _| {
            let p = Palette::new(true);
            col()
                .child(row().children(controls(s, &p)))
                .children(call_notices(s, &p))
        },
        (650., 650.),
        Env::new(true, 1.),
    );
    settle(&mut rt);
    (rt, host, media)
}

fn drive_until(rt: &mut Runtime<State>, why: &str, mut ready: impl FnMut(&Runtime<State>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut now = 1.;
    loop {
        rt.update(|s, tx| {
            tick(s, now, tx);
        });
        rt.frame(0.05);
        if ready(rt) {
            return;
        }
        assert!(Instant::now() < deadline, "{why}");
        now += 0.05;
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn requests(root: &Path, method: &str) -> usize {
    std::fs::read_to_string(root.join("wire"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|event| event["method"] == method)
        .count()
}

// Electron voiceCall.ts:87–99,194–198. End releases the local media lease and tells the call host.
// case: opens, and hangs up everything: microphone, connection, and Codex
#[test]
fn job185_call_hangs_up_the_window_media_and_codex() {
    let (mut rt, host, media) = window("", false);
    press_strip(&mut rt, "talk");
    drive_until(&mut rt, "the connected call has a Mute control", |rt| {
        rt.find("voice-call-mute").is_some()
    });
    assert_eq!(media.offered.load(Ordering::SeqCst), 1);
    assert_eq!(media.answered.load(Ordering::SeqCst), 1);
    assert_eq!(media.released.load(Ordering::SeqCst), 0);
    press_strip(&mut rt, "voice-call-end");
    assert_eq!(media.released.load(Ordering::SeqCst), 1);
    drive_until(&mut rt, "the Codex call did not stop after End", |rt| {
        rt.state.voice.call.is_none() && requests(&host.0, "thread/realtime/stop") == 1
    });
    assert!(!words(&rt).contains("Listening"));
}

// Electron voiceCall.ts:139,178–183. The catch runs the same cleanup after a refused SDP answer.
// case: stops Codex’s call when its answer is refused here (#9)
#[test]
fn job185_call_a_refused_answer_closes_media_and_stops_codex() {
    let (mut rt, host, media) = window("", true);
    press_strip(&mut rt, "talk");
    drive_until(
        &mut rt,
        "the refused answer did not stop the Codex call",
        |rt| rt.state.voice.call.is_none() && requests(&host.0, "thread/realtime/stop") == 1,
    );
    assert_eq!(media.offered.load(Ordering::SeqCst), 1);
    assert_eq!(media.answered.load(Ordering::SeqCst), 1);
    assert_eq!(media.released.load(Ordering::SeqCst), 1);
    assert_eq!(requests(&host.0, "thread/realtime/start"), 1);
    assert!(words(&rt).contains("The call could not start. Try again."));
    assert!(rt.find("voice-call-mute").is_none());
}

// Electron voiceCall.ts:96–101,131–133. Abort stops upstream before the held answer can land.
// case: is reached by End while Codex is still placing it (#5)
#[test]
fn job185_call_end_reaches_codex_before_the_held_answer() {
    let (mut rt, host, media) = window("hold-answer", false);
    press_strip(&mut rt, "talk");
    drive_until(&mut rt, "Codex did not get the call offer", |rt| {
        rt.find("voice-call-end").is_some() && requests(&host.0, "thread/realtime/start") == 1
    });
    assert!(words(&rt).contains("Calling Ada…"));
    assert!(rt.find("voice-call-mute").is_none());
    press_strip(&mut rt, "voice-call-end");
    assert_eq!(media.released.load(Ordering::SeqCst), 1);
    drive_until(
        &mut rt,
        "End did not reach Codex while its answer was held",
        |rt| rt.state.voice.call.is_none() && requests(&host.0, "thread/realtime/stop") == 1,
    );
    assert_eq!(media.offered.load(Ordering::SeqCst), 1);
    assert_eq!(media.answered.load(Ordering::SeqCst), 0);
    assert!(rt.find("voice-call-mute").is_none());
}

// Electron voiceCall.ts:147-164. The answer is not the connection: the window goes on calling until it is up.
// case: gives up in words when the connection never comes up (#10)
#[test]
fn job185_call_that_never_connects_says_so_and_stops_codex() {
    let (mut rt, host, media) = window("", false);
    *media.link.lock().unwrap() = Some(voice_audio::CallLink::Connecting);
    press_strip(&mut rt, "talk");
    drive_until(&mut rt, "the answer never reached the media", |_| media.answered.load(Ordering::SeqCst) == 1);
    for now in [2., 3., 4.] {
        rt.update(|s, tx| { tick(s, now, tx); });
        rt.frame(0.05);
    }
    assert!(words(&rt).contains("Calling Ada…"));
    assert!(rt.find("voice-call-mute").is_none());
    assert_eq!(media.released.load(Ordering::SeqCst), 0);

    let why = "The call did not connect. Check your internet connection and try again.";
    *media.link.lock().unwrap() = Some(voice_audio::CallLink::Ended(why));
    drive_until(&mut rt, "a call that never connected did not stop Codex", |rt| {
        rt.state.voice.call.is_none() && requests(&host.0, "thread/realtime/stop") == 1
    });
    assert!(words(&rt).contains(why));
    assert_eq!(media.released.load(Ordering::SeqCst), 1);
}

// Electron voiceCall.ts:166-187. A connection that is gone for good closes the call as End does, in its own words.
// case: says a dropped call dropped, after a disconnection that does not come back (#10)
#[test]
fn job185_call_that_drops_says_so_and_stops_codex() {
    let (mut rt, host, media) = window("", false);
    press_strip(&mut rt, "talk");
    drive_until(&mut rt, "the call never connected", |rt| rt.find("voice-call-mute").is_some());
    let why = "The connection to the voice service dropped.";
    *media.link.lock().unwrap() = Some(voice_audio::CallLink::Ended(why));
    drive_until(&mut rt, "a dropped call did not stop Codex", |rt| {
        rt.state.voice.call.is_none() && requests(&host.0, "thread/realtime/stop") == 1
    });
    assert!(words(&rt).contains(why));
    assert_eq!(media.released.load(Ordering::SeqCst), 1);
}
