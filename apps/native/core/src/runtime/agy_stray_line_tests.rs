//! One line agy prints that is not a JSON record is a warning, and the run reads on (agy-events.ts `accept`:
//! "antigravity.malformed_record", then the next line). It used to end the live run as failed, answer and all.
use super::{Event, Runtime, Turn, antigravity::Antigravity};
use crate::approval::Mode;
use std::{
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

fn fixture() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/..")).join("scripts/fixtures/agy/reads-a-file.jsonl")
}

/// A fake agy that prints `first`, then, a moment later, a real recorded run, and exits 0.
fn run_after(first: &str) -> Vec<Event> {
    let dir = std::env::temp_dir().join(format!(
        ".agy-stray-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let first_file = dir.join("first.txt");
    std::fs::write(&first_file, format!("{first}\n")).unwrap();
    // agy streams its records over seconds; the rest comes a moment after the first line.
    let script = dir.join("agy.py");
    std::fs::write(
        &script,
        "import sys, time\ntry: sys.stdin.read()\nexcept Exception: pass\n\
         sys.stdout.buffer.write(open(sys.argv[1], 'rb').read())\nsys.stdout.flush()\ntime.sleep(1)\n\
         sys.stdout.buffer.write(open(sys.argv[2], 'rb').read())\nsys.stdout.flush()\n",
    )
    .unwrap();
    let mut command = Command::new("python3");
    command.arg(&script).arg(&first_file).arg(fixture()).current_dir(&dir);
    let mut rt = Antigravity::spawn(&mut command).unwrap();
    rt.start(&Turn {
        prompt: "Read the note".into(),
        folder: dir.clone(),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::Ask,
        approvals: None,
        mission_id: "agy_stray".into(),
        run_id: "run_agy_stray".into(),
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut events = Vec::new();
    while Instant::now() < deadline {
        if let Some(e) = rt.next_event().unwrap() {
            let end = matches!(e.kind.as_str(), "run.completed" | "run.failed" | "run.cancelled");
            events.push(e);
            if end {
                break;
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    events
}

#[test]
fn a_line_that_is_not_json_is_a_warning_and_the_run_still_completes() {
    let events = run_after("Checking for updates...");
    assert_eq!(events.last().map(|e| e.kind.as_str()), Some("run.completed"));
    assert!(events.iter().any(|e| e.payload["code"] == "antigravity.malformed_record"));
    assert!(events.iter().any(|e| e.kind == "message.delta"));
}

#[test]
fn a_record_led_by_a_byte_order_mark_is_read() {
    let events = run_after("\u{feff}{\"event\":\"init\",\"conversation_id\":\"c0da4624-b6cd-4e9e-9979-87b67b7abe60\"}");
    assert_eq!(events.last().map(|e| e.kind.as_str()), Some("run.completed"));
    assert!(!events.iter().any(|e| e.payload["code"] == "antigravity.malformed_record"));
}
