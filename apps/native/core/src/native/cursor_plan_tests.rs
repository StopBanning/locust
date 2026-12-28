//! A Plan run on a runtime with no plan mode of its own is still told to plan, last, through the engine (round 32
//! piece 8, Colin's ask 50, 7 Dec 2026): Cursor, whose prompt goes on stdin (process-runner default transport), until
//! it is re-read.
use super::*;

fn cursor_told(t: &Temp, mode: &str) -> String {
    let script = t.0.join("cursor_told.py");
    let log = t.0.join(format!("cursor_told_{mode}.txt"));
    fs::write(&script, "import sys\nopen(sys.argv[1], 'w', encoding='utf-8', newline='').write(sys.stdin.read())\n").unwrap();
    let _g = hooks::install(t.store(), Some((PathBuf::from("python3"), vec![script.to_string_lossy().into_owned(), log.to_string_lossy().into_owned()])));
    let cursor = Teammate { id: "tm_cursor".into(), name: "Cur".into(), runtime: Some("cursor".into()), runs_in: mode.into(), model: None, ..codex(t) };
    let started = send(Send { teammate: cursor, model: None, ..job(t, None, "Plan the retry change.") }).unwrap();
    finished(&started.conversation_id);
    fs::read_to_string(&log).unwrap_or_else(|_| panic!("{mode}: Cursor was not started"))
}

#[test]
fn a_cursor_plan_run_is_still_told_to_plan_last() {
    let t = Temp::new();
    let planned = cursor_told(&t, "plan");
    assert!(planned.contains("Plan the retry change."), "{planned}");
    assert!(planned.ends_with(&crate::briefing::plan_section()), "{planned}");
    let asked = cursor_told(&t, "ask");
    assert!(!asked.contains("PLAN FIRST"), "{asked}");
}
