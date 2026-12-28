//! Keep the first history page's recent conversations ready to draw, as Electron's
//! readMissionHistory sends the newest missions whole. The list shows as soon as it is read;
//! its warmed readers follow off the window thread and are parked when they answer. A press
//! that comes first opens its conversation the ordinary way.
use super::*;
use std::collections::HashSet;
use std::path::PathBuf;

pub(super) const COUNT: usize = 20;
const BYTES: u64 = 4 * 1024 * 1024;

#[cfg(test)]
type ListAnswer = Result<RecentBatch, String>;
// The history and its owner profile can answer independently. A refused profile
// is not an authoritative empty owner map. Keep that fact with this receipt.
type ReadAnswer = Result<(RecentBatch, bool), String>;
/// The whole list's read, asked once the first list has landed.
type WholeList = Box<dyn FnOnce(&Latest<ReadAnswer>) + Send>;

/// The list job, and the warming that follows each list it lands.
#[derive(Default)]
pub(super) struct RecentReads {
    list: Latest<ReadAnswer>,
    warmer: Warming,
    /// The window's first list has been asked: every list after it is the whole list.
    first_asked: bool,
    /// While the first list is being read: the whole list's read, asked the moment the first one lands.
    whole: std::sync::Mutex<Option<WholeList>>,
    /// The list just taken was the first one: shown, and not warmed (the whole list warms its newest).
    took_first: std::sync::atomic::AtomicBool,
}

impl RecentReads {
    /// One list read, as asked: what tests hand the window (the window itself asks through `request_staged`).
    #[cfg(test)]
    pub(super) fn request<K: Send + 'static>(&self, input: K, work: impl FnOnce(K) -> ListAnswer + Send + 'static) {
        self.forget_whole();
        self.list.request(input, move |input| work(input).map(|batch| (batch, true)));
    }

    /// The window's list read (round 34, Colin's asks 19 and 30). The first one asked is staged: `work(input, true)`
    /// reads the newest screenful (`native::list_first`) and lands it, and the whole list, `work(input, false)`, is
    /// asked right behind it. Every list after that is the whole list at once.
    pub(super) fn request_staged<K: Clone + Send + 'static>(&mut self, input: K, work: fn(K, bool) -> ReadAnswer) {
        let first = !std::mem::replace(&mut self.first_asked, true);
        let whole = first.then(|| {
            let input = input.clone();
            Box::new(move |list: &Latest<ReadAnswer>| list.request(input, move |input| work(input, false))) as WholeList
        });
        *self.whole.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = whole;
        self.list.request(input, move |input| work(input, first));
    }

    #[cfg(test)]
    pub(super) fn take(&self) -> Option<ListAnswer> {
        self.take_answer().map(|answer| answer.map(|(batch, _)| batch))
    }

    pub(super) fn take_answer(&self) -> Option<ReadAnswer> {
        let answer = self.list.take()?;
        // Only the newest request's answer lands, so a whole list still waiting here belongs to this first one.
        if let Some(whole) = self.whole.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take() {
            self.took_first.store(true, std::sync::atomic::Ordering::Relaxed);
            whole(&self.list);
        }
        Some(answer)
    }

    fn forget_whole(&self) {
        *self.whole.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    pub(super) fn is_pending(&self) -> bool {
        self.list.is_pending()
    }

    pub(super) fn set_waker(&self, waker: Waker) {
        self.list.set_waker(waker.clone());
        self.warmer.job.set_waker(waker);
    }

    pub(super) fn cancel(&mut self) {
        self.forget_whole();
        self.list.cancel();
        self.warmer.cancel();
    }

    pub(super) fn forgot_pane(&mut self, id: &str) {
        self.warmer.warmed.remove(id);
    }
}

#[derive(Default)]
struct Warming {
    job: Latest<Answer>,
    /// The warm read has answered; its stamps are now being rechecked on
    /// the same worker slot, before we can adopt a pane.
    validating: bool,
    #[cfg(test)]
    validate_once: Option<Box<dyn FnMut(&FileStamp) -> bool + Send>>,
    staged: Option<(Listed, Option<String>)>,
    waiting_for_team: bool,
    known: HashMap<String, (String, u64)>,
    warmed: HashSet<String>,
}

/// The newest rows of a landed list, with what `keep` needs to check each warmed pane
/// against: the list itself has already gone to the window.
struct Listed {
    rows: Vec<ConversationRow>,
    summaries: HashMap<String, ledger::Summary>,
    mission_owners: HashMap<String, String>,
}

impl Listed {
    fn of(batch: &RecentBatch) -> Self {
        let rows: Vec<ConversationRow> = batch.rows.iter().take(COUNT).cloned().collect();
        let summaries = rows.iter()
            .filter_map(|row| Some((row.id.clone(), batch.summaries.get(&row.id)?.clone())))
            .collect();
        let mission_owners = rows.iter()
            .filter_map(|row| Some((row.id.clone(), batch.mission_owners.get(&row.id)?.clone())))
            .collect();
        Self { rows, summaries, mission_owners }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    path: PathBuf,
    len: u64,
    modified: SystemTime,
}

impl FileStamp {
    fn read(path: PathBuf) -> Option<Self> {
        let metadata = std::fs::metadata(&path).ok()?;
        if !metadata.is_file() { return None; }
        Some(Self { path, len: metadata.len(), modified: metadata.modified().ok()? })
    }

    fn holds(&self) -> bool {
        Self::read(self.path.clone()).as_ref() == Some(self)
    }
}

struct Candidate {
    row: ConversationRow,
    header: Teammate,
    kept: bool,
    known: Option<u64>,
}

#[derive(Default)]
struct Answer {
    entries: Vec<Warm>,
    sizes: HashMap<String, (String, u64)>,
}

struct Warm {
    pane: LedgerPane,
    stamps: Vec<FileStamp>,
}

impl Warm {
    fn id(&self) -> &str {
        self.pane.conversation.conversation_id.as_deref().expect("a warm reader has an anchor")
    }
}

fn read(candidate: Candidate, dir: PathBuf) -> Option<Warm> {
    let Candidate { row, header, .. } = candidate;
    let anchor = FileStamp::read(native::find_ledger(&row.id)?)?;
    let mut worker = native::session_for(dir.clone(), row.id.clone(), header.folder.as_deref());
    worker = bench_replay(worker, &row.id).with_history_projection();
    let snapshot = worker.poll().ok()?;
    if snapshot.items.is_empty() || !anchor.holds() {
        return None;
    }
    let mut stamps = vec![anchor];
    // Every file in the retained chain counts. Each file is counted once, including a
    // reader whose anchor is already the tip. No second transcript read is needed.
    for id in snapshot.turn_edits.keys().filter(|id| **id != row.id) {
        stamps.push(FileStamp::read(native::find_ledger(id)?)?);
    }
    let cold_tip = (!snapshot.tip.is_empty())
        .then(|| (snapshot.tip.clone(), native::turn_started_cold(&snapshot.tip)));
    let pane = LedgerPane {
        header,
        conversation: Conversation { conversation_id: Some(row.id), turns: vec![("You".into(), row.title)] },
        items: snapshot.items.clone(),
        dir,
        worker: Some(worker),
        snapshot,
        cold_tip,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    };
    Some(Warm { pane, stamps })
}

/// Electron's history budget takes a prefix, always including the first readable record.
/// Native budgets the UTF-8 ledger bytes its Session retains, rather than Electron's IPC projection.
fn read_prefix(
    candidates: Vec<Candidate>,
    dir: PathBuf,
    budget: u64,
    available: usize,
    mut read: impl FnMut(Candidate, PathBuf) -> Option<Warm>,
) -> Answer {
    let mut used = 0_u64;
    let mut count = 0;
    let mut answer = Answer::default();
    for candidate in candidates {
        if answer.entries.len() >= available || (count > 0 && used >= budget) {
            break;
        }
        if let Some(size) = candidate.known {
            if count > 0 && used.saturating_add(size) > budget {
                break;
            }
            used = used.saturating_add(size);
            count += 1;
            continue;
        }
        if candidate.kept { continue; }
        let updated = candidate.row.updated.clone();
        let Some(entry) = read(candidate, dir.clone()) else { continue };
        let size = entry.stamps.iter().fold(0_u64, |total, stamp| total.saturating_add(stamp.len));
        answer.sizes.insert(entry.id().to_owned(), (updated, size));
        if count > 0 && used.saturating_add(size) > budget {
            break;
        }
        used = used.saturating_add(size);
        count += 1;
        answer.entries.push(entry);
    }
    answer
}

impl Warming {
    fn cancel(&mut self) {
        self.job.cancel();
        self.validating = false;
        self.staged = None;
        self.waiting_for_team = false;
    }
}

fn candidates(s: &State, batch: &Listed) -> Vec<Candidate> {
    batch.rows.iter().filter_map(|row| {
        let summary = batch.summaries.get(&row.id)?;
        let owner = batch.mission_owners.get(&row.id).map(String::as_str);
        let kept = already_has_pane(s, &row.id);
        let known = s.recents.warmer.known.get(&row.id)
            .filter(|(updated, _)| *updated == row.updated)
            .map(|(_, size)| *size);
        Some(Candidate { row: row.clone(), header: recent_header(s, summary, owner), kept, known })
    }).collect()
}

fn already_has_pane(s: &State, id: &str) -> bool {
    s.ledger.iter().chain(&s.parked_ledgers)
        .any(|pane| pane.conversation.conversation_id.as_deref() == Some(id))
}

/// Hand the list straight back to be shown, and start warming its newest records.
pub(super) fn stage(s: &mut State, batch: RecentBatch) -> RecentBatch {
    // The first list's rows are shown and not warmed: the whole list is read right behind them and warms its newest.
    if s.recents.took_first.swap(false, std::sync::atomic::Ordering::Relaxed) {
        return batch;
    }
    stage_with(s, batch, read)
}

fn stage_with(
    s: &mut State,
    batch: RecentBatch,
    load: impl FnMut(Candidate, PathBuf) -> Option<Warm> + Send + 'static,
) -> RecentBatch {
    if !batch.local { return batch; }
    let Some(dir) = ledger_dir() else { return batch };
    s.recents.warmer.known.retain(|id, _| batch.summaries.contains_key(id));
    start(s, Listed::of(&batch), dir, load);
    batch
}

fn start(
    s: &mut State,
    listed: Listed,
    dir: PathBuf,
    load: impl FnMut(Candidate, PathBuf) -> Option<Warm> + Send + 'static,
) {
    let eligible: HashSet<_> = listed.rows.iter().map(|row| row.id.clone()).collect();
    s.parked_ledgers.retain(|pane| pane.conversation.conversation_id.as_ref().is_none_or(|id|
        !s.recents.warmer.warmed.contains(id) || eligible.contains(id)));
    s.recents.warmer.warmed.retain(|id| eligible.contains(id));
    let candidates = candidates(s, &listed);
    let free = PARKED_LEDGERS.saturating_sub(s.parked_ledgers.len());
    if free == 0 || candidates.iter().all(|candidate| candidate.kept || candidate.known.is_some()) {
        s.recents.warmer.cancel();
        return;
    }
    // History and the team are read independently on launch. Where the known
    // owner has not arrived, wait for the same folder that open_recent will use.
    let wait_for_team = s.team.is_pending() && candidates.iter().any(|candidate| {
        candidate.header.id == LEDGER_TARGET && listed.mission_owners.contains_key(&candidate.row.id)
    });
    s.recents.warmer.staged = Some((listed, s.home.folder_path.clone()));
    s.recents.warmer.validating = false;
    if wait_for_team {
        s.recents.warmer.job.cancel();
        s.recents.warmer.waiting_for_team = true;
        return;
    }
    s.recents.warmer.waiting_for_team = false;
    s.recents.warmer.job.request((candidates, dir), move |(candidates, dir)| {
        read_prefix(candidates, dir, BYTES, free, load)
    });
}

fn keep(s: &mut State, batch: &Listed, entry: Warm) {
    let id = entry.id();
    if already_has_pane(s, id) || s.parked_ledgers.len() >= PARKED_LEDGERS {
        return;
    }
    let Some(summary) = batch.summaries.get(id) else { return };
    let owner = batch.mission_owners.get(id).map(String::as_str);
    // A move or deletion while the worker was reading is not an old pane to reopen.
    if recent_header(s, summary, owner).folder != entry.pane.header.folder {
        return;
    }
    s.recents.warmer.warmed.insert(id.to_owned());
    s.parked_ledgers.insert(0, entry.pane);
}

/// Park what the warm job read, once it answers. True when an answer was taken.
pub(super) fn take(s: &mut State) -> bool {
    if s.recents.warmer.waiting_for_team {
        if s.team.is_pending() { return false; }
        s.recents.warmer.waiting_for_team = false;
        let Some((listed, folder)) = s.recents.warmer.staged.take() else { return false };
        if folder == s.home.folder_path && let Some(dir) = ledger_dir() {
            start(s, listed, dir, read);
        }
        return false;
    }
    if s.recents.warmer.staged.is_none() { return false; }
    let Some(warmed) = s.recents.warmer.job.take().or_else(|| {
        // A worker can send between take() and is_pending(). Take again once settled;
        // a settled worker without an answer has nothing to park.
        (!s.recents.warmer.job.is_pending())
            .then(|| s.recents.warmer.job.take().unwrap_or_default())
    }) else { return false };
    let Some((listed, folder)) = s.recents.warmer.staged.take() else { return false };
    if folder != s.home.folder_path {
        s.recents.warmer.validating = false;
        return false;
    }
    // Validation belongs at receipt adoption, not in the earlier history
    // read. A folder can be deleted while that answer is waiting to land.
    // Do the stamp-only check on the same Latest slot: no parallel reader
    // or second history projection, and a newer listing cancels either phase.
    // Electron mission-history.ts:897–916,930–943 does its history I/O
    // away from the renderer. This recheck is Native's cache admission.
    if !s.recents.warmer.validating && !warmed.entries.is_empty() {
        s.recents.warmer.validating = true;
        s.recents.warmer.staged = Some((listed, folder));
        #[cfg(test)]
        let mut validate = s.recents.warmer.validate_once.take();
        s.recents.warmer.job.request(warmed, move |mut warmed| {
            warmed.entries.retain(|entry| {
                #[cfg(test)]
                if let Some(validate) = validate.as_mut() {
                    return entry.stamps.iter().all(validate);
                }
                entry.stamps.iter().all(FileStamp::holds)
            });
            warmed
        });
        return false;
    }
    s.recents.warmer.validating = false;
    s.recents.warmer.known.extend(warmed.sizes);
    for entry in warmed.entries {
        keep(s, &listed, entry);
    }
    true
}

#[cfg(test)]
#[path = "ledger_warming_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "first_list_tests.rs"]
mod first_list_tests;

#[cfg(test)]
#[path = "switch_work_tests.rs"]
mod switch_work_tests;

/// `--bench-switch` (test tooling): the window times opening a conversation from the sidebar. It lives here, by the
/// list it waits for and the warming it lets settle.
#[cfg(any(test, feature = "tooling"))]
#[path = "switch_times.rs"]
pub(super) mod switch_times;
