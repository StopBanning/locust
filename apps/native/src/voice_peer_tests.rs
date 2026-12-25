use super::*;
use locust_core::voice_audio::CallLink;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Heard {
    input: Option<peer::Input>,
    output: Option<peer::Output>,
    order: Vec<&'static str>,
    fed: Vec<Vec<f32>>,
}

type Shared = Arc<Mutex<Heard>>;

#[derive(Clone)]
struct FakeDevices {
    shared: Shared,
    speaker_fails: bool,
    cancel_after_mic: Option<Arc<AtomicBool>>,
}

struct Lease(Shared, &'static str);

impl Drop for Lease {
    fn drop(&mut self) {
        let mut shared = self.0.lock().unwrap();
        shared.order.push(self.1);
        match self.1 {
            "mic shut" => {
                shared.input.take();
            }
            "speaker shut" => {
                shared.output.take();
            }
            _ => {}
        }
    }
}

impl peer::Devices for FakeDevices {
    fn microphone(&self, input: peer::Input) -> Result<Box<dyn Send>, String> {
        let mut shared = self.shared.lock().unwrap();
        shared.order.push("mic open");
        shared.input = Some(input);
        if let Some(cancel) = &self.cancel_after_mic {
            cancel.store(true, Ordering::Release);
        }
        Ok(Box::new(Lease(self.shared.clone(), "mic shut")))
    }

    fn speaker(&self, output: peer::Output) -> Result<Box<dyn Send>, String> {
        let mut shared = self.shared.lock().unwrap();
        shared.order.push("speaker tried");
        if self.speaker_fails {
            return Err("audio device busy".into());
        }
        shared.output = Some(output);
        Ok(Box::new(Lease(self.shared.clone(), "speaker shut")))
    }
}

struct Loopback {
    _lease: Lease,
    echo: VecDeque<Vec<f32>>,
}

impl peer::Transport for Loopback {
    fn offer(&self) -> &str {
        "loopback offer"
    }

    fn accept(&mut self, answer: &str) -> Result<(), String> {
        self._lease.0.lock().unwrap().order.push("peer answer");
        if answer == "loopback answer" {
            Ok(())
        } else {
            Err("The answer was refused.".into())
        }
    }

    fn send(&mut self, samples: &[f32]) -> Result<(), String> {
        self._lease.0.lock().unwrap().fed.push(samples.to_vec());
        self.echo.push_back(samples.iter().map(|v| -*v).collect());
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<Vec<f32>>, String> {
        Ok(self.echo.pop_front())
    }
}

fn fixture(
    speaker_fails: bool,
    cancel_after_mic: Option<Arc<AtomicBool>>,
) -> (NativeAudio, Shared) {
    let shared: Shared = Arc::default();
    let transport = shared.clone();
    let access = shared.clone();
    let audio = NativeAudio {
        access: Box::new(move |_| {
            access.lock().unwrap().order.push("access allowed");
            Access::Allowed
        }),
        peer: Some(Box::new(move |_| {
            transport.lock().unwrap().order.push("peer open");
            Ok(Box::new(Loopback {
                _lease: Lease(transport.clone(), "peer shut"),
                echo: VecDeque::new(),
            }))
        })),
        call_devices: Box::new(FakeDevices {
            shared: shared.clone(),
            speaker_fails,
            cancel_after_mic,
        }),
        ..NativeAudio::new()
    };
    (audio, shared)
}

fn next_sample(shared: &Shared) -> f32 {
    shared.lock().unwrap().output.as_mut().unwrap().next()
}

#[test]
fn talk_peer_sends_and_plays_samples_only_after_the_answer_and_ends_cleanly() {
    let (audio, shared) = fixture(false, None);
    let mut call = audio.call(&AtomicBool::new(false)).unwrap();
    assert_eq!(call.offer(), "loopback offer");
    assert_eq!(
        &shared.lock().unwrap().order,
        &["access allowed", "peer open", "mic open", "speaker tried"]
    );
    shared
        .lock()
        .unwrap()
        .input
        .as_ref()
        .unwrap()
        .samples(&[0.9]);
    assert_eq!(next_sample(&shared), 0.0);
    assert!(shared.lock().unwrap().fed.is_empty());

    call.accept("loopback answer").unwrap();
    shared
        .lock()
        .unwrap()
        .input
        .as_ref()
        .unwrap()
        .samples(&[0.25, -0.5, 0.75]);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let heard = next_sample(&shared);
        if heard != 0.0 {
            assert_eq!(heard, -0.25);
            break;
        }
        assert!(Instant::now() < deadline, "no playback arrived");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(next_sample(&shared), 0.5);
    assert_eq!(next_sample(&shared), -0.75);
    assert_eq!(next_sample(&shared), 0.0);
    assert_eq!(&shared.lock().unwrap().fed, &[vec![0.25, -0.5, 0.75]]);
    drop(call);
    let ended = shared.lock().unwrap();
    assert!(ended.input.is_none());
    assert!(ended.output.is_none());
    assert_eq!(
        ended
            .order
            .iter()
            .filter(|&&event| event == "peer shut")
            .count(),
        1
    );
    assert_eq!(
        ended
            .order
            .iter()
            .filter(|&&event| event == "mic shut")
            .count(),
        1
    );
    assert_eq!(
        ended
            .order
            .iter()
            .filter(|&&event| event == "speaker shut")
            .count(),
        1
    );
}

#[test]
fn talk_peer_cancel_before_open_never_asks_and_cancel_after_mic_does_not_open_speaker() {
    let (audio, shared) = fixture(false, None);
    assert_eq!(
        audio.call(&AtomicBool::new(true)).err().unwrap(),
        peer::CANCELLED
    );
    assert!(shared.lock().unwrap().order.is_empty());

    let cancel = Arc::new(AtomicBool::new(false));
    let (audio, shared) = fixture(false, Some(cancel.clone()));
    assert_eq!(audio.call(&cancel).err().unwrap(), peer::CANCELLED);
    assert_eq!(
        &shared.lock().unwrap().order,
        &[
            "access allowed",
            "peer open",
            "mic open",
            "mic shut",
            "peer shut"
        ]
    );
}

#[test]
fn talk_peer_a_refused_answer_closes_both_audio_devices_before_returning() {
    let (audio, shared) = fixture(false, None);
    let mut call = audio.call(&AtomicBool::new(false)).unwrap();
    assert_eq!(
        call.accept("bad answer").unwrap_err(),
        "The answer was refused."
    );
    let (mic_closed, speaker_closed, silent, peer_closed) = {
        let state = shared.lock().unwrap();
        (
            state.input.is_none(),
            state.output.is_none(),
            state.fed.is_empty(),
            state.order.contains(&"peer shut"),
        )
    };
    assert!(mic_closed);
    assert!(speaker_closed);
    assert!(silent);
    assert!(peer_closed);
}

#[test]
fn talk_peer_an_unanswered_offer_releases_everything_when_dropped() {
    let (audio, shared) = fixture(false, None);
    drop(audio.call(&AtomicBool::new(false)).unwrap());
    let state = shared.lock().unwrap();
    assert!(state.input.is_none());
    assert!(state.output.is_none());
    assert!(state.order.contains(&"peer shut"));
    assert!(!state.order.contains(&"peer answer"));
}

#[test]
// case: turns the microphone off when the audio cannot be built (#8)
fn turns_the_microphone_off_when_the_audio_cannot_be_built_8() {
    let (audio, shared) = fixture(true, None);
    assert_eq!(
        audio.call(&AtomicBool::new(false)).err().unwrap(),
        "The call could not start. Try again."
    );
    let held = shared.lock().unwrap();
    assert_eq!(
        &held.order,
        &[
            "access allowed",
            "peer open",
            "mic open",
            "speaker tried",
            "mic shut",
            "peer shut"
        ]
    );
    assert!(held.input.is_none());
    assert!(held.output.is_none());
    assert!(held.fed.is_empty());
}

// My break: with `Access::Cancelled => {}` in `call`, a person who pressed Escape while the system was still asking
// for the microphone got a call opened anyway. The cancel flag does not say so here; the answer does (28 Nov 2026).
#[test]
fn talk_peer_escape_while_the_system_asks_for_the_microphone_opens_nothing() {
    let (mut audio, shared) = fixture(false, None);
    let asked = shared.clone();
    audio.access = Box::new(move |_| {
        asked.lock().unwrap().order.push("access cancelled");
        Access::Cancelled
    });
    assert_eq!(audio.call(&AtomicBool::new(false)).err().unwrap(), peer::CANCELLED);
    assert_eq!(
        &shared.lock().unwrap().order,
        &["access cancelled"],
        "no peer, microphone or speaker was opened"
    );
}

// Electron renderer/src/voiceCall.ts:190–192 mutes the outgoing track, not playback.
#[test]
fn muting_talk_drops_microphone_samples_and_unmuting_resumes() {
    let (audio, shared) = fixture(false, None);
    let mut call = audio.call(&AtomicBool::new(false)).unwrap();
    call.accept("loopback answer").unwrap();
    let capture = |sample| shared.lock().unwrap().input.as_ref().unwrap().samples(&[sample]);
    let hear = || {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let sample = next_sample(&shared);
            if sample != 0.0 { break sample; }
            assert!(Instant::now() < deadline, "no playback arrived");
            std::thread::sleep(Duration::from_millis(5));
        }
    };

    capture(0.25);
    assert_eq!(hear(), -0.25);
    call.set_muted(true);
    // Feed a whole device batch while muted. Even under a blocked/suspended worker these
    // samples must never wait in its queue or leak out on the next unmute.
    for _ in 0..4 { capture(0.5); }
    call.set_muted(false);
    capture(0.75);
    assert_eq!(hear(), -0.75);
    assert_eq!(&shared.lock().unwrap().fed, &[vec![0.25], vec![0.75]]);
}

/// A wire whose first send waits until the test lets it go, so a frame can sit in the
/// queue while Mute is pressed.
struct HeldWire {
    shared: Shared,
    release: std::sync::mpsc::Receiver<()>,
    held: bool,
}

impl peer::Transport for HeldWire {
    fn offer(&self) -> &str {
        "held offer"
    }

    fn accept(&mut self, _answer: &str) -> Result<(), String> {
        Ok(())
    }

    fn send(&mut self, samples: &[f32]) -> Result<(), String> {
        self.shared.lock().unwrap().fed.push(samples.to_vec());
        if !self.held {
            self.held = true;
            let _ = self.release.recv_timeout(Duration::from_secs(5));
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<Vec<f32>>, String> {
        Ok(None)
    }
}

// Electron renderer/src/voiceCall.ts:190–192: once Mute is on, nothing more goes out,
// including a frame the microphone queued just before the press.
#[test]
fn muting_talk_holds_back_a_frame_already_queued_before_the_press() {
    let shared: Shared = Arc::default();
    let (let_go, release) = std::sync::mpsc::channel();
    let release = Mutex::new(Some(release));
    let wire = shared.clone();
    let audio = NativeAudio {
        access: Box::new(|_| Access::Allowed),
        peer: Some(Box::new(move |_| {
            Ok(Box::new(HeldWire {
                shared: wire.clone(),
                release: release.lock().unwrap().take().unwrap(),
                held: false,
            }))
        })),
        call_devices: Box::new(FakeDevices {
            shared: shared.clone(),
            speaker_fails: false,
            cancel_after_mic: None,
        }),
        ..NativeAudio::new()
    };
    let mut call = audio.call(&AtomicBool::new(false)).unwrap();
    call.accept("held answer").unwrap();
    let capture = |sample| shared.lock().unwrap().input.as_ref().unwrap().samples(&[sample]);
    let sent = |count: usize| {
        let deadline = Instant::now() + Duration::from_secs(2);
        while shared.lock().unwrap().fed.len() < count {
            assert!(Instant::now() < deadline, "the wire never got frame {count}");
            std::thread::sleep(Duration::from_millis(2));
        }
    };

    capture(0.1);
    sent(1); // the relay is now inside the held send
    capture(0.2); // queued before the press
    call.set_muted(true);
    let_go.send(()).unwrap();
    // Staying muted, nothing may follow the frame that was already on the wire.
    std::thread::sleep(Duration::from_millis(200));
    let fed = shared.lock().unwrap().fed.clone(); // never fail while holding the lock the audio thread needs
    assert_eq!(fed, [vec![0.1]]);
    call.set_muted(false);
    capture(0.3);
    sent(2);
    let fed = shared.lock().unwrap().fed.clone();
    assert_eq!(fed, [vec![0.1], vec![0.3]]);
}

// case: apps/desktop/src/renderer/src/voiceCall.ts:56–62,189–192 — measure the actual PCM lane, not transcript events
#[test]
fn talk_peer_measures_recent_outgoing_and_incoming_pcm_and_consumes_the_levels() {
    let (audio, shared) = fixture(false, None);
    let mut call = audio.call(&AtomicBool::new(false)).unwrap();
    call.accept("loopback answer").unwrap();
    shared.lock().unwrap().input.as_ref().unwrap().samples(&[0.04, -0.12]);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if next_sample(&shared) != 0. { break; }
        assert!(Instant::now() < deadline, "loopback PCM never reached the speaker");
        std::thread::sleep(Duration::from_millis(5));
    }
    // The two directions have the same RMS even though the loopback reverses the samples.
    let expected = (0.008_f32).sqrt() * 5.;
    let mut read = [0.0_f32; 2];
    loop {
        let levels = call.take_levels();
        read = [read[0].max(levels[0]), read[1].max(levels[1])];
        if read.iter().all(|level| *level > 0.0) { break; }
        // The audio consumer can collect the chunk before the worker publishes its
        // meter. Wait for the worker, rather than depending on the thread interleave.
        assert!(Instant::now() < deadline, "one media direction never published a measured level: {read:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
    let [you, voice] = read;
    assert!((you - expected).abs() < 0.001);
    assert!((voice - expected).abs() < 0.001);
    assert_eq!(call.take_levels(), [0.0, 0.0], "old samples cannot hold the orb on");
}

/// A far end that always has more to say, on a line that can be ended.
struct Talker {
    asked: Arc<std::sync::atomic::AtomicUsize>,
    link: Arc<Mutex<CallLink>>,
}

impl peer::Transport for Talker {
    fn offer(&self) -> &str {
        "talker offer"
    }

    fn accept(&mut self, _: &str) -> Result<(), String> {
        Ok(())
    }

    fn send(&mut self, _: &[f32]) -> Result<(), String> {
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<Vec<f32>>, String> {
        self.asked.fetch_add(1, Ordering::AcqRel);
        Ok(Some(vec![0.5; peer::FRAME]))
    }

    fn link(&self) -> CallLink {
        *self.link.lock().unwrap()
    }
}

fn talker() -> (NativeAudio, Shared, Arc<std::sync::atomic::AtomicUsize>, Arc<Mutex<CallLink>>) {
    let (audio, shared) = fixture(false, None);
    let asked = Arc::<std::sync::atomic::AtomicUsize>::default();
    let link = Arc::new(Mutex::new(CallLink::Connecting));
    let line = (asked.clone(), link.clone());
    let peer: peer::Factory = Box::new(move |_| Ok(Box::new(Talker { asked: line.0.clone(), link: line.1.clone() })));
    (NativeAudio { peer: Some(peer), ..audio }, shared, asked, link)
}

fn wait_for(why: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(Instant::now() < deadline, "{why}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

// What waits between the voice and the speaker is delay in the conversation, so the speaker's pace sets it.
#[test]
fn talk_peer_fetches_the_voice_as_fast_as_the_speaker_plays_it() {
    let (audio, shared, asked, _link) = talker();
    let mut call = audio.call(&AtomicBool::new(false)).unwrap();
    call.accept("answer").unwrap();
    wait_for("the voice was never fetched", || asked.load(Ordering::Acquire) >= 2);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(asked.load(Ordering::Acquire), 2, "a speaker that has not started needs 40 ms and no more");
    for _ in 0..peer::FRAME * 3 {
        while next_sample(&shared) == 0.0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    std::thread::sleep(Duration::from_millis(100));
    let fetched = asked.load(Ordering::Acquire);
    assert!((5..=6).contains(&fetched), "three frames played, two waiting and one begun: {fetched}");
}

// Electron voiceCall.ts:147–187: the window is told how the connection stands, and a lost one frees both devices.
// case: says a dropped call dropped, after a disconnection that does not come back (#10)
#[test]
fn talk_peer_passes_on_the_connection_and_shuts_both_devices_when_it_is_lost() {
    let (audio, shared, _asked, link) = talker();
    let mut call = audio.call(&AtomicBool::new(false)).unwrap();
    call.accept("answer").unwrap();
    assert_eq!(call.link(), CallLink::Connecting, "an accepted answer is not a connection");
    *link.lock().unwrap() = CallLink::Connected;
    wait_for("the connection was not passed on", || call.link() == CallLink::Connected);
    let why = "The connection to the voice service dropped.";
    *link.lock().unwrap() = CallLink::Ended(why);
    wait_for("the devices stayed open", || {
        let shared = shared.lock().unwrap();
        shared.input.is_none() && shared.output.is_none()
    });
    assert_eq!(call.link(), CallLink::Ended(why));
}

// Electron has no words of its own for a lost sound device; the call is over all the same.
#[test]
fn talk_peer_a_failed_sound_device_ends_the_call_rather_than_leaving_it_silent() {
    let (audio, shared, _asked, link) = talker();
    *link.lock().unwrap() = CallLink::Connected;
    let mut call = audio.call(&AtomicBool::new(false)).unwrap();
    call.accept("answer").unwrap();
    wait_for("the call never connected", || call.link() == CallLink::Connected);
    shared.lock().unwrap().output.as_ref().unwrap().fault()();
    wait_for("the call went on without a speaker", || matches!(call.link(), CallLink::Ended(_)));
}
