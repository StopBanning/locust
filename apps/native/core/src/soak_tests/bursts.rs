//! ROW 2, BURSTS: a fake agent prints 50,000 records as fast as it can while the engine's reader is held slow, once for
//! each runtime reader that has a queue: the shared process-runner bound (records.rs, 2,048, Claude Code here), Codex's
//! app-server (codex.rs, 4,096), ACP (acp.rs, 20,000) and OpenCode 1's server (opencode_serve.rs, 20,000). The run
//! either keeps every record or ends with the sentence Electron uses at Electron's bound. It never hangs and never drops
//! records silently.
//!
//! Every record carries its number (`<17>`). What the run kept is read back from its events: the distinct numbers seen.
//! "Every record" is all of 0..n. A run that stopped keeps a whole prefix 0..k (no hole before the stop) and says
//! Electron's sentence (packages/runtime-adapters: claude-events.ts, codex-app-server-run.ts, acp-run.ts,
//! opencode-serve-run.ts). "Never hangs": the run ends within `UNDER_LOAD` of the reader starting to read, and a call
//! into the engine that never returns fails the test too (`bounded`).
//!
//! The bounds are Electron's numbers, written here, never read from the engine's own constants: a bound raised or
//! lowered in the engine has to show. A run under Electron's bound keeps every record. Past it, a held reader that
//! stops at Electron's bound in Electron (`stops_past_bound`) must stop, keeping no more than the bound; Codex's reader
//! waits for room instead (the agent's pipe holds the rest), so it may keep every record.
use super::*;
use crate::{
    approval::Mode,
    runtime::{Runtime, Turn, acp::Acp, claude::Claude, codex::Codex, opencode::OpenCode},
};

const N: usize = 50_000;
const ELECTRON_CLAUDE: &str = "Claude Code sent output faster than Locust could record it, so the run was stopped rather than leave a gap in its record. Sending it again usually works.";
const ELECTRON_CODEX: &str = "Codex sent output faster than Locust could record it, so the run was stopped rather than leave a gap in its record. Sending it again usually works.";
const ELECTRON_ACP: &str = "The agent sent output faster than Locust could record it, so the run was stopped rather than leave a gap in its record. Sending it again usually works.";
const ELECTRON_OPENCODE: &str = "OpenCode sent output faster than Locust could record it, so the run was stopped rather than leave a gap in its record. Sending it again usually works.";
/// Electron's queue bounds (packages/runtime-adapters): process-runner.ts 2,048, codex-app-server-run.ts 4,096,
/// acp-run.ts 20,000, opencode-serve-run.ts 20,000.
const BOUND_CLAUDE: usize = 2_048;
const BOUND_CODEX: usize = 4_096;
const BOUND_ACP: usize = 20_000;
const BOUND_OPENCODE: usize = 20_000;

fn fixture(name: &str) -> String {
    format!("{}/src/soak_tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Reader {
    /// Reads nothing for two seconds after the start, then as fast as it can: the engine busy writing a batch.
    Held,
    /// Reads one event a millisecond... at most: a sleep of 1 ms after every 100 events, from the start.
    Slow,
}

struct Outcome {
    end: String,
    message: String,
    /// Distinct record numbers kept, in the order first seen.
    seen: Vec<usize>,
    events: usize,
    took_ms: f64,
    /// Of that, the time spent inside the engine's `next_event` (the rest is this test reading the events).
    engine_ms: f64,
    /// The largest event payload, in bytes.
    biggest: usize,
}

/// The record numbers (`<17>`) in a text, in order.
fn numbers(text: &str, out: &mut Vec<usize>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            let mut j = i + 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && j < b.len() && b[j] == b'>' {
                out.push(text[i + 1..j].parse().unwrap());
                i = j;
            }
        }
        i += 1;
    }
}

fn turn(folder: &Path, id: &str) -> Turn {
    Turn {
        prompt: "Synthetic prompt".into(),
        folder: folder.to_path_buf(),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::Ask,
        approvals: None,
        mission_id: format!("soak_burst_{id}"),
        run_id: format!("run_soak_burst_{id}"),
    }
}

fn drive(rt: &mut dyn Runtime, t: &Turn, reader: Reader) -> Outcome {
    rt.start(t).unwrap();
    if reader == Reader::Held {
        std::thread::sleep(Duration::from_secs(2));
    }
    let start = Instant::now();
    let mut raw = Vec::new();
    let mut events = 0;
    let mut engine = Duration::ZERO;
    let mut biggest = 0;
    loop {
        assert!(
            start.elapsed() < crate::load_waits::UNDER_LOAD,
            "the run hung: no ending {:?} after the reader began ({events} events read)",
            crate::load_waits::UNDER_LOAD
        );
        let asked = Instant::now();
        let next = rt.next_event().unwrap();
        engine += asked.elapsed();
        let Some(e) = next else { continue };
        events += 1;
        if reader == Reader::Slow && events % 100 == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        let text = e.payload.to_string();
        biggest = biggest.max(text.len());
        numbers(&text, &mut raw);
        if matches!(e.kind.as_str(), "run.completed" | "run.failed" | "run.cancelled") {
            let mut seen = Vec::new();
            let mut had = std::collections::HashSet::new();
            for n in raw {
                if had.insert(n) {
                    seen.push(n);
                }
            }
            return Outcome {
                end: e.kind.clone(),
                message: e.payload["message"].as_str().unwrap_or_default().to_owned(),
                seen,
                events,
                took_ms: since(start),
                engine_ms: engine.as_secs_f64() * 1000.0,
                biggest,
            };
        }
    }
}

/// Kept every record, or stopped with Electron's sentence and a whole prefix: the line for the notes, or what is wrong.
fn judge(who: &str, reader: Reader, n: usize, bound: usize, stops_past_bound: bool, electron: &str, o: &Outcome) -> Result<String, String> {
    let line = format!(
        "{who} {reader:?} n={n} bound={bound}: {} after {:.0} ms reading ({:.0} ms in the engine), {} events (largest {} B), {} records kept{}",
        o.end,
        o.took_ms,
        o.engine_ms,
        o.events,
        o.biggest,
        o.seen.len(),
        if o.message.is_empty() { String::new() } else { format!(", said: {:?}", o.message) }
    );
    eprintln!("{line}");
    // Kept in order, no hole: the k records kept are exactly 0..k.
    if !o.seen.iter().enumerate().all(|(i, &v)| i == v) {
        return Err(format!("{who}: the records kept are not a whole prefix (a record dropped silently): {line}"));
    }
    if o.end == "run.completed" {
        if o.seen.len() != n {
            return Err(format!("{who}: the run completed without every record: {line}"));
        }
        if reader == Reader::Held && stops_past_bound && n > bound {
            return Err(format!("{who}: a held reader kept every record past Electron's bound of {bound}: {line}"));
        }
        return Ok(line);
    }
    if n <= bound {
        return Err(format!("{who}: the run stopped under Electron's bound of {bound}: {line}"));
    }
    if o.end != "run.failed" || o.seen.len() >= n {
        return Err(format!("{who}: neither every record nor a stop: {line}"));
    }
    // Held, nothing is read until the queue has overflowed, so no more than the bound can have been kept. A slow reader
    // takes records out while they come, so it can keep more than the bound before the queue fills.
    if reader == Reader::Held && o.seen.len() > bound {
        return Err(format!("{who}: more records kept than Electron's bound before stopping: {line}"));
    }
    if o.message != electron {
        return Err(format!("{who}: the run stopped without Electron's sentence ({electron:?}): {line}"));
    }
    Ok(line)
}

/// Runs one burst on a thread of its own and waits for it no longer than the run itself may take (the reader's
/// `UNDER_LOAD`, after a held reader's two seconds and the agent's start). `drive` checks the time only between calls,
/// so a call into the engine that never returns would hold the test for ever; here it fails it. A run that panics
/// panics here with its own message.
fn bounded(run: impl FnOnce() -> Result<String, String> + std::marker::Send + 'static) -> Result<String, String> {
    bounded_within(crate::load_waits::UNDER_LOAD + Duration::from_secs(30), run)
}

fn bounded_within(limit: Duration, run: impl FnOnce() -> Result<String, String> + std::marker::Send + 'static) -> Result<String, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let _ = tx.send(run());
    });
    match rx.recv_timeout(limit) {
        Ok(said) => {
            let _ = thread.join();
            said
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => match thread.join() {
            Err(panic) => std::panic::resume_unwind(panic),
            Ok(()) => unreachable!("the run ended without an outcome"),
        },
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            panic!("the run hung inside a call into the engine: no outcome {limit:?} after it started")
        }
    }
}

// ---- the four readers ------------------------------------------------------------------------------------------

fn claude(n: usize, reader: Reader) -> Result<String, String> {
    bounded(move || claude_run(n, reader))
}

fn claude_run(n: usize, reader: Reader) -> Result<String, String> {
    let t = Temp::new("burst-claude");
    let mut c = Command::new("python3");
    c.arg(fixture("soak-claude-burst.py")).env("SOAK_RECORDS", n.to_string()).current_dir(t.0.join("work"));
    let mut rt = Claude::spawn(&mut c).unwrap();
    let o = drive(&mut rt, &turn(&t.0.join("work"), "claude"), reader);
    judge("claude (records.rs)", reader, n, BOUND_CLAUDE, true, ELECTRON_CLAUDE, &o)
}

fn codex(n: usize, reader: Reader) -> Result<String, String> {
    bounded(move || codex_run(n, reader))
}

fn codex_run(n: usize, reader: Reader) -> Result<String, String> {
    let t = Temp::new("burst-codex");
    let mut c = Command::new("python3");
    c.arg(FAKE).arg("burst").env("SOAK_RECORDS", n.to_string()).current_dir(t.0.join("work"));
    let mut rt = Codex::spawn(&mut c).unwrap();
    let o = drive(&mut rt, &turn(&t.0.join("work"), "codex"), reader);
    judge("codex (codex.rs)", reader, n, BOUND_CODEX, false, ELECTRON_CODEX, &o)
}

fn acp(n: usize, reader: Reader) -> Result<String, String> {
    bounded(move || acp_run(n, reader))
}

fn acp_run(n: usize, reader: Reader) -> Result<String, String> {
    let t = Temp::new("burst-acp");
    let mut c = Command::new("python3");
    c.arg(fixture("soak-acp-burst.py")).env("SOAK_RECORDS", n.to_string()).current_dir(t.0.join("work"));
    let mut rt = Acp::spawn(&mut c).unwrap();
    let o = drive(&mut rt, &turn(&t.0.join("work"), "acp"), reader);
    judge("acp (acp.rs)", reader, n, BOUND_ACP, true, ELECTRON_ACP, &o)
}

fn opencode(n: usize, reader: Reader) -> Result<String, String> {
    bounded(move || opencode_run(n, reader))
}

fn opencode_run(n: usize, reader: Reader) -> Result<String, String> {
    let t = Temp::new("burst-opencode");
    let exe = t.0.join("opencode");
    fs::copy(fixture("soak-opencode-serve-burst.py"), &exe).unwrap();
    fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let store = t.store();
    let folder = t.0.join("work");
    let mut c = crate::runtime::opencode::command_for_version(exe, "1.18.27", &folder, Mode::Ask, &store, false).unwrap();
    c.env("SOAK_RECORDS", n.to_string());
    let mut rt = OpenCode::spawn(&mut c).unwrap();
    let o = drive(&mut rt, &turn(&folder, "opencode"), reader);
    judge(
        "opencode serve (opencode_serve.rs)",
        reader,
        n,
        BOUND_OPENCODE,
        true,
        ELECTRON_OPENCODE,
        &o,
    )
}

// ---- short forms: 50,000 records against a held reader, once each ----------------------------------------------

#[test]
fn burst_claude_records_short() {
    claude(N, Reader::Held).unwrap();
}

/// The same burst against a slow reader, which takes records out while they still arrive: after the queue overflows,
/// the reader thread must stop taking records, or what reaches the queue after the overflow follows a gap (held, the
/// agent has finished before anything is read, so a reader that carries on past the overflow leaves no gap to see).
#[test]
fn burst_claude_records_slow_short() {
    claude(N, Reader::Slow).unwrap();
}

#[test]
fn burst_codex_short() {
    codex(N, Reader::Held).unwrap();
}

#[test]
fn burst_acp_short() {
    acp(N, Reader::Held).unwrap();
}

#[test]
fn burst_opencode_serve_short() {
    opencode(N, Reader::Held).unwrap();
}

// ---- long form: every reader, held and slow, past the bound and under it, three times -----------------------------

#[test]
#[ignore = "long form (every reader x held/slow x past/under its bound x 3): cargo test -p locust-core bursts_long -- --ignored --nocapture"]
fn bursts_long() {
    let mut lines = Vec::new();
    let mut faults = Vec::new();
    let readers: [(fn(usize, Reader) -> Result<String, String>, usize); 4] = [
        (claude, BOUND_CLAUDE),
        (codex, BOUND_CODEX),
        (acp, BOUND_ACP),
        (opencode, BOUND_OPENCODE),
    ];
    for round in 0..3 {
        for (run, bound) in readers {
            for reader in [Reader::Held, Reader::Slow] {
                for n in [N, bound / 2] {
                    match run(n, reader) {
                        Ok(l) => lines.push(format!("round {round}: {l}")),
                        Err(f) => faults.push(format!("round {round}: {f}")),
                    }
                }
            }
        }
    }
    for l in &lines {
        eprintln!("ok    {l}");
    }
    for f in &faults {
        eprintln!("FAULT {f}");
    }
    assert!(faults.is_empty(), "{} of {} runs found a fault", faults.len(), faults.len() + lines.len());
}

/// How the time to read a burst under the bound grows with its size, for each reader: the engine's own milliseconds
/// in `next_event`, held reader. A reader whose time grows with the square of the records takes most of a minute on a
/// long answer just under its bound. The rule: a record read at 95% of the bound costs no more than three times what
/// one costs at a sixteenth of it.
/// SOAK-NOTES row 2c (fixed): ACP and OpenCode 1 held a growing answer by scrubbing it whole again with every chunk.
#[test]
fn bursts_scale_long() {
    let readers: [(&str, fn(usize, Reader) -> Result<String, String>, usize); 4] = [
        ("claude", claude, BOUND_CLAUDE),
        ("codex", codex, BOUND_CODEX),
        ("acp", acp, BOUND_ACP),
        ("opencode", opencode, BOUND_OPENCODE),
    ];
    let mut faults = Vec::new();
    for (who, run, bound) in readers {
        // Time is what is measured, and another build on the machine stretches it (gate 25 Dec: 0.028 ms a record at
        // 1250, 0.177 at 19000, on a run that is flat alone). So a reader that looks slow is timed again, up to three
        // times: one whose time grows with the square of the records looks slow every time.
        let mut slow = None;
        for _ in 0..3 {
            slow = None;
            match grows(who, run, bound) {
                Ok(grew) if grew.0 > 3.0 => slow = Some(grew.1),
                Ok(_) => {}
                Err(broken) => faults.extend(broken),
            }
            if slow.is_none() {
                break;
            }
        }
        faults.extend(slow);
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

/// How many times dearer a record is at 95% of `bound` than at a sixteenth of it, with the words for it; or the runs
/// that found a fault.
fn grows(who: &str, run: fn(usize, Reader) -> Result<String, String>, bound: usize) -> Result<(f64, String), Vec<String>> {
    let mut faults = Vec::new();
    let mut per_record = Vec::new();
    for n in [bound / 16, bound / 8, bound / 4, bound / 2, bound - bound / 20] {
        match run(n, Reader::Held) {
            Ok(line) => {
                let ms: f64 = line.split(" ms in the engine").next().unwrap().rsplit('(').next().unwrap().parse().unwrap();
                per_record.push((n, ms / n as f64));
            }
            Err(f) => faults.push(f),
        }
    }
    if !faults.is_empty() {
        return Err(faults);
    }
    let (first, last) = (per_record[0], per_record[per_record.len() - 1]);
    // The engine counts whole milliseconds and drops the rest: a smallest burst that read as 0 made any growth
    // infinite (gate 28 Nov: "0.000 ms a record ... (infx)"), and one that read as 1 had cost nearly 2 (gate 25
    // Dec: 1, 6, 16, 31, 65 ms for 256 to 3892 records, flat from 512 on, called 4.3x). So the smallest burst is
    // taken at the most it can have cost, the millisecond after the one it reads as; a reader whose time grows
    // with the square of the records still shows it, since the largest burst costs over 200 times the smallest.
    let grew = last.1 / (first.1 + 1.0 / first.0 as f64);
    let said = format!(
        "{who}: reading time grows with the burst: {:.3} ms a record at {} records, {:.3} at {} ({grew:.1}x)",
        first.1, first.0, last.1, last.0
    );
    eprintln!("{who}: {:.3} ms a record at {} records, {:.3} at {} ({grew:.1}x)", first.1, first.0, last.1, last.0);
    Ok((grew, said))
}

/// The watchdog itself: a burst whose call into the engine never returns fails within its limit, saying so, instead of
/// holding the suite (`drive` looks at the time only between calls).
#[test]
fn a_burst_whose_engine_call_never_returns_fails_instead_of_holding_the_suite() {
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    let (done_tx, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            bounded_within(Duration::from_millis(200), move || {
                let _ = blocked.recv();
                Ok("returned".into())
            })
        }));
        let _ = done_tx.send(said.map_err(|panic| panic.downcast_ref::<String>().cloned().unwrap_or_default()));
    });
    let said = done.recv_timeout(crate::load_waits::UNDER_LOAD);
    drop(release);
    let said = said.expect("the burst was held by a call that never returned");
    let words = said.expect_err("a call that never returned was taken as an outcome");
    assert!(words.contains("hung inside a call into the engine"), "{words}");
}

// ---- a stop keeps what was queued (round 49) -------------------------------------------------------------------

/// Records an agent may send before its first numbered one that share the queue with them (its session, its message,
/// a step's start): OpenCode 1's server sends three.
const OPENING: usize = 8;

/// A run stopped at the bound keeps what Electron's queue held when it overflowed. `lose()` ends the queue, and its
/// reader still yields every record queued before the end (codex-app-server-run.ts `NotificationQueue`: `next()` takes
/// from `queued` before it looks at `ended`), so the mission writes them down before it reads the run's end. A stop
/// therefore keeps at least the bound, less the agent's opening records: never none.
fn kept_the_queue(who: &str, bound: usize, o: &Outcome, line: String) -> Result<String, String> {
    if o.end == "run.failed" && o.seen.len() + OPENING < bound {
        return Err(format!(
            "{who}: the stop dropped what was queued before it ({} records kept, Electron keeps the {bound} it queued): {line}",
            o.seen.len()
        ));
    }
    Ok(line)
}

/// An ACP burst that also checks its stop kept the queue; with `thoughts`, every other chunk is the agent's thinking.
fn acp_kept(n: usize, reader: Reader, thoughts: bool) -> Result<String, String> {
    bounded(move || {
        let t = Temp::new("burst-acp-kept");
        let mut c = Command::new("python3");
        c.arg(fixture("soak-acp-burst.py"))
            .env("SOAK_RECORDS", n.to_string())
            .env("SOAK_THOUGHTS", if thoughts { "1" } else { "0" })
            .current_dir(t.0.join("work"));
        let mut rt = Acp::spawn(&mut c).unwrap();
        let o = drive(&mut rt, &turn(&t.0.join("work"), "acp"), reader);
        let line = judge("acp (acp.rs)", reader, n, BOUND_ACP, true, ELECTRON_ACP, &o)?;
        kept_the_queue("acp (acp.rs)", BOUND_ACP, &o, line)
    })
}

/// An OpenCode 1 serve burst that also checks its stop kept the queue.
fn opencode_kept(n: usize, reader: Reader) -> Result<String, String> {
    bounded(move || {
        let t = Temp::new("burst-opencode-kept");
        let exe = t.0.join("opencode");
        fs::copy(fixture("soak-opencode-serve-burst.py"), &exe).unwrap();
        fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let store = t.store();
        let folder = t.0.join("work");
        let mut c = crate::runtime::opencode::command_for_version(exe, "1.18.27", &folder, Mode::Ask, &store, false).unwrap();
        c.env("SOAK_RECORDS", n.to_string());
        let mut rt = OpenCode::spawn(&mut c).unwrap();
        let o = drive(&mut rt, &turn(&folder, "opencode"), reader);
        let who = "opencode serve (opencode_serve.rs)";
        let line = judge(who, reader, n, BOUND_OPENCODE, true, ELECTRON_OPENCODE, &o)?;
        kept_the_queue(who, BOUND_OPENCODE, &o, line)
    })
}

/// Held past its bound, the ACP reader's queue fills with 20,000 records and the next one stops the run. Those 20,000
/// are the turn's answer so far: kept, then the stop said (it kept none).
#[test]
fn a_held_acp_burst_stopped_at_its_bound_keeps_what_was_queued() {
    acp_kept(N, Reader::Held, false).unwrap();
}

/// The same with the agent thinking between its words: the thoughts queued before the stop are kept as its thinking.
#[test]
fn a_held_acp_burst_of_thoughts_and_words_keeps_both_up_to_the_stop() {
    acp_kept(N, Reader::Held, true).unwrap();
}

/// Held past its bound, OpenCode's event queue fills with 20,000 events and the next one stops the run: the text they
/// carry is kept, then the stop said (it kept none).
#[test]
fn a_held_opencode_serve_burst_stopped_at_its_bound_keeps_what_was_queued() {
    opencode_kept(N, Reader::Held).unwrap();
}

/// A reply far longer than the 262,144 UTF-16 units the driver held of a growing part (50,000 records, about 340,000
/// units), read as it comes: every piece is passed on, in order. Electron's driver holds the whole text and passes on
/// what is new each time (opencode-serve-run.ts `held.text += delta`, `sendPartial`), so nothing in its middle is lost.
#[test]
fn a_slow_read_opencode_serve_reply_longer_than_a_held_part_keeps_every_piece() {
    opencode_kept(N, Reader::Slow).unwrap();
}

/// The long form's every way, for ACP and OpenCode 1's server, once, in the ordinary suite (a few seconds: the runs go
/// side by side): held and slow, past the bound and under it, ACP with and without its thinking. Each keeps a whole
/// prefix; each stop keeps what was queued and says Electron's sentence; each run under the bound keeps every record.
#[test]
fn acp_and_opencode_serve_bursts_every_way_keep_a_whole_prefix() {
    let mut runs: Vec<(String, std::thread::JoinHandle<Result<String, String>>)> = Vec::new();
    for reader in [Reader::Held, Reader::Slow] {
        for n in [N, BOUND_ACP / 2] {
            for thoughts in [false, true] {
                runs.push((format!("acp {reader:?} n={n} thoughts={thoughts}"), std::thread::spawn(move || acp_kept(n, reader, thoughts))));
            }
        }
        for n in [N, BOUND_OPENCODE / 2] {
            runs.push((format!("opencode {reader:?} n={n}"), std::thread::spawn(move || opencode_kept(n, reader))));
        }
    }
    let faults: Vec<String> = runs
        .into_iter()
        .filter_map(|(what, run)| match run.join() {
            Ok(Ok(_)) => None,
            Ok(Err(fault)) => Some(fault),
            Err(_) => Some(format!("{what}: panicked")),
        })
        .collect();
    assert!(faults.is_empty(), "{faults:#?}");
}
