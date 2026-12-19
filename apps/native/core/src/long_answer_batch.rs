//! A streamed batch is written before it is shown (`main/streamed-event-batches.ts`, `main/durable-event-updates.ts`,
//! `shared/streamed-updates.ts`).
//!
//! A long answer arrives as many small `message.delta` events. The run loop (`native::drive_runtime`) holds text for
//! up to [`STREAM_BATCH_MS`] and writes what waits in ONE write and one sync ([`LedgerWriter::append_all`]); any event
//! that is not text (a step, a tool, an ending) makes everything waiting due at once, so order is kept across both. A
//! batch is on disk whole before anything reads it: the window shows what the ledger holds, and
//! [`persist_event_updates`] hands a batch on only after its append returned. A write that fails stops the batcher:
//! what waited is dropped with it, and the run ends, as a failed single write always ended it.
//!
//! One durable write at a time (streamed-event-batches.ts): the run loop hands a batch to a [`Disk`] and reads on
//! while it is written; what arrives meanwhile waits, and goes in ONE append once the write in flight has landed
//! (codex-mission.ts 0.603, durable write pipelining). The closure forms (`push`, `tick`, `flush`) write at once, so no
//! write is ever left in flight by them.

use std::io;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::ledger_write::LedgerWriter;
use crate::runtime::Event;

/// How long text waits for company before it is written (`STREAM_BATCH_MS`).
pub const STREAM_BATCH_MS: u64 = 50;

/// Where a batch goes to be written: at most one is ever in flight (streamed-event-batches.ts `writer`).
pub trait Disk {
    /// Start writing `batch`.
    fn begin(&mut self, batch: Vec<Event>);
    /// How the write in flight went, once it has landed; with `wait`, once it lands.
    fn landed(&mut self, wait: bool) -> Option<io::Result<()>>;
}

/// A disk that writes each batch the moment it is begun.
struct AtOnce<F>(F, Option<io::Result<()>>);

impl<F: FnMut(Vec<Event>) -> io::Result<()>> Disk for AtOnce<F> {
    fn begin(&mut self, batch: Vec<Event>) {
        self.1 = Some((self.0)(batch));
    }
    fn landed(&mut self, _wait: bool) -> Option<io::Result<()>> {
        self.1.take()
    }
}

/// Text held for at most one window; anything else ready at once, behind it. A batch is written when it is ready and
/// no write is in flight; what is pushed while one is takes the next append.
pub struct StreamBatcher {
    waiting: Vec<Event>,
    deadline: Option<Instant>,
    window: Duration,
    /// What waits is due: written as soon as the disk is free.
    ready: bool,
    in_flight: bool,
    stopped: bool,
}

impl Default for StreamBatcher {
    fn default() -> Self {
        Self::with_window(Duration::from_millis(STREAM_BATCH_MS))
    }
}

impl StreamBatcher {
    pub fn with_window(window: Duration) -> Self {
        StreamBatcher { waiting: Vec::new(), deadline: None, window, ready: false, in_flight: false, stopped: false }
    }

    /// Events that wait to be written (`pendingCount`), not counting the write in flight.
    pub fn pending_count(&self) -> usize {
        self.waiting.len()
    }

    /// When the text that waits falls due, if any waits.
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Whether a write is on the disk.
    pub fn busy(&self) -> bool {
        self.in_flight
    }

    /// Take events in and write what is due at once.
    pub fn push(
        &mut self,
        events: Vec<Event>,
        now: Instant,
        write: impl FnMut(Vec<Event>) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut disk = AtOnce(write, None);
        self.push_on(events, now, &mut disk)?;
        self.land_all(&mut disk)
    }

    /// Write the text whose window has passed, without waiting for another record or a run ending.
    pub fn tick(&mut self, now: Instant, write: impl FnMut(Vec<Event>) -> io::Result<()>) -> io::Result<()> {
        let mut disk = AtOnce(write, None);
        self.tick_on(now, &mut disk)?;
        self.land_all(&mut disk)
    }

    /// Write everything waiting now (an approval's record, a run that ended, the process going away).
    pub fn flush(&mut self, write: impl FnMut(Vec<Event>) -> io::Result<()>) -> io::Result<()> {
        self.flush_on(&mut AtOnce(write, None))
    }

    fn land_all(&mut self, disk: &mut impl Disk) -> io::Result<()> {
        while self.in_flight {
            self.settle(disk, true)?;
        }
        Ok(())
    }

    /// Take events in. Text starts a window if none runs and nothing waits ready; anything else makes everything waiting
    /// ready now, written behind the write in flight, if one is.
    pub fn push_on(&mut self, events: Vec<Event>, now: Instant, disk: &mut impl Disk) -> io::Result<()> {
        self.settle(disk, false)?;
        if self.stopped || events.is_empty() {
            return Ok(());
        }
        let activity = events.iter().any(|event| event.kind != "message.delta");
        self.waiting.extend(events);
        if activity {
            self.ready = true;
            self.deadline = None;
            self.pump(disk);
        } else if !self.ready && self.deadline.is_none() {
            self.deadline = Some(now + self.window);
        }
        Ok(())
    }

    /// Make the text whose window has passed ready, and see whether the write in flight has landed.
    pub fn tick_on(&mut self, now: Instant, disk: &mut impl Disk) -> io::Result<()> {
        self.settle(disk, false)?;
        if self.deadline.is_some_and(|due| now >= due) {
            self.deadline = None;
            self.ready = true;
            self.pump(disk);
        }
        Ok(())
    }

    /// Write everything waiting, behind the write in flight, and wait until all of it has landed.
    pub fn flush_on(&mut self, disk: &mut impl Disk) -> io::Result<()> {
        self.deadline = None;
        while !self.stopped && (!self.waiting.is_empty() || self.in_flight) {
            self.ready = true;
            self.pump(disk);
            self.settle(disk, true)?;
        }
        self.ready = false;
        Ok(())
    }

    /// The write in flight, once it has landed (with `wait`, once it lands): the next ready batch then begins. A write
    /// that failed stops the batcher, and what waited is dropped with it.
    pub fn settle(&mut self, disk: &mut impl Disk, wait: bool) -> io::Result<()> {
        if !self.in_flight {
            return Ok(());
        }
        match disk.landed(wait) {
            None => Ok(()),
            Some(Ok(())) => {
                self.in_flight = false;
                self.pump(disk);
                Ok(())
            }
            Some(Err(error)) => {
                // A ledger that refused a batch takes no more: nothing after it would read back as part of the run.
                self.in_flight = false;
                self.stopped = true;
                self.waiting.clear();
                self.deadline = None;
                Err(error)
            }
        }
    }

    fn pump(&mut self, disk: &mut impl Disk) {
        if self.in_flight || self.stopped || !self.ready || self.waiting.is_empty() {
            return;
        }
        self.deadline = None;
        self.ready = false;
        self.in_flight = true;
        disk.begin(std::mem::take(&mut self.waiting));
    }
}

/// What a written batch shows (`streamedUpdates`): consecutive text as one update, every other event as its own.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamedUpdate {
    MessageDeltas(Vec<Value>),
    Event(Value),
}

impl StreamedUpdate {
    pub fn kind(&self) -> &'static str {
        match self {
            StreamedUpdate::MessageDeltas(_) => "message-deltas",
            StreamedUpdate::Event(_) => "event",
        }
    }

    pub fn sequences(&self) -> Vec<u64> {
        match self {
            StreamedUpdate::MessageDeltas(events) => events.iter().filter_map(|e| e["sequence"].as_u64()).collect(),
            StreamedUpdate::Event(event) => event["sequence"].as_u64().into_iter().collect(),
        }
    }
}

pub fn streamed_updates(events: &[Value]) -> Vec<StreamedUpdate> {
    let mut updates = Vec::new();
    let mut deltas = Vec::new();
    for event in events {
        if event["type"] == "message.delta" {
            deltas.push(event.clone());
        } else {
            if !deltas.is_empty() {
                updates.push(StreamedUpdate::MessageDeltas(std::mem::take(&mut deltas)));
            }
            updates.push(StreamedUpdate::Event(event.clone()));
        }
    }
    if !deltas.is_empty() {
        updates.push(StreamedUpdate::MessageDeltas(deltas));
    }
    updates
}

/// Write a batch, then let it be known, then shown (`persistEventUpdates`): an append that fails, or a `track` that
/// fails after it, shows nothing.
pub fn persist_event_updates(
    writer: &mut LedgerWriter,
    events: &[Event],
    track: impl FnOnce(&[Value]) -> io::Result<()>,
    mut emit: impl FnMut(StreamedUpdate),
) -> io::Result<()> {
    let kept = writer.append_all(events)?;
    track(&kept)?;
    for update in streamed_updates(&kept) {
        emit(update);
    }
    Ok(())
}

#[cfg(test)]
#[path = "long_answer_batch_tests.rs"]
mod tests;
