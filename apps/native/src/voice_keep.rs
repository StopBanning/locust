//! Keeps one side of a call's sound open while the device under it changes: headphones are plugged in, a headset turns
//! itself to another rate, a speaker is switched off. The call is not told unless it cannot be mended.
//!
//! In Electron the browser does this (Chromium 152, Electron 44.7). A speaker that changed is closed and opened again,
//! and the call goes on (services/audio/output_controller.cc:671 `ProcessDeviceChange`; on a Mac for a new default
//! speaker or rate, media/audio/mac/audio_manager_mac.cc:1060 `HandleDeviceChanges`). A microphone stays the one the
//! call began with, whatever the default becomes.
//!
//! One thing differs on purpose. A microphone that is taken away ends its track in Electron (content/browser/
//! renderer_host/media/media_devices_manager.cc:1688 `MaybeStopRemovedInputDevices`), `voiceCall.ts` does not listen for
//! that, and the person talks on unheard. Here the default microphone takes over, or the call ends and says so.

use super::peer::CANNOT_START;
use locust_core::invariants::lock;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex,
        mpsc::{self, Sender},
    },
    thread,
    time::{Duration, Instant},
};

/// How a device is tried again. A headset that turns itself round takes a second or two.
#[derive(Clone, Copy)]
pub(super) struct Tries {
    /// For a call that is starting, where someone waits for the answer.
    pub(super) to_start: u32,
    pub(super) to_mend: u32,
    pub(super) apart: Duration,
    /// Sound that lasted this long was mended: the next change has all its tries again.
    pub(super) steady: Duration,
}

pub(super) const TRIES: Tries = Tries {
    to_start: 3,
    to_mend: 10,
    apart: Duration::from_millis(250),
    steady: Duration::from_secs(5),
};

/// How often a microphone that stopped is asked for again before the default one is: about a second, the time Chromium
/// gives one that turns to another rate (media/audio/apple/audio_low_latency_input.cc:68 `kMaxErrorTimeout`).
const ITS_OWN: u32 = 5;

/// The microphone to open at this try: the call's `own`, and in the end whichever is the default now.
pub(super) fn microphone<Id>(own: Option<Id>, default: impl FnOnce() -> Option<Id>, tried: u32) -> Option<Id> {
    own.filter(|_| tried <= ITS_OWN).or_else(default)
}

/// What a device's stream says when it stops. It is told from whatever thread the system likes, and waits for nothing.
#[derive(Clone)]
pub(super) struct Stopped {
    tx: Sender<u32>,
    /// Which opening this was: a device that is already replaced may still have something to say.
    turn: u32,
}

impl Stopped {
    pub(super) fn tell(&self) {
        let _ = self.tx.send(self.turn);
    }
}

/// The stream that is open now; `None` once the call is over, and nothing is put there again.
type Held = Arc<Mutex<Option<Box<dyn Send>>>>;

/// Lets go of the device when dropped, and never waits for one that is being opened.
struct Keeper {
    held: Held,
    tx: Sender<u32>,
}

/// No opening has this number: it wakes the thread to see that the call is over.
const OVER: u32 = 0;

impl Drop for Keeper {
    fn drop(&mut self) {
        let stream = lock(&self.held).take();
        drop(stream);
        let _ = self.tx.send(OVER);
    }
}

/// Opens a device now, and again on a thread of its own each time it stops. `open` hands back what holds the stream
/// open, and is told how often it has been tried. `give_up` is called once that was too often.
pub(super) fn keep(
    mut open: impl FnMut(u32, Stopped) -> Result<Box<dyn Send>, ()> + Send + 'static,
    give_up: impl Fn() + Send + 'static,
    tries: Tries,
) -> Result<Box<dyn Send>, String> {
    let (tx, stops) = mpsc::channel();
    let mut turn = OVER;
    let mut open = {
        let tx = tx.clone();
        move |tried| {
            turn += 1;
            open(tried, Stopped { tx: tx.clone(), turn }).map(|stream| (turn, stream))
        }
    };
    let mut tried = 1;
    let (mut turn, stream) = loop {
        match open(tried) {
            Ok(opened) => break opened,
            Err(()) if tried < tries.to_start => thread::sleep(tries.apart),
            Err(()) => return Err(CANNOT_START.into()),
        }
        tried += 1;
    };
    // An empty box is a side whose device is between two openings.
    let held: Held = Arc::new(Mutex::new(Some(stream)));
    let keeper = Keeper { held: held.clone(), tx };
    // Says whether it has given up.
    let mend = move || -> bool {
        let (mut since, mut tried) = (Instant::now(), 0);
        while let Ok(stopped) = stops.recv() {
            if stopped == turn {
                if since.elapsed() >= tries.steady {
                    tried = 0;
                }
                let (now, stream) = loop {
                    // The old one first: two streams would both feed the call.
                    if !put(&held, Box::new(())) {
                        return false;
                    }
                    if tried == tries.to_mend {
                        return true;
                    }
                    if tried > 0 {
                        thread::sleep(tries.apart);
                        if lock(&held).is_none() {
                            return false;
                        }
                    }
                    tried += 1;
                    if let Ok(opened) = open(tried) {
                        break opened;
                    }
                };
                turn = now;
                if !put(&held, stream) {
                    return false;
                }
                since = Instant::now();
            } else if lock(&held).is_none() {
                return false;
            }
        }
        false
    };
    // Whatever goes wrong in here, a panic too, nobody is left talking to a call that does not hear them.
    let mending = move || if catch_unwind(AssertUnwindSafe(mend)).unwrap_or(true) { give_up() };
    match thread::Builder::new().name("talk-device".into()).spawn(mending) {
        Ok(_) => Ok(Box::new(keeper)),
        Err(_) => Err(CANNOT_START.into()),
    }
}

/// Puts `stream` in the place of the one that is open. A call that is over takes none: it is let go of at once.
fn put(held: &Held, stream: Box<dyn Send>) -> bool {
    let mut held = lock(held);
    let old = held.as_mut().map(|now| std::mem::replace(now, stream));
    drop(held);
    old.is_some()
}

#[cfg(test)]
#[path = "voice_keep_tests.rs"]
mod tests;
