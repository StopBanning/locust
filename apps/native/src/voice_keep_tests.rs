//! Devices that are only a list: which was opened, on which thread, and what is held open now.

use super::super::peer::{self, Devices, Input, Output, Transport};
use super::*;
use locust_core::voice_audio::CallLink;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const QUICK: Tries =
    Tries { to_start: 3, to_mend: 4, apart: Duration::from_millis(5), steady: Duration::from_secs(60) };

#[derive(Default)]
struct Seen {
    /// Each opening: which try it was, and the thread it was on.
    opened: Vec<(u32, Option<String>)>,
    /// How many of the next openings fail.
    refuse: usize,
    /// How long an opening takes.
    slow: Duration,
    streams: Vec<Stopped>,
}

/// A device in the hands of `keep`.
#[derive(Clone, Default)]
struct Device {
    seen: Arc<Mutex<Seen>>,
    open: Arc<AtomicUsize>,
    gave_up: Arc<AtomicUsize>,
}

struct Stream(Arc<AtomicUsize>);

impl Drop for Stream {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Device {
    fn refusing(refuse: usize) -> Self {
        let device = Self::default();
        lock(&device.seen).refuse = refuse;
        device
    }

    fn kept(&self, tries: Tries) -> Result<Box<dyn Send>, String> {
        let gave_up = self.gave_up.clone();
        let give_up = move || { gave_up.fetch_add(1, Ordering::AcqRel); };
        keep(self.opener(), give_up, tries)
    }

    fn opener(&self) -> impl FnMut(u32, Stopped) -> Result<Box<dyn Send>, ()> + Send + 'static {
        let device = self.clone();
        move |tried, stopped| {
            let slow = {
                let mut seen = lock(&device.seen);
                seen.opened.push((tried, thread::current().name().map(str::to_owned)));
                if seen.refuse > 0 {
                    seen.refuse -= 1;
                    return Err(());
                }
                seen.slow
            };
            thread::sleep(slow);
            assert_eq!(device.open.fetch_add(1, Ordering::AcqRel), 0, "two streams at once");
            lock(&device.seen).streams.push(stopped);
            Ok(Box::new(Stream(device.open.clone())))
        }
    }

    fn openings(&self) -> usize {
        lock(&self.seen).opened.len()
    }

    /// What the newest stream's error callback does when the device stops.
    fn stop(&self) {
        let stopped = lock(&self.seen).streams.last().unwrap().clone();
        stopped.tell();
    }

    /// The device is open again, for the `times`th time.
    fn is_back(&self, times: usize) {
        wait_for("the device is not back", || {
            lock(&self.seen).streams.len() == times && self.open.load(Ordering::Acquire) == 1
        });
    }
}

fn wait_for(why: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < until, "{why}");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_device_that_stops_is_opened_again_away_from_the_thread_that_said_so() {
    let device = Device::refusing(0);
    let kept = device.kept(QUICK).unwrap();
    lock(&device.seen).refuse = 2;
    device.stop();
    device.is_back(2);
    let opened = lock(&device.seen).opened.clone();
    assert_eq!(opened.iter().map(|(tried, _)| *tried).collect::<Vec<_>>(), [1, 1, 2, 3]);
    assert!(opened[1..].iter().all(|(_, on)| on.as_deref() == Some("talk-device")), "{opened:?}");
    assert_eq!(device.gave_up.load(Ordering::Acquire), 0);
    drop(kept);
    assert_eq!(device.open.load(Ordering::Acquire), 0, "let go of with the call");
}

#[test]
fn a_device_that_does_not_come_back_is_given_up_once() {
    let device = Device::refusing(0);
    let _kept = device.kept(QUICK).unwrap();
    lock(&device.seen).refuse = 100;
    device.stop();
    device.stop();
    wait_for("never gave up", || device.gave_up.load(Ordering::Acquire) > 0);
    thread::sleep(Duration::from_millis(50));
    assert_eq!((device.gave_up.load(Ordering::Acquire), device.openings()), (1, 1 + 4));
}

// Opening a headset can itself turn it to another rate, which stops it again: that must not go round for ever.
#[test]
fn a_device_that_stops_as_soon_as_it_opens_is_given_up_too_unless_it_lasted() {
    let device = Device::refusing(0);
    let _kept = device.kept(QUICK).unwrap();
    for times in 2..=5 {
        device.stop();
        device.is_back(times);
    }
    device.stop();
    wait_for("went round for ever", || device.gave_up.load(Ordering::Acquire) == 1);
    let device = Device::refusing(0);
    let _kept = device.kept(Tries { steady: Duration::ZERO, ..QUICK }).unwrap();
    for times in 2..=12 {
        device.stop();
        device.is_back(times);
    }
    assert_eq!(device.gave_up.load(Ordering::Acquire), 0, "each time it had lasted");
}

#[test]
fn what_a_replaced_stream_still_says_is_not_listened_to() {
    let device = Device::refusing(0);
    let _kept = device.kept(QUICK).unwrap();
    let old = lock(&device.seen).streams[0].clone();
    old.tell();
    old.tell();
    device.is_back(2);
    old.tell();
    thread::sleep(Duration::from_millis(50));
    assert_eq!(device.openings(), 2);
}

// A headset that went to another rate between being read and being opened.
#[test]
fn a_call_that_starts_tries_a_device_three_times_and_then_says_so() {
    let device = Device::refusing(2);
    assert!(device.kept(QUICK).is_ok());
    assert_eq!(device.openings(), 3);
    let device = Device::refusing(3);
    assert_eq!(device.kept(QUICK).err().unwrap(), "The call could not start. Try again.");
    assert_eq!((device.openings(), device.gave_up.load(Ordering::Acquire)), (3, 0));
}

#[test]
fn hanging_up_does_not_wait_for_a_device_that_is_being_opened_and_leaves_none_open() {
    let device = Device::refusing(0);
    let kept = device.kept(QUICK).unwrap();
    lock(&device.seen).slow = Duration::from_millis(300);
    device.stop();
    wait_for("not opened again", || device.openings() == 2);
    let hung_up = Instant::now();
    drop(kept);
    assert!(hung_up.elapsed() < Duration::from_millis(150), "waited {:?}", hung_up.elapsed());
    wait_for("never opened", || lock(&device.seen).streams.len() == 2);
    wait_for("left open after the call", || device.open.load(Ordering::Acquire) == 0);
    assert_eq!(device.gave_up.load(Ordering::Acquire), 0);
}

#[test]
fn a_panic_while_opening_gives_the_device_up() {
    let gave_up = Arc::new(AtomicBool::new(false));
    let (told, last) = (gave_up.clone(), Arc::new(Mutex::new(None)));
    let stream = last.clone();
    let open = move |_, stopped| {
        assert!(lock(&stream).is_none(), "on purpose: the second opening panics");
        *lock(&stream) = Some(stopped);
        Ok(Box::new(()) as Box<dyn Send>)
    };
    let _kept = keep(open, move || told.store(true, Ordering::Release), QUICK).unwrap();
    let stopped: Stopped = lock(&last).clone().unwrap();
    stopped.tell();
    wait_for("nobody was told", || gave_up.load(Ordering::Acquire));
}

// Not as Electron, where the call goes on and the person is not heard: see the top of voice_keep.rs.
#[test]
fn a_microphone_taken_away_makes_way_for_the_default_one_or_ends_the_call() {
    for (default, ends) in [(Some("built in"), false), (None, true)] {
        let there = Arc::new(Mutex::new(vec!["headset"]));
        let used = Arc::new(Mutex::new(Vec::new()));
        let gave_up = Arc::new(AtomicBool::new(false));
        let last: Arc<Mutex<Option<Stopped>>> = Arc::default();
        let (list, uses, stream, told) = (there.clone(), used.clone(), last.clone(), gave_up.clone());
        let mut own = None;
        let open = move |tried, stopped| {
            let list = lock(&list);
            let id = microphone(own, || list.last().copied(), tried).filter(|id| list.contains(id)).ok_or(())?;
            own = Some(id);
            lock(&uses).push((id, tried));
            *lock(&stream) = Some(stopped);
            Ok(Box::new(()) as Box<dyn Send>)
        };
        let tries = Tries { to_mend: TRIES.to_mend, ..QUICK };
        let _kept = keep(open, move || told.store(true, Ordering::Release), tries).unwrap();
        let stop = || lock(&last).take().unwrap().tell();
        // Another default is no reason to leave the one that works; it turned to another rate, and is asked for again.
        lock(&there).push("another");
        stop();
        wait_for("not opened again", || lock(&used).len() == 2);
        assert_eq!(*lock(&used), [("headset", 1), ("headset", 1)]);
        *lock(&there) = default.into_iter().collect();
        stop();
        if ends {
            wait_for("the person was left talking to nobody", || gave_up.load(Ordering::Acquire));
        } else {
            wait_for("the default did not take over", || lock(&used).len() == 3);
            assert_eq!(lock(&used)[2], ("built in", ITS_OWN + 1));
            assert!(!gave_up.load(Ordering::Acquire));
        }
    }
}

/// A computer whose speaker is `keep`'s to look after, as `CpalDevices` leaves it.
struct Computer {
    speaker: Device,
    output: Arc<Mutex<Option<Output>>>,
}

impl Devices for Computer {
    fn microphone(&self, input: Input) -> Result<Box<dyn Send>, String> {
        Ok(Box::new(input))
    }

    fn speaker(&self, output: Output) -> Result<Box<dyn Send>, String> {
        let give_up = output.fault();
        *lock(&self.output) = Some(output);
        keep(self.speaker.opener(), give_up, QUICK)
    }
}

/// Says 0.5 for ever.
struct Voice;

impl Transport for Voice {
    fn offer(&self) -> &str { "offer" }
    fn accept(&mut self, _answer: &str) -> Result<(), String> { Ok(()) }
    fn send(&mut self, _samples: &[f32]) -> Result<(), String> { Ok(()) }
    fn receive(&mut self) -> Result<Option<Vec<f32>>, String> { Ok(Some(vec![0.5; peer::FRAME])) }
}

#[test]
fn a_call_goes_on_while_its_speaker_changes_and_ends_when_there_is_none() {
    let computer = Computer { speaker: Device::refusing(0), output: Arc::default() };
    let mut call = peer::open(Box::new(Voice), &computer, &AtomicBool::new(false)).unwrap();
    // Before the answer too: asking a headset for its microphone is what turns it round.
    computer.speaker.stop();
    computer.speaker.is_back(2);
    call.accept("answer").unwrap();
    let speaks = || lock(&computer.output).as_mut().unwrap().next() == 0.5;
    wait_for("the voice was not played", speaks);
    lock(&computer.speaker.seen).refuse = 2;
    computer.speaker.stop();
    computer.speaker.is_back(3);
    assert_eq!(call.link(), CallLink::Connected);
    wait_for("the voice did not go on", speaks);
    lock(&computer.speaker.seen).refuse = 100;
    computer.speaker.stop();
    wait_for("a call with no speaker went on", || matches!(call.link(), CallLink::Ended(_)));
    assert_eq!(call.link(), CallLink::Ended(super::super::rtc::DROPPED));
}
