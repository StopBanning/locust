use super::*;

const FILE_LIMIT_NOTE: &str = "This folder has more than 20,000 files, too many to keep a copy of before each turn.";
const BYTE_LIMIT_NOTE: &str = "This folder holds more than 300 MB of files, too much to keep a copy of before each turn.";

fn fixture(t: &Temp) -> hooks::Guard {
    fs::write(t.0.join("work/commands-reply.json"), json!({"text": "Finished the synthetic turn.", "status": "completed"}).to_string()).unwrap();
    hooks::install(t.store(), codex_commands_hook(t))
}

fn writing_job(t: &Temp) -> Send {
    let mut request = job(t, None, "Tidy the folder.");
    request.teammate.runs_in = "approve-each".into();
    request
}

// case: leads with the phase, swept, in the place of the word "starting"
#[test]
fn a_first_send_says_reading_the_folder_before_a_blocked_checkpoint_and_runtime() {
    // The window reads the ledger in another process when it uses the headless engine.
    if let (Ok(dir), Ok(id)) = (std::env::var("LOCUST_CHECKPOINT_READER_DIR"), std::env::var("LOCUST_CHECKPOINT_READER_ID")) {
        let line = ledger::Session::new(PathBuf::from(dir), id).poll().unwrap().live.unwrap().label;
        assert_eq!(line, "Reading the folder");
        return;
    }
    let t = Temp::new();
    let _guard = fixture(&t);
    let (ready, entered) = std::sync::mpsc::channel();
    let (release, go) = std::sync::mpsc::channel::<()>();
    *crate::invariants::lock(&hooks::ON_BEFORE_CHECKPOINT) = Some(Box::new(move || {
        if ready.send(()).is_ok() {
            let _ = go.recv();
        }
    }));
    let started = send(writing_job(&t)).unwrap();
    entered.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
    let path = path_of(&t, &started.conversation_id);
    let before = kinds(&path);
    let mut session = session(t.electron().join("mission-ledger"), started.conversation_id.clone());
    let line = session.poll().unwrap().live.unwrap().label;
    let exact = concat!(module_path!(), "::a_first_send_says_reading_the_folder_before_a_blocked_checkpoint_and_runtime");
    let reader = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", exact.split_once("::").unwrap().1])
        .env("LOCUST_CHECKPOINT_READER_DIR", t.store().ledger_dir().unwrap())
        .env("LOCUST_CHECKPOINT_READER_ID", &started.conversation_id)
        .output().unwrap();
    drop(release);
    assert!(before.is_empty(), "the runtime has not emitted anything: {before:?}");
    assert_eq!(line, "Reading the folder");
    let stdout = String::from_utf8_lossy(&reader.stdout);
    assert!(reader.status.success() && stdout.contains("1 passed"), "{stdout}");
    assert!(ended(&t, &started.conversation_id).iter().any(|k| k == "run.started"));
    assert!(!path.with_extension("reading-folder").exists());
}

fn assert_run_without_checkpoint(t: &Temp, expected: &str) {
    let started = send(writing_job(t)).unwrap();
    wait("the turn and its checkpoint receipt to finish", || TURN_THREADS.load(Ordering::SeqCst) == 0);
    let journal = records(&path_of(t, &started.conversation_id));
    let runtime = journal.iter().position(|e| e["event"]["type"] == "run.started").unwrap_or_else(|| panic!("{journal:?}"));
    let dir = t.store().root().join("checkpoints");
    assert!(!fs::read_dir(dir).unwrap().flatten().any(|e| e.path().join("blobs").exists()),
        "an over-cap folder must not start copying blobs");
    assert!(!crate::checkpoints::turn_recorded(&t.store(), &t.0.join("work"), &started.conversation_id));
    let note = journal.iter().position(|e| e["event"]["payload"]["message"] == expected)
        .unwrap_or_else(|| panic!("missing checkpoint refusal: {expected}; {journal:?}"));
    assert!(note < runtime, "the host reports the cap before the fake runtime starts");
    let mut session = session(t.electron().join("mission-ledger"), started.conversation_id);
    let snapshot = session.poll().unwrap();
    assert!(snapshot.items.iter().any(|item| matches!(item, Item::Note { text, .. } if text == expected)),
        "the refusal must be in the conversation, not just in the ledger: {:?}", snapshot.items);
}

// Electron checks the 20,000-file refusal in a-folder-too-big-to-keep-is-not-relisted-every-turn.test.ts:14–36.
// Here the fake runtime also proves the refusal doesn't cancel the launch.
#[test]
fn a_first_send_above_the_file_cap_starts_and_says_why_it_cannot_keep_a_copy() {
    let t = Temp::new();
    let _guard = fixture(&t);
    for n in 0..20_001 {
        fs::write(t.0.join("work").join(format!("file-{n}.txt")), []).unwrap();
    }
    assert_run_without_checkpoint(&t, FILE_LIMIT_NOTE);
}

// Electron checkpoints.ts:197–220 checks the 300 MB total before hashing.
#[test]
fn a_first_send_above_the_byte_cap_starts_without_copying_any_blobs_and_says_why() {
    let t = Temp::new();
    let _guard = fixture(&t);
    for n in 0..31 {
        fs::File::create(t.0.join("work").join(format!("file-{n}.bin"))).unwrap().set_len(10 * 1024 * 1024).unwrap();
    }
    assert_run_without_checkpoint(&t, BYTE_LIMIT_NOTE);
}

// Electron codex-mission.ts:3137–3147: a read-only send neither observes nor keeps the folder.
#[test]
fn an_ask_first_send_leaves_no_checkout_copy() {
    let t = Temp::new();
    let _guard = fixture(&t);
    fs::write(t.0.join("work/notes.txt"), "notes only the person owns").unwrap();
    let started = send(job(&t, None, "Read this.")).unwrap();
    wait("the read-only turn to finish", || TURN_THREADS.load(Ordering::SeqCst) == 0);
    let path = path_of(&t, &started.conversation_id);
    assert!(kinds(&path).iter().any(|k| k == "run.started"));
    assert!(!t.store().root().join("checkpoints").exists(), "Ask must not keep the folder");
}
