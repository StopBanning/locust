//! The Native PTY has no xterm IPC: batch bytes into the same frame window before
//! committing them to vt100. Holding the bounded producer also fills the OS PTY
//! buffer, which pauses a flood without sending a signal to a shell's process group.
use std::{
    io::Read,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

const FRAME: Duration = Duration::from_millis(16);
const MAX_PENDING: usize = 256 * 1024;

#[derive(Default)]
struct Pending {
    bytes: Vec<u8>,
    first: Option<Instant>,
    eof: bool,
}
#[derive(Default)]
struct Frames {
    pending: Mutex<Pending>,
    changed: Condvar,
}

impl Frames {
    fn write(&self, mut bytes: &[u8]) {
        let mut state = crate::invariants::lock(&self.pending);
        while !bytes.is_empty() {
            state = self.changed.wait_while(state, |p| p.bytes.len() >= MAX_PENDING)
                .unwrap_or_else(|stale| stale.into_inner());
            let n = bytes.len().min(MAX_PENDING - state.bytes.len());
            if state.first.is_none() {
                state.first = Some(Instant::now());
            }
            state.bytes.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            self.changed.notify_all();
        }
    }

    fn finish(&self) {
        crate::invariants::lock(&self.pending).eof = true;
        self.changed.notify_all();
    }

    fn frame(&self) -> Option<Vec<u8>> {
        let mut state = crate::invariants::lock(&self.pending);
        loop {
            if state.bytes.is_empty() && state.eof { return None; }
            if let Some(first) = state.first {
                let left = FRAME.saturating_sub(first.elapsed());
                if left.is_zero() || state.eof {
                    state.first = None;
                    let batch = std::mem::take(&mut state.bytes);
                    self.changed.notify_all();
                    return Some(batch);
                }
                state = self.changed.wait_timeout(state, left)
                    .unwrap_or_else(|stale| stale.into_inner()).0;
            } else {
                state = self.changed.wait(state).unwrap_or_else(|stale| stale.into_inner());
            }
        }
    }
}

pub(super) fn read(
    mut reader: impl Read + Send + 'static,
    mut apply: impl FnMut(&[u8]) + Send + 'static,
    on_eof: impl FnOnce() + Send + 'static,
) {
    struct Finish(Arc<Frames>);
    impl Drop for Finish {
        fn drop(&mut self) {
            self.0.finish();
        }
    }
    struct RunOnDrop<F: FnOnce()>(Option<F>);
    impl<F: FnOnce()> Drop for RunOnDrop<F> {
        fn drop(&mut self) {
            if let Some(f) = self.0.take() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            }
        }
    }

    let frames = Arc::new(Frames::default());
    let input = Finish(frames.clone());
    std::thread::spawn(move || {
        let _finish = input;
        let mut bytes = [0; 8192];
        loop {
            match reader.read(&mut bytes) {
                Ok(n @ 1..) => _finish.0.write(&bytes[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                _ => break,
            }
        }
    });
    std::thread::spawn(move || {
        let _eof = RunOnDrop(Some(on_eof));
        while let Some(bytes) = frames.frame() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                apply(&bytes);
            }));
        }
    });
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::{collections::VecDeque, sync::mpsc};

    // A timed read can be fed one packet at a time; disconnect is the real reader EOF.
    struct Reads(mpsc::Receiver<&'static [u8]>, VecDeque<u8>);
    impl Read for Reads {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.1.is_empty() {
                let Ok(next) = self.0.recv() else { return Ok(0); };
                self.1.extend(next);
            }
            let n = self.1.len().min(buf.len());
            for (i, b) in self.1.drain(..n).enumerate() { buf[i] = b; }
            Ok(n)
        }
    }

    // case: keeps output in frame-sized batches and flushes the last text before exit
    // Electron: apps/desktop/src/main/a-terminal-belongs-to-the-person-and-ends-with-the-app.test.ts:77–88.
    #[test]
    fn output_batches_bytes_and_flushes_final_text_before_exit() {
        let frames = Frames::default();
        frames.write(b"hello");
        frames.write(b" world");
        assert_eq!(frames.frame().unwrap(), b"hello world");
        let (feed, receive) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let data = tx.clone();
        read(Reads(receive, VecDeque::new()), move |bytes| {
            data.send(Some(bytes.to_vec())).unwrap();
        }, move || tx.send(None).unwrap());
        feed.send(b"last").unwrap();
        drop(feed);
        let wait = Duration::from_secs(3);
        assert_eq!(rx.recv_timeout(wait).unwrap(), Some(b"last".to_vec()), "last bytes must reach the parser before EOF");
        assert_eq!(rx.recv_timeout(wait).unwrap(), None);

        // The same final flush, through Terminal::open's owned PTY and actual
        // poll boundary, reaches vt100 before the exit is visible.
        #[cfg(unix)]
        {
            let mut terminal = super::super::Terminal::open(
                &std::env::temp_dir(), std::path::Path::new("/bin/sh"),
                &["-c", "printf 'final text'"],
            ).unwrap();
            let until = Instant::now() + Duration::from_secs(8);
            while terminal.exit.is_none() {
                terminal.poll().unwrap();
                assert!(Instant::now() < until, "the PTY reader flushes and EOF settles the real terminal");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(terminal.exit, Some(0));
            assert!(crate::invariants::lock(&terminal.screen).screen().contents().contains("final text"),
                "the real PTY's final batch reaches vt100 before publishing exit");
        }
    }

    #[test]
    pub(crate) fn a_flood_cannot_queue_more_than_a_frame_budget_and_releases_the_producer() {
        let frames = Arc::new(Frames::default());
        assert_eq!(MAX_PENDING, 256 * 1024, "the PTY producer pauses at 256 KiB");
        frames.write(&vec![b'x'; 256 * 1024]);
        let (entered, wait_entered) = mpsc::channel();
        let (wrote, wait_wrote) = mpsc::channel();
        let more = frames.clone();
        let thread = std::thread::spawn(move || {
            entered.send(()).unwrap();
            more.write(b"tail");
            wrote.send(()).unwrap();
        });
        let wait = Duration::from_secs(3);
        wait_entered.recv_timeout(wait).unwrap();
        assert!(wait_wrote.recv_timeout(Duration::from_millis(20)).is_err(), "the flood must backpressure until the frame drains");
        assert_eq!(frames.frame().unwrap().len(), 256 * 1024);
        wait_wrote.recv_timeout(wait).unwrap();
        thread.join().unwrap();
        assert_eq!(frames.frame().unwrap(), b"tail");
    }

    #[test]
    fn a_panicking_frame_still_applies_later_frames_and_calls_on_eof_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let (feed, receive) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let data = tx.clone();
        let eofs = Arc::new(AtomicUsize::new(0));
        let eofs_bg = eofs.clone();
        let (bad, seen_bad) = mpsc::channel();
        read(
            Reads(receive, VecDeque::new()),
            move |bytes| {
                if bytes == b"bad" {
                    bad.send(()).unwrap();
                    panic!("boom applying terminal frame");
                }
                data.send(Some(bytes.to_vec())).unwrap();
            },
            move || {
                eofs_bg.fetch_add(1, Ordering::SeqCst);
                tx.send(None).unwrap();
            },
        );
        feed.send(b"bad").unwrap();
        // The next packet goes in once the bad frame is being applied: a slow machine would join the two into one.
        let wait = Duration::from_secs(10);
        seen_bad.recv_timeout(wait).expect("the bad frame is applied on its own");
        feed.send(b"good").unwrap();
        drop(feed);

        assert_eq!(
            rx.recv_timeout(wait).unwrap(),
            Some(b"good".to_vec()),
            "later frame must still apply after a panicking frame"
        );
        assert_eq!(
            rx.recv_timeout(wait).unwrap(),
            None,
            "on_eof must still run after a panicking frame"
        );
        assert_eq!(eofs.load(Ordering::SeqCst), 1, "on_eof must run once");
    }
}
