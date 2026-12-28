//! WHERE THE SECONDS BEFORE "STARTED" WENT (Electron `start-timing.ts`, 0.602). The ledger recorded when a mission was
//! created and when the runtime said it had started, and nothing in between: a median 4.5 to 10.5 s per runtime that
//! nobody could split between Locust's own start path and the CLI's boot. The start path marks when each of its phases
//! began, the writer marks when the runtime first said it had begun, and the run's end writes one host note with the
//! durations -- shown under Details, kept in the saved record, and the first thing to read when a start feels slow.
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};

// The engine can be a separate process from the ledger reader. An empty marker alongside the
// native ledger carries the live phase without adding a pretend runtime event to the record.
fn reading_marker(ledger: &std::path::Path) -> std::path::PathBuf {
    ledger.with_extension("reading-folder")
}

pub(crate) struct ReadingFolder(std::path::PathBuf);

impl ReadingFolder {
    pub(crate) fn begin(store: &crate::store::Store, mission: &str) -> Option<Self> {
        let marker = reading_marker(&store.write_path(mission).ok()?);
        // The marker is the final file, never a temporary for path-based
        // publication. Write it with the checked store while its parent
        // and protected directory identities remain held on Windows.
        store.write_new_file_in(marker.parent()?, marker.file_name()?.to_str()?, |_| Ok(())).ok()?;
        Some(Self(marker))
    }
}

impl Drop for ReadingFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) fn reading_folder(ledger: &std::path::Path) -> bool {
    std::fs::symlink_metadata(reading_marker(ledger)).is_ok_and(|m| m.is_file())
}

// The same kind of marker for a start the runtime has to set itself up for first (codex-mission.ts:1762): what the
// person waits on is that, not "Starting", while the timing still records the real phase.
fn first_setup_marker(ledger: &std::path::Path) -> std::path::PathBuf {
    ledger.with_extension("first-setup")
}

pub(crate) struct FirstSetup(std::path::PathBuf);

impl FirstSetup {
    pub(crate) fn begin(store: &crate::store::Store, mission: &str) -> Option<Self> {
        let marker = first_setup_marker(&store.write_path(mission).ok()?);
        // The marker is the final file, never a temporary for path-based
        // publication. Write it with the checked store while its parent
        // and protected directory identities remain held on Windows.
        store.write_new_file_in(marker.parent()?, marker.file_name()?.to_str()?, |_| Ok(())).ok()?;
        Some(Self(marker))
    }
}

impl Drop for FirstSetup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) fn first_setup(ledger: &std::path::Path) -> bool {
    std::fs::symlink_metadata(first_setup_marker(ledger)).is_ok_and(|m| m.is_file())
}

/// index.ts:2960 `setsItselfUp`: OpenCode 1 whose first-start install has not run on this machine yet.
pub fn sets_itself_up(runtime: &str, cli_version: Option<&str>, will_set_up: impl FnOnce() -> bool) -> bool {
    runtime == "opencode" && cli_version.is_some_and(|v| v.split('.').next() == Some("1")) && will_set_up()
}

/// The live line for such a start once the runtime is being started, for a runtime Locust names (as
/// `thread_view::launched_phase_label` names "Starting Codex").
pub fn setting_up_label(runtime: &str) -> Option<String> {
    let name = crate::inspector::runtime_display_name(runtime);
    (name != runtime).then(|| start_phase_label(Some(Phase::RuntimeFirstSetup), name))
}

/// The start path's phases, in the order they run (Electron's `StartPhase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Looking,
    Briefing,
    ReadingFolder,
    StartingRuntime,
    /// OpenCode's first start on a clean machine installs its plugin package first (0.780).
    RuntimeFirstSetup,
}

const ORDER: [Phase; 4] = [Phase::Looking, Phase::Briefing, Phase::ReadingFolder, Phase::StartingRuntime];

/// `shared/start-phase.ts` `startPhaseLabel`: what the live line says while a teammate's turn is starting.
pub fn start_phase_label(phase: Option<Phase>, runtime_name: &str) -> String {
    match phase {
        Some(Phase::Looking) => format!("Looking for {runtime_name}"),
        Some(Phase::Briefing) => "Briefing".into(),
        Some(Phase::ReadingFolder) => "Reading the folder".into(),
        Some(Phase::StartingRuntime) => format!("Starting {runtime_name}"),
        Some(Phase::RuntimeFirstSetup) => {
            format!("Setting up {runtime_name} for its first start, about a minute and a half")
        }
        None => "Starting".into(),
    }
}

/// `codex-mission.ts`: when a runtime still has to set itself up on first start, Looking / StartingRuntime
/// are shown to the person as `RuntimeFirstSetup` while timing still records the real phase.
pub fn shown_start_phase(phase: Phase, sets_itself_up: bool) -> Phase {
    if sets_itself_up && matches!(phase, Phase::Looking | Phase::StartingRuntime) {
        Phase::RuntimeFirstSetup
    } else {
        phase
    }
}

#[derive(Clone, Debug, Default)]
pub struct StartTiming {
    /// When the person's send reached the host (milliseconds).
    pub sent_at: i64,
    /// When each phase began; a phase that did not run is absent (a read-only run reads no folder).
    pub phase_at: Vec<(Phase, i64)>,
    /// When the runtime first said it had begun; set once.
    pub first_event_at: Option<i64>,
}

impl StartTiming {
    fn at(&self, phase: Phase) -> Option<i64> {
        self.phase_at.iter().find(|(p, _)| *p == phase).map(|(_, at)| *at)
    }
}

/// `toFixed(1)` of seconds, never below zero.
fn seconds(ms: i64) -> String {
    format!("{} s", crate::benchmark::to_fixed(ms.max(0) as f64 / 1000.0, 1))
}

/// The sentence, or None before the runtime has said anything (then there is nothing to date).
pub fn sentence(timing: &StartTiming, runtime_name: &str) -> Option<String> {
    let first = timing.first_event_at?;
    let marks: Vec<(Phase, i64)> = ORDER.iter().filter_map(|p| timing.at(*p).map(|at| (*p, at))).collect();
    let mut parts = Vec::new();
    for (index, (phase, from)) in marks.iter().enumerate() {
        let to = marks.get(index + 1).map_or(first, |(_, at)| *at);
        let took = seconds(to - from);
        match phase {
            Phase::Looking => parts.push(format!("looked for {runtime_name} {took}")),
            Phase::Briefing => parts.push(format!("briefed {took}")),
            Phase::ReadingFolder => parts.push(format!("read the folder {took}")),
            Phase::StartingRuntime | Phase::RuntimeFirstSetup => {}
        }
    }
    let boot = timing.at(Phase::StartingRuntime).map(|spawn| format!("{runtime_name} took {} to say it had started", seconds(first - spawn)));
    let total = format!("Started in {}", seconds(first - timing.sent_at));
    Some(match (parts.is_empty(), boot) {
        (true, None) => format!("{total}."),
        (true, Some(boot)) => format!("{total}: {boot}."),
        (false, None) => format!("{total}: {}.", parts.join(", ")),
        (false, Some(boot)) => format!("{total}: {}; {boot}.", parts.join(", ")),
    })
}

/// The host note for the record: an info-level diagnostic after the run's own events.
pub fn note(run: &str, mission: &str, adapter: &str, next_sequence: u64, at: &str, runtime_name: &str, timing: &StartTiming) -> Option<Value> {
    let message = sentence(timing, runtime_name)?;
    Some(json!({
        "runId": run, "missionId": mission, "occurredAt": at, "sourceAdapter": adapter,
        "id": format!("{run}:host:start-timing:{next_sequence}"), "sequence": next_sequence, "type": "adapter.diagnostic",
        "payload": {"level": "info", "code": "host.start-timing", "message": message, "terminal": false, "evidence": {"redacted": true}}
    }))
}

/// One send's timing, marked from the start path's thread and the writer's.
#[derive(Clone, Default)]
pub struct Clock(Arc<Mutex<StartTiming>>, Arc<Mutex<LiveStart>>);

/// The owner keeps the pre-ledger phase by the exact send id, then also by
/// the admitted mission. Neither a prompt nor a durable record is needed.
#[derive(Default)]
struct LiveStart {
    runtime: String,
    phase: Option<Phase>,
    cloud_phase: Option<crate::cloud_turns::CloudStartPhase>,
    setup: bool,
    began: bool,
}
impl LiveStart {
    fn label(&self) -> Option<String> {
        if self.began || self.runtime.is_empty() { return None; }
        let name = crate::inspector::runtime_display_name(&self.runtime);
        if let Some(phase) = self.cloud_phase {
            return Some(phase.label(name));
        }
        let phase = shown_start_phase(self.phase?, self.setup);
        (name != self.runtime).then(|| start_phase_label(Some(phase), name))
    }
}
type LiveClock = Weak<Mutex<LiveStart>>;
static LIVE: std::sync::LazyLock<Mutex<BTreeMap<String, LiveClock>>> =
    std::sync::LazyLock::new(Default::default);

/// Read just the current start's phase, never the ledger or a whole read bundle.
pub fn live_label(id: &str) -> Option<String> {
    let held = crate::invariants::lock(&LIVE).get(id)?.upgrade()?;
    let label = crate::invariants::lock(&held).label();
    label
}

pub fn live_labels() -> BTreeMap<String, String> {
    let clocks = {
        let mut live = crate::invariants::lock(&LIVE);
        live.retain(|_, clock| clock.strong_count() > 0);
        live.clone()
    };
    clocks.into_iter().filter_map(|(id, clock)| {
        let held = clock.upgrade()?;
        let label = crate::invariants::lock(&held).label()?;
        Some((id, label))
    }).collect()
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl Clock {
    /// A send that reached the host now.
    pub fn sent() -> Self {
        Clock(Arc::new(Mutex::new(StartTiming { sent_at: now_ms(), ..Default::default() })), Arc::default())
    }

    /// Track a host's actual start using the unique id supplied by the window.
    pub fn track(&self, send: Option<&str>, runtime: &str) {
        crate::invariants::lock(&self.1).runtime = runtime.to_owned();
        if let Some(send) = send { self.admitted(send); }
    }

    /// Keep the same start accessible when it gets a mission name.
    pub fn admitted(&self, id: &str) {
        if !crate::ledger::safe_id(id) { return; }
        let mut live = crate::invariants::lock(&LIVE);
        live.retain(|_, clock| clock.strong_count() > 0);
        live.insert(id.to_owned(), Arc::downgrade(&self.1));
    }

    /// The display of the next phase may precede the start of its work
    /// (folder/runtime work moves onto the turn's worker after admission).
    pub(crate) fn show(&self, phase: Phase) {
        let changed = {
            let mut live = crate::invariants::lock(&self.1);
            let was_cloud = live.cloud_phase.take().is_some();
            let changed = live.phase != Some(phase) || was_cloud;
            live.phase = Some(phase);
            changed
        };
        if changed { crate::engine_api::changed(); }
    }

    /// shared/start-phase.ts:27–34. The same live start registry carries
    /// cloud preparation, before its ledger exists, then its admitted id.
    pub fn show_cloud(&self, phase: crate::cloud_turns::CloudStartPhase) {
        let changed = {
            let mut live = crate::invariants::lock(&self.1);
            let changed = live.cloud_phase != Some(phase);
            live.cloud_phase = Some(phase);
            changed
        };
        if changed { crate::engine_api::changed(); }
    }

    pub(crate) fn first_setup(&self, setup: bool) {
        crate::invariants::lock(&self.1).setup = setup;
    }

    /// A phase begins now.
    pub fn mark(&self, phase: Phase) {
        if let Ok(mut t) = self.0.lock()
            && t.at(phase).is_none()
        {
            t.phase_at.push((phase, now_ms()));
        }
        self.show(phase);
    }
    /// The runtime said it had begun, now; only the first time counts.
    pub fn began(&self) {
        if let Ok(mut t) = self.0.lock()
            && t.first_event_at.is_none()
        {
            t.first_event_at = Some(now_ms());
        }
        let changed = {
            let mut live = crate::invariants::lock(&self.1);
            let changed = !live.began;
            live.began = true;
            changed
        };
        if changed { crate::engine_api::changed(); }
    }
    pub fn timing(&self) -> StartTiming {
        self.0.lock().map(|t| t.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "start_timing_tests.rs"]
mod tests;
