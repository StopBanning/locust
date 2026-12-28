//! Actual import-window list entry, with a fake OpenCode list and isolated histories.
use super::*;
use std::time::{Duration, Instant, SystemTime};

struct History {
    root: PathBuf,
    store: Store,
    places: SessionPlaces,
}

impl History {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-list-work-{}", crate::invariants::unique_nanos()));
        let electron = root.join("electron");
        fs::create_dir_all(&electron).unwrap();
        let store = Store::new(root.join("native"), electron).unwrap();
        let places = SessionPlaces {
            claude_home: root.join("claude"),
            codex_home: root.join("codex"),
            cursor_home: None,
        };
        let this = Self { root, store, places };
        for native in [true, false] {
            fs::create_dir_all(this.dir(native)).unwrap();
        }
        this
    }

    fn dir(&self, native: bool) -> PathBuf {
        if native { self.store.ledger_dir().unwrap() } else { self.store.electron().join("mission-ledger") }
    }

    // Equal split between stores. Each conversation has a header, eight
    // nontrivial output records and a late session receipt. Newest receipt
    // in each store identifies the two offered sessions.
    fn populate(&self, conversations: usize) -> u64 {
        let mut bytes = 0;
        for n in 0..conversations {
            let native = n % 2 == 0;
            let path = self.dir(native).join(format!("mission_{n}.jsonl"));
            let mut body = json!({"recordType":"mission.metadata","metadata":{"missionId": format!("mission_{n}")}}).to_string() + "\n";
            for i in 0..8 {
                body.push_str(&json!({"recordType":"mission.event","event":{
                    "type":"tool.output", "sequence": i+1,
                    "runtimeThreadId": format!("ses_noise{n}"),
                    "payload":{"text":"A synthetic command produced this output. ".repeat(32)}
                }}).to_string());
                body.push('\n');
            }
            let thread = if n == conversations - 2 { "ses_native".to_owned() }
                else if n == conversations - 1 { "ses_electron".to_owned() }
                else { format!("ses_noise{n}") };
            body.push_str(&json!({"recordType":"mission.event","event":{
                "type":"run.started", "payload":{"runtimeThreadId": thread}
            }}).to_string());
            body.push('\n');
            fs::write(&path, &body).unwrap();
            // Deliberate order: the last two are newest, independent of FS resolution.
            let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + n as u64);
            File::options().write(true).open(path).unwrap().set_modified(modified).unwrap();
            bytes += body.len() as u64;
        }
        bytes
    }

    fn list(&self, ids: &[&str]) -> (Vec<ImportableSession>, usize, u64, Duration) {
        let now = 1_790_000_000_000_i64;
        let rows: Vec<Value> = ids.iter().map(|id| json!({
            "id": id, "title": "A local session",
            "directory": self.root.to_string_lossy(), "updated": now - 1_000
        })).collect();
        struct LocalList(String);
        impl OpenCodeRunner for LocalList {
            fn run_opencode(&self, args: &[&str]) -> Result<Option<String>, String> {
                assert_eq!(args, ["session", "list", "--format", "json"]);
                Ok(Some(self.0.clone()))
            }
        }
        let fake = LocalList(json!(rows).to_string());
        LEDGER_WORK.with(|work| work.set((0, 0)));
        let start = Instant::now();
        let (rows, warnings) = list_all_for_window(&self.store, &self.places, &fake, Some(now));
        let elapsed = start.elapsed();
        let (files, bytes) = LEDGER_WORK.with(|work| work.get());
        assert!(warnings.is_empty(), "{warnings:?}");
        (rows, files, bytes, elapsed)
    }
}
impl Drop for History {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn import_listing_reads_only_the_ledgers_needed_for_offered_ids() {
    // Electron main/index.ts:5395–5404 excludes held sessions only for
    // the list. A late ID in each store still counts as held.
    let history = History::new();
    let total = history.populate(32);
    let (rows, files, bytes, _) = history.list(&["ses_native", "ses_electron"]);
    assert!(rows.is_empty(), "{rows:?}");
    assert!(files <= 2, "opened {files} unrelated ledger files");
    assert!(bytes < total / 4, "read {bytes} bytes out of {total}");
}

#[test]
fn import_listing_finds_late_escaped_ids_and_ignores_malformed_records_in_both_stores() {
    let history = History::new();
    // No JSON parser shortcut may exclude a new candidate just because its
    // spelling occurs in a malformed line or at the wrong level.
    let native = concat!(
        "{\"recordType\":\"mission.event\",\"event\":{\"runtimeThreadId\":\"ses_new\"}} trailing garbage\n",
        "{\"recordType\":\"mission.metadata\",\"event\":{\"runtimeThreadId\":\"ses_new\"}}\n",
        "{\"recordType\":\"mission.event\",\"event\":{\"payload\":{\"text\":\"ses_new\",\"nested\":{\"runtimeThreadId\":\"ses_new\"}}}}\n",
        "{\"recordType\":\"mission.event\",\"event\":{\"runtimeThreadId\":\"ses_native\"}}\n"
    );
    // Equivalent JSON spellings of the field and value, not raw substring matches.
    let electron = concat!(
        "not JSON\n",
        "{\"recordType\":\"mission.event\",\"event\":{\"payload\":{\"runtime\\u0054hreadId\":\"ses_\\u0065lectron\"}}}\n"
    );
    fs::write(history.dir(true).join("native.jsonl"), native).unwrap();
    fs::write(history.dir(false).join("electron.jsonl"), electron).unwrap();
    let (rows, _, _, _) = history.list(&["ses_native", "ses_electron", "ses_new"]);
    assert_eq!(rows.iter().map(|r| r.session_id.as_str()).collect::<Vec<_>>(), ["ses_new"]);
}

#[test]
fn import_listing_without_offered_ids_reads_no_ledger_body() {
    let history = History::new();
    history.populate(10);
    let (rows, files, bytes, _) = history.list(&[]);
    assert!(rows.is_empty());
    assert_eq!((files, bytes), (0, 0));
}

#[test]
#[ignore = "explicit synthetic-history measurement"]
fn measure_import_listing_1000_and_10000_conversations() {
    for conversations in [1_000, 10_000] {
        let history = History::new();
        let total = history.populate(conversations);
        for (name, ids, expected) in [
            ("held", vec!["ses_native", "ses_electron"], 0),
            ("one_new", vec!["ses_native", "ses_electron", "ses_new"], 1),
            ("no_candidates", vec![], 0),
        ] {
            let (rows, files, bytes, elapsed) = history.list(&ids);
            assert_eq!(rows.len(), expected);
            println!("IMPORT_BENCH conversations={conversations} case={name} ledger_bytes={total} files_read={files} bytes_read={bytes} wall_ms={:.3}", elapsed.as_secs_f64() * 1000.0);
        }
    }
}
