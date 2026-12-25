//! `--bench-switch` (round 34, Colin's ask 30: "switching conversations, there's like a hitching or loading"). The
//! person's own window over the data folder the environment names, exactly as a launch opens it, that opens
//! conversations from the sidebar one after another, says on stdout how long each took to draw, and quits:
//!
//! `locust-switch-times {"switches":[{"label":…,"conversation":…,"bytes":…,"items":…,"first_frame_ms":…,"shown_ms":…},…]}`
//!
//! - The run waits for the whole list to land and its newest conversations to warm (ledger_warming.rs), as a person
//!   who switches a moment after launch finds them, then waits `SETTLE` between switches.
//! - Each switch is the sidebar row's press (`open_recent`, what `open_sidebar_mission` calls), timed from the press:
//!   `first_frame_ms` to the next frame drawn at all, `shown_ms` to the first frame drawn with that conversation read
//!   (its pane no longer loading, its thread on screen). `shown_ms` is the switch time.
//! - The switches, in order: `short`, `long` (both cold: not among the warmed newest), then `short_again` and
//!   `long_again` (back to one just left, which is parked). `--switch-short <id>` and `--switch-long <id>` name the
//!   two; otherwise they are the smallest and the largest record listed and not warmed.
//! - `bytes` is the conversation's record file, `items` what its thread holds once shown.
//!
//! A switch not drawn within the run's limit is `null`. Test tooling: a `--bench` flag, so the build that ships refuses
//! it (main.rs `tooling_flag`). The clock is the driver's own, so the tests give it ticks, never the wall clock.
use super::*;
use std::cell::RefCell;

#[cfg(test)]
#[path = "switch_times_tests.rs"]
mod tests;

/// The flag itself.
pub(crate) const FLAG: &str = "--bench-switch";
/// How the line on stdout starts.
pub(crate) const PREFIX: &str = "locust-switch-times";
/// How long the window rests before each press: the last switch's frames are done, as a person's would be.
pub(crate) const SETTLE: Duration = Duration::from_millis(800);
/// How long a run waits for every switch before it says what it has and quits.
pub(crate) const LIMIT: Duration = Duration::from_secs(90);
/// The switches, in order: which pick each presses.
const ORDER: [(&str, usize); 4] = [("short", 0), ("long", 1), ("short_again", 0), ("long_again", 1)];

/// A conversation the run opens.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pick {
    pub id: String,
    pub bytes: u64,
}

/// One switch as it went.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Switch {
    pub label: &'static str,
    pub pick: Pick,
    pub items: usize,
    pub first_frame: Option<Duration>,
    pub shown: Option<Duration>,
}

pub(crate) struct Driver {
    now: Box<dyn FnMut() -> Duration>,
    asked: [Option<String>; 2],
    picks: Option<Vec<Pick>>,
    switches: Vec<Switch>,
    pressed_at: Option<Duration>,
    rested_from: Option<Duration>,
}

impl Driver {
    /// A driver on `now`'s clock, opening the two conversations `asked` names, or choosing them when not named.
    pub(crate) fn new(now: impl FnMut() -> Duration + 'static, asked: [Option<String>; 2]) -> Self {
        Self { now: Box::new(now), asked, picks: None, switches: Vec::new(), pressed_at: None, rested_from: None }
    }

    /// Every switch is drawn, or there was nothing to switch to.
    pub(crate) fn done(&self) -> bool {
        self.picks.as_ref().is_some_and(|picks| picks.len() < 2 || self.switches.len() == ORDER.len())
            && self.pressed_at.is_none()
    }

    /// From the window's poll: once the list is whole and warmed, the next press, after a rest. True when it pressed.
    pub(crate) fn poll(&mut self, s: &mut State, tx: &mut Tx) -> bool {
        if self.picks.is_none() {
            if !ready(s) {
                return false;
            }
            self.picks = Some(choose(s, &self.asked));
        }
        if self.done() || self.pressed_at.is_some() {
            return false;
        }
        let now = (self.now)();
        let rested_from = *self.rested_from.get_or_insert(now);
        if now < rested_from + SETTLE {
            tx.wake_after(rested_from + SETTLE - now);
            return false;
        }
        let (label, at) = ORDER[self.switches.len()];
        let pick = self.picks.as_ref().expect("chosen above")[at].clone();
        let Some(row) = s.recent.iter().find(|row| row.id == pick.id).cloned() else {
            // Gone from the list since it was chosen: said as a switch never drawn.
            self.switches.push(Switch { label, pick, items: 0, first_frame: None, shown: None });
            self.picks = Some(Vec::new());
            return false;
        };
        self.switches.push(Switch { label, pick, items: 0, first_frame: None, shown: None });
        self.pressed_at = Some((self.now)());
        open_recent(s, row, tx);
        true
    }

    /// From the window's frame report: times the switch in flight. True once every switch is drawn.
    pub(crate) fn frame_drawn(&mut self, s: &State) -> bool {
        if let Some(pressed_at) = self.pressed_at {
            let now = (self.now)();
            let switch = self.switches.last_mut().expect("a press is a switch");
            switch.first_frame.get_or_insert(now.saturating_sub(pressed_at));
            if let Some(pane) = s.ledger.as_ref().filter(|pane| shows(pane, &switch.pick.id)) {
                switch.shown = Some(now.saturating_sub(pressed_at));
                switch.items = pane.items.len();
                self.pressed_at = None;
                self.rested_from = Some(now);
            }
        }
        self.done()
    }

    /// The line the run prints.
    pub(crate) fn line(&self) -> String {
        let ms = |at: Option<Duration>| at.map_or(serde_json::Value::Null, |at| serde_json::json!((at.as_secs_f64() * 10_000.0).round() / 10.0));
        let switches: Vec<serde_json::Value> = self.switches.iter().map(|switch| serde_json::json!({
            "label": switch.label,
            "conversation": switch.pick.id,
            "bytes": switch.pick.bytes,
            "items": switch.items,
            "first_frame_ms": ms(switch.first_frame),
            "shown_ms": ms(switch.shown),
        })).collect();
        format!("{PREFIX} {}", serde_json::json!({ "switches": switches }))
    }
}

/// The whole list has landed and its newest conversations are warmed: what a person switching finds.
fn ready(s: &State) -> bool {
    !s.recent.is_empty()
        && !s.recents.is_pending()
        && s.recents.warmer.staged.is_none()
        && !s.recents.warmer.job.is_pending()
}

/// A pane that draws `id`'s thread, read.
fn shows(pane: &LedgerPane, id: &str) -> bool {
    pane.conversation.conversation_id.as_deref() == Some(id) && !pane.loading && !pane.items.is_empty()
}

/// The two conversations to open: the ones `asked` names when listed, otherwise the smallest and the largest record
/// listed that is not warmed (so both opens are cold).
pub(crate) fn choose(s: &State, asked: &[Option<String>; 2]) -> Vec<Pick> {
    let size = |id: &str| native::find_ledger(id).and_then(|path| std::fs::metadata(path).ok()).map_or(0, |m| m.len());
    let listed = |id: &str| s.recent.iter().any(|row| row.id == id);
    if let [Some(short), Some(long)] = asked {
        return [short, long].into_iter().filter(|id| listed(id)).map(|id| Pick { id: id.clone(), bytes: size(id) }).collect();
    }
    let warm: HashSet<&str> = s.parked_ledgers.iter().filter_map(|pane| pane.conversation.conversation_id.as_deref()).collect();
    let mut cold: Vec<Pick> = s.recent.iter()
        .filter(|row| !warm.contains(row.id.as_str()))
        .map(|row| Pick { id: row.id.clone(), bytes: size(&row.id) })
        .filter(|pick| pick.bytes > 0)
        .collect();
    cold.sort_by(|a, b| a.bytes.cmp(&b.bytes).then_with(|| a.id.cmp(&b.id)));
    match (cold.first(), cold.last()) {
        (Some(short), Some(long)) if short != long => vec![short.clone(), long.clone()],
        _ => Vec::new(),
    }
}

thread_local! {
    // The window's poll and frame report both run on the UI thread, the thread `main` starts on.
    static DRIVER: RefCell<Option<Driver>> = const { RefCell::new(None) };
}

fn driven_poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let changed = poll(s, now, tx);
    DRIVER.with(|driver| driver.borrow_mut().as_mut().is_some_and(|driver| driver.poll(s, tx))) || changed
}

fn options(args: &[String]) -> Result<[Option<String>; 2], String> {
    let mut asked = [None, None];
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let slot = match flag.as_str() {
            FLAG => continue,
            "--switch-short" => 0,
            "--switch-long" => 1,
            _ => return Err(format!("unsupported {FLAG} argument: {flag}")),
        };
        let id = args.next().filter(|id| locust_core::ledger::safe_id(id)).ok_or_else(|| format!("{flag} requires a conversation id"))?;
        asked[slot] = Some(id.clone());
    }
    if asked[0].is_some() != asked[1].is_some() {
        return Err("--switch-short and --switch-long go together".into());
    }
    Ok(asked)
}

/// `--bench-switch [--switch-short <id> --switch-long <id>]`: run the window, switch, print the line, quit.
pub(crate) fn run(args: &[String]) {
    let asked = options(args).unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(2);
    });
    let clock = std::time::Instant::now();
    DRIVER.with(|driver| *driver.borrow_mut() = Some(Driver::new(move || clock.elapsed(), asked)));
    let app = main_window_look(App::new(AppSpec {
        poll: Some(driven_poll),
        fonts: look::BASE_FONTS,
        families: look::families_for(
            &locust_core::workspace_settings::startup_code_font(locust_core::native::store().as_ref()),
        ),
        ..window_fallback::main_window_spec((1215.0, 800.0))
    }))
    .args(Vec::<String>::new())
    .on_close(on_close)
    .on_quit(on_quit);
    let handle = app.handle();
    let limit = handle.clone();
    std::thread::spawn(move || {
        std::thread::sleep(LIMIT);
        limit.quit();
    });
    app.on_frame_drawn(move |rt| {
        if DRIVER.with(|driver| driver.borrow_mut().as_mut().is_some_and(|driver| driver.frame_drawn(&rt.state))) {
            handle.quit();
        }
    })
    .run();
    DRIVER.with(|driver| {
        if let Some(driver) = driver.borrow_mut().take() {
            println!("{}", driver.line());
        }
    });
    locust_core::engine_api::api().wait_for_shutdown();
}
