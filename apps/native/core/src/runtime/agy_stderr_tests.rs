//! What agy says on stderr is kept with the run, as Electron's process runner keeps every runtime's (64 KiB, the
//! prompt taken out), so a run that ends without its result shows agy's own last word on the failure card
//! (failure_words.rs `failure_message`, missionView.ts). It went to nowhere, and the card said only that it ended.
use super::{Event, Runtime, Turn, antigravity::Antigravity};
use crate::approval::Mode;
use std::{
    process::Command,
    time::{Duration, Instant},
};

const PROMPT: &str = "Summarize the secret plan";

/// A fake agy that starts the run, says `stderr` on stderr, and exits 1 with no result.
fn dies_saying(stderr: &str) -> Vec<Event> {
    let dir = std::env::temp_dir().join(format!(
        ".agy-stderr-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let said = dir.join("stderr.txt");
    std::fs::write(&said, stderr).unwrap();
    let script = dir.join("agy.py");
    std::fs::write(
        &script,
        "import sys\ntry: sys.stdin.read()\nexcept Exception: pass\n\
         sys.stdout.write('{\"event\":\"init\",\"conversation_id\":\"c0da4624-b6cd-4e9e-9979-87b67b7abe60\"}\\n')\nsys.stdout.flush()\n\
         sys.stderr.write(open(sys.argv[1], encoding='utf-8').read())\nsys.stderr.flush()\nsys.exit(1)\n",
    )
    .unwrap();
    let mut command = Command::new("python3");
    command.arg(&script).arg(&said).current_dir(&dir);
    let mut rt = Antigravity::spawn(&mut command).unwrap();
    rt.start(&Turn {
        prompt: PROMPT.into(),
        folder: dir.clone(),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::Ask,
        approvals: None,
        mission_id: "agy_stderr".into(),
        run_id: "run_agy_stderr".into(),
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
fn a_run_that_dies_shows_what_agy_said_on_the_card() {
    let events = dies_saying("Error: could not reach the Antigravity language server\n");
    let failed = events.last().unwrap();
    assert_eq!(failed.kind, "run.failed");
    let card = crate::failure_words::failure_message(
        failed.payload["message"].as_str().unwrap(),
        failed.payload["process"]["stderr"].as_str(),
        Some("antigravity"),
    );
    assert!(card.contains("could not reach the Antigravity language server"), "{card}");
}

#[test]
fn the_persons_words_are_taken_out_of_what_agy_said() {
    let events = dies_saying(&format!("Error: refused prompt \"{PROMPT}\"\n"));
    let stderr = events.last().unwrap().payload["process"]["stderr"].as_str().unwrap().to_owned();
    assert!(stderr.contains("Error: refused prompt"), "{stderr}");
    assert!(!stderr.contains(PROMPT), "{stderr}");
}
