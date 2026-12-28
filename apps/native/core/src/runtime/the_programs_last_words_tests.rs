//! What Muse Code, Cursor and Apple's helper say on stderr is kept with the run (process-runner.ts keeps every runtime's,
//! 64 KiB, the prompt taken out; muse-events.ts, cursor-events.ts and apple-model.ts `processEvidence`), so a run that ends
//! without its answer shows the program's own last word on the failure card. It went to nowhere.
use super::{Event, Runtime, Turn, apple::Apple, cursor::Cursor, muse::Muse};
use crate::approval::Mode;
use std::{
    process::Command,
    time::{Duration, Instant},
};

const PROMPT: &str = "Summarize the secret plan";

fn ends(mut rt: impl Runtime) -> Event {
    // Muse Code and Cursor may not take the prompt from a program that is already gone: how it ended is what is asked here.
    let _ = rt.start(&Turn {
        prompt: PROMPT.into(),
        folder: std::env::temp_dir(),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::Ask,
        approvals: None,
        mission_id: "last_words".into(),
        run_id: "run_last_words".into(),
    });
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if let Some(e) = rt.next_event().unwrap()
            && matches!(e.kind.as_str(), "run.completed" | "run.failed" | "run.cancelled")
        {
            return e;
        }
    }
    panic!("the run never ended");
}

fn dies() -> Command {
    let mut command = Command::new("python3");
    command.args([
        "-c",
        "import sys\nif sys.argv[2] == 'reads': sys.stdin.read()\nsys.stderr.buffer.write(('could not reach the server for \"' + sys.argv[1] + '\"\\n').encode('utf-8'))\nsys.exit(1)",
        PROMPT,
    ]);
    command
}

#[test]
fn a_run_that_dies_keeps_what_its_program_said_without_the_persons_words() {
    let runs = [
        ("muse", ends(Muse::spawn(dies().arg("no input")).unwrap())),
        ("cursor", ends(Cursor::spawn(dies().arg("reads")).unwrap())),
        ("apple", ends(Apple::spawn(dies().arg("reads")).unwrap())),
    ];
    for (runtime, end) in runs {
        assert_eq!(end.kind, "run.failed", "{runtime}");
        assert_eq!(end.payload["process"]["stderr"], "could not reach the server for \"[prompt redacted]\"\n", "{runtime}");
        assert_eq!(end.payload["process"]["stderrTruncated"], false, "{runtime}");
        let card = crate::failure_words::failure_message(
            end.payload["message"].as_str().unwrap(),
            end.payload["process"]["stderr"].as_str(),
            Some(runtime),
        );
        assert!(card.contains("could not reach the server"), "{runtime}: {card}");
    }
}
