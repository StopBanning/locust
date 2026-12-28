//! The staged first list (round 34, Colin's asks 19 and 30), through the window's own list read (`refresh_recent`):
//! on a big history the newest screenful lands first, then the whole list, which is the list as it was before.
use super::*;
use std::sync::mpsc;

/// The round's "one screen's worth, about 30".
const FIRST: usize = 30;
/// A history bigger than one screen.
const KEPT: usize = 100;

struct Seeded {
    root: PathBuf,
    _engine: native::hooks::Guard,
    state: State,
    landed: mpsc::Receiver<()>,
}

impl Drop for Seeded {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}

fn id_of(at: usize) -> String { format!("m_{at:03}") }

/// `KEPT` conversations in Electron's folder, `m_000` the oldest, each file and each time newer than the one before.
fn seeded() -> Seeded {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("locust-first-list-{}-{}", std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)));
    let dir = root.join("electron/mission-ledger");
    std::fs::create_dir_all(&dir).unwrap();
    for at in 0..KEPT {
        let id = id_of(at);
        let when = format!("2026-12-06T{:02}:{:02}:00.000Z", at / 60, at % 60);
        let header = serde_json::json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
            "missionId":id,"prompt":format!("Question {at}"),"runtime":"claude","model":"claude","createdAt":when,"sandbox":"read-only"
        }});
        let done = serde_json::json!({"schemaVersion":27,"recordType":"mission.event",
            "event":{"sequence":1,"type":"run.completed","occurredAt":when,"payload":{}}});
        let path = dir.join(format!("{id}.jsonl"));
        std::fs::write(&path, format!("{header}\n{done}\n")).unwrap();
        let time = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + 60 * at as u64);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
    }
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let engine = native::hooks::install(store.clone(), None);
    let mut state = State::default();
    state.data = Some(store);
    let (send, landed) = mpsc::channel();
    state.recents.list.set_waker(Arc::new(move || { let _ = send.send(()); }));
    Seeded { root, _engine: engine, state, landed }
}

/// The next list to land, handed through the window's own staging, as `land_recent` hands it.
fn next_list(f: &mut Seeded) -> RecentBatch {
    loop {
        if let Some(answer) = f.state.recents.take() {
            return stage(&mut f.state, answer.expect("the folder is read"));
        }
        f.landed.recv_timeout(Duration::from_secs(60)).expect("no list landed");
    }
}

fn ids(batch: &RecentBatch) -> Vec<String> {
    batch.rows.iter().map(|row| row.id.clone()).collect()
}

fn newest(count: usize) -> Vec<String> {
    (0..KEPT).rev().take(count).map(id_of).collect()
}

#[test]
fn the_window_lands_the_newest_screenful_first_then_the_whole_list() {
    let mut f = seeded();
    refresh_recent(&mut f.state);
    let first = next_list(&mut f);
    assert_eq!(ids(&first), newest(FIRST), "the newest screenful lands first");
    assert_eq!(first.total, None, "a first list says nothing of the whole history's count");

    // Read right behind the first, with nothing else asking for it. It may have landed already, so it is not asked
    // whether it is still being read.
    let whole = next_list(&mut f);
    assert_eq!(ids(&whole), newest(KEPT), "the whole list, in today's order");
    assert_eq!(whole.total, None);
    assert!(!f.state.recents.is_pending(), "nothing more is read after the whole list");
}

#[test]
fn only_the_windows_first_list_is_staged() {
    let mut f = seeded();
    refresh_recent(&mut f.state);
    let _first = next_list(&mut f);
    let _whole = next_list(&mut f);
    // A turn that finishes reads the list again: the whole list, at once.
    refresh_recent(&mut f.state);
    let again = next_list(&mut f);
    assert_eq!(ids(&again), newest(KEPT));
    assert!(!f.state.recents.is_pending());
}

#[test]
fn the_first_list_warms_nothing_and_the_whole_list_warms_its_newest() {
    let mut f = seeded();
    refresh_recent(&mut f.state);
    let _first = next_list(&mut f);
    assert!(f.state.recents.warmer.staged.is_none() && !f.state.recents.warmer.job.is_pending(),
        "the first list's rows are not warmed: the whole list is right behind them");
    let _whole = next_list(&mut f);
    assert!(f.state.recents.warmer.staged.is_some(), "the whole list warms its newest, as before");
}
