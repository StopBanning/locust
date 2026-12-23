//! One line Muse Code prints that is not a JSON record is a warning, and the run reads on (muse-events.ts `accept`:
//! "muse.malformed_record", then the next line). It used to end the live run as failed, answer and all.
use super::{Event, Runtime, Turn, muse::Muse};
use crate::approval::Mode;
use std::{
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

#[test]
fn a_line_that_is_not_json_is_a_warning_and_the_run_still_completes() {
    let dir = std::env::temp_dir().join(format!(
        ".muse-stray-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    // The recorded run (scripts/fixtures/m4-muse.py), a moment after one line that is not a record.
    let replay = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/..")).join("scripts/fixtures/m4-muse.py");
    let script = dir.join("muse.py");
    std::fs::write(
        &script,
        "import runpy, sys, time\nsys.stdout.write('Checking for updates...\\n')\nsys.stdout.flush()\ntime.sleep(1)\n\
         sys.argv = [sys.argv[1]]\nrunpy.run_path(sys.argv[0], run_name='__main__')\n",
    )
    .unwrap();
    let mut command = Command::new("python3");
    command.arg(&script).arg(&replay).current_dir(&dir);
    let mut rt = Muse::spawn(&mut command).unwrap();
    rt.start(&Turn {
        prompt: "Synthetic Muse prompt".into(),
        folder: dir.clone(),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::Ask,
        approvals: None,
        mission_id: "muse_stray".into(),
        run_id: "run_muse_stray".into(),
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut events: Vec<Event> = Vec::new();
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
    assert_eq!(events.last().map(|e| e.kind.as_str()), Some("run.completed"), "{:?}", events.last().map(|e| &e.payload));
    assert!(events.iter().any(|e| e.payload["code"] == "muse.malformed_record"));
}
