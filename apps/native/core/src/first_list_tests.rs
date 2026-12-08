//! The staged first list (round 34, Colin's asks 19 and 30): on a big history the window's first list is the newest
//! few conversations, read before the rest, and the whole list that follows is the list as it was before staging.
//! Counted in ledgers read (`read_history_tracked`'s ids), never in time.
use super::*;
use crate::ledger::torn_ledger_tests::Folder;
use serde_json::json;

/// The round's "one screen's worth, about 30".
const FIRST: usize = 30;
/// Each folder of the seed keeps this many conversations.
const EACH: usize = 60;

/// The `g`-th conversation of the seed, oldest first, across both folders: the even ones are Electron's (`a_`), the
/// odd ones native's (`b_`), so the newest few are in both folders.
fn id_of(g: usize) -> String {
    if g % 2 == 0 { format!("a_{:02}", g / 2) } else { format!("b_{:02}", g / 2) }
}

fn at(g: usize) -> String {
    format!("2026-09-08T{:02}:{:02}:00.000Z", g / 60, g % 60)
}

/// How many events the `g`-th conversation keeps: one to three, so a count taken from the wrong file shows.
fn events_of(g: usize) -> usize {
    g % 3 + 1
}

fn record(g: usize) -> String {
    let id = id_of(g);
    let header = json!({ "schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": at(g),
        "metadata": { "missionId": id, "runId": format!("run_{id}"), "prompt": format!("Question {g}"), "runtime": "codex",
            "model": "gpt-6-astra", "requestedRouteId": "codex:account-default", "resolvedRouteId": "codex:gpt-6-astra",
            "cliVersion": null, "workspaceId": "ws_test", "sandbox": "read-only", "executionPolicyVersion": 1,
            "createdAt": at(g) } });
    let mut text = format!("{header}\n");
    for seq in 1..=events_of(g) {
        let kind = if seq == events_of(g) { "run.completed" } else { "run.started" };
        let event = json!({ "schemaVersion": 27, "recordType": "mission.event", "ledgerSequence": 1 + seq, "occurredAt": at(g),
            "event": { "id": format!("e{seq}"), "runId": format!("run_{id}"), "missionId": id, "sequence": seq,
                "occurredAt": at(g), "sourceAdapter": "codex", "type": kind, "payload": {} } });
        text.push_str(&format!("{event}\n"));
    }
    text
}

/// `EACH` conversations in each of `a` and `b`, each file newer than the one before it (history picks by file time).
fn seed(a: &Path, b: &Path) {
    for g in 0..2 * EACH {
        let path = if g % 2 == 0 { a } else { b }.join(format!("{}.jsonl", id_of(g)));
        fs::write(&path, record(g)).unwrap();
        let time = UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + 60 * g as u64);
        fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
    }
}

fn seeded() -> (Folder, Folder) {
    let (a, b) = (Folder::new(), Folder::new());
    seed(&a.0, &b.0);
    (a, b)
}

/// The seed's newest `count` ids, newest first.
fn newest(count: usize) -> Vec<String> {
    (0..2 * EACH).rev().take(count).map(id_of).collect()
}

fn ids(rows: &[HistoryRow]) -> Vec<String> {
    rows.iter().map(|r| r.summary.mission_id.clone()).collect()
}

#[test]
fn the_window_lists_one_screens_worth_first() {
    assert_eq!(crate::native::FIRST_LISTED_MISSIONS, FIRST);
}

#[test]
fn the_first_list_reads_at_most_n_ledgers_before_it_lands() {
    let (a, b) = seeded();
    let cache = HistoryCache::new();
    let (lists, read) = cache.read_first_tracked(&[&a.0, &b.0], FIRST);
    assert!(read.len() <= FIRST, "the first list read {} ledgers before it landed, past {FIRST}", read.len());
    let mut first: Vec<HistoryRow> = lists.into_iter().flat_map(|list| list.expect("both folders are listed")).collect();
    first.sort_by(|x, y| y.summary.updated.cmp(&x.summary.updated));
    assert_eq!(ids(&first), newest(FIRST), "the newest of both folders together land first");
}

#[test]
fn once_the_rest_lands_the_whole_list_is_todays_with_no_ledger_read_twice() {
    let (a, b) = seeded();
    let cache = HistoryCache::new();
    let (_, first) = cache.read_first_tracked(&[&a.0, &b.0], FIRST);
    let mut read = first.clone();
    for (folder, parity) in [(&a, 0), (&b, 1)] {
        let (rows, rest) = cache.read_history_tracked(&folder.0, crate::native::MAX_LISTED_MISSIONS).unwrap();
        read.extend(rest);
        // Today's list: the strict reader over the same folder, newest updated first as the window orders it.
        let mut today = ledger::try_list_recent(&folder.0, crate::native::MAX_LISTED_MISSIONS).unwrap();
        today.sort_by(|x, y| y.updated.cmp(&x.updated).then_with(|| x.mission_id.cmp(&y.mission_id)));
        assert_eq!(rows.iter().map(|r| r.summary.clone()).collect::<Vec<_>>(), today, "the same rows in the same order");
        let order: Vec<usize> = (0..2 * EACH).rev().filter(|g| g % 2 == parity).collect();
        assert_eq!(ids(&rows), order.iter().map(|g| id_of(*g)).collect::<Vec<_>>());
        assert_eq!(rows.iter().map(|r| r.event_count).collect::<Vec<_>>(), order.iter().map(|g| events_of(*g)).collect::<Vec<_>>(),
            "the same counts");
    }
    let once: HashSet<&String> = read.iter().collect();
    assert_eq!((read.len(), once.len()), (2 * EACH, 2 * EACH), "every ledger is read once: {} first, then the rest", first.len());
}

#[test]
fn a_first_listed_row_is_the_row_the_whole_list_gives_it() {
    let (a, b) = seeded();
    let (lists, _) = HistoryCache::new().read_first_tracked(&[&a.0, &b.0], FIRST);
    let whole: Vec<HistoryRow> = [&a, &b].iter()
        .flat_map(|folder| HistoryCache::new().read_history_tracked(&folder.0, crate::native::MAX_LISTED_MISSIONS).unwrap().0)
        .collect();
    for row in lists.into_iter().flat_map(|list| list.unwrap()) {
        let same = whole.iter().find(|w| w.summary.mission_id == row.summary.mission_id).expect("listed in the whole list");
        assert_eq!(&row, same);
    }
}

/// Through the window's own reader: Electron's folder and native's together, the newest few first, saying no total
/// (a first list of 30 is not "the newest 30 of 120"); then the whole list as today's.
#[test]
fn the_windows_first_list_is_the_newest_few_of_both_folders_and_the_whole_list_follows() {
    let root = Folder::new();
    let store = crate::store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    let (electron, native) = (store.electron().join("mission-ledger"), store.ledger_dir().unwrap());
    fs::create_dir_all(&electron).unwrap();
    fs::create_dir_all(&native).unwrap();
    seed(&electron, &native);
    let _engine = crate::native::hooks::install(store, None);

    let first = crate::native::list_first(true).expect("both folders are listed");
    let first_ids: Vec<String> = first.summaries.iter().map(|m| m.mission_id.clone()).collect();
    assert_eq!(first_ids, newest(FIRST));
    let marked: HashSet<String> = newest(FIRST).into_iter().filter(|id| id.starts_with("b_")).collect();
    assert_eq!(first.native, marked, "native rows are marked in the first list too");
    assert_eq!(first.total, None, "the first list is not the whole history's count");
    assert_eq!(first.damage, crate::native::ListDamage::default());

    let whole = crate::native::list_recent(crate::native::MAX_LISTED_MISSIONS, true).expect("both folders are listed");
    let whole_ids: Vec<String> = whole.summaries.iter().map(|m| m.mission_id.clone()).collect();
    assert_eq!(whole_ids, newest(2 * EACH));
    assert_eq!(whole.native.len(), EACH);
    assert_eq!(whole.total, None);
}
