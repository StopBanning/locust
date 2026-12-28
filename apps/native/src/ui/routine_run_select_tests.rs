//! Mounted Run routine choice witnesses for RoutineInputs.tsx and Select.tsx.
use super::*;
use rune::{ElementInfo, Env, Runtime};

const TONE: &str = "routine-run-select-0";
const LENGTH: &str = "routine-run-select-1";
const RUN: &str = "routine-run-submit";

fn window() -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    s.reduced_motion.set(true);
    s.browser.initialized = true;
    s.routines.file["routines"][0]["inputs"] = json!([
        {"key":"tone","label":"Tone","kind":"choice","choices":["Brief","Detailed"],"required":true},
        {"key":"length","label":"Length","kind":"choice","choices":["Short","Long"],"required":false,"default":"Short"},
    ]);
    let mut rt = Runtime::new(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0));
    frame(&mut rt);
    press(&mut rt, "routine-run-rt_review");
    rt
}

fn frame(rt: &mut Runtime<State>) {
    for _ in 0..6 { rt.frame(0.05); }
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing press target {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frame(rt);
}

fn named(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn value(rt: &Runtime<State>, key: &str) -> Value {
    fn locate<'a>(tree: &'a Value, key: &str) -> Option<&'a Value> {
        if tree["key"] == key { return Some(tree); }
        tree["children"].as_array()?.iter().find_map(|item| locate(item, key))
    }
    locate(&rt.accessibility_json(), key).unwrap_or_else(|| panic!("missing {key} in accessibility tree"))["value"].clone()
}

// case: RoutineInputs.tsx:45,54,62,67–72; Select.tsx:244–250,276–299,329–354.
#[test]
fn job181_run_choices_are_independent_and_the_empty_answer_still_disables_run() {
    let mut rt = window();
    assert_eq!(named(&rt, TONE).role, "combobox");
    assert_eq!(named(&rt, TONE).label.as_deref(), Some("Value for Tone"));
    assert_eq!(named(&rt, TONE).expanded, Some(false));
    assert_eq!(value(&rt, TONE), "Choose an answer");
    assert_eq!(value(&rt, LENGTH), "Short");
    assert!(!named(&rt, RUN).focusable);
    assert!(rt.find("routine-run-choice-0-0").is_none());
    press(&mut rt, LENGTH);
    assert_eq!(named(&rt, LENGTH).expanded, Some(true));
    assert!(named(&rt, "routine-run-choice-1-0").item_selected);
    assert!(rt.find("routine-run-choice-0-0").is_none(), "only the selected field opens");
    press(&mut rt, "routine-run-choice-1-1");
    assert_eq!(value(&rt, LENGTH), "Long");
    assert_eq!(value(&rt, TONE), "Choose an answer");
    assert!(!named(&rt, RUN).focusable);
    press(&mut rt, TONE);
    let labels = ["routine-run-choice-0-blank", "routine-run-choice-0-0", "routine-run-choice-0-1"]
        .map(|key| named(&rt, key));
    assert_eq!(labels.each_ref().map(|row| row.label.as_deref()), [Some("Choose an answer"), Some("Brief"), Some("Detailed")]);
    assert!(labels.windows(2).all(|rows| rows[0].rect[1] < rows[1].rect[1]));
    press(&mut rt, "routine-run-choice-0-1");
    assert_eq!(value(&rt, TONE), "Detailed");
    assert_eq!(value(&rt, LENGTH), "Long");
    assert_eq!(named(&rt, TONE).expanded, Some(false));
    assert!(named(&rt, RUN).focusable);
    press(&mut rt, TONE);
    press(&mut rt, "routine-run-choice-0-blank");
    assert_eq!(value(&rt, TONE), "Choose an answer");
    assert!(!named(&rt, RUN).focusable);
}

// case: Select.tsx:195,201–215,244–274,342–354; RoutineInputs.tsx:62.
#[test]
fn job181_run_choice_keyboard_commit_and_escape_stay_inside_the_real_modal() {
    let mut rt = window();
    press(&mut rt, TONE);
    rt.key(rune::Key::Down.into());
    frame(&mut rt);
    assert_eq!(value(&rt, TONE), "Choose an answer", "a highlight is not a commit");
    rt.key(rune::Key::Escape.into());
    frame(&mut rt);
    assert_eq!(named(&rt, TONE).expanded, Some(false));
    assert!(rt.find("routine-run-dialog").is_some());
    press(&mut rt, TONE);
    rt.key(rune::Key::Down.into());
    rt.key(rune::Key::Enter.into());
    frame(&mut rt);
    assert_eq!(value(&rt, TONE), "Brief");
    assert!(named(&rt, RUN).focusable);
    press(&mut rt, TONE);
    rt.pointer_down(64.0, 80.0);
    rt.pointer_up(64.0, 80.0);
    frame(&mut rt);
    assert_eq!(named(&rt, TONE).expanded, Some(false));
    assert_eq!(value(&rt, TONE), "Brief");
    press(&mut rt, "routine-run-close");
    press(&mut rt, "routine-run-rt_review");
    assert_eq!(value(&rt, TONE), "Choose an answer", "the reopened dialog reads its defaults");
}

struct HeldInputsFolder(std::path::PathBuf);
impl Drop for HeldInputsFolder {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}
fn held_input_window(tag: &str) -> (
    Runtime<State>,
    HeldInputsFolder,
    std::sync::mpsc::Receiver<(String, Value)>,
    std::sync::mpsc::Sender<Result<(), String>>,
) {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};
    let mut rt = window();
    press(&mut rt, "routine-run-cancel");
    rt.state.routines.file["routines"][0]["inputs"].as_array_mut().unwrap().push(
        json!({"key":"folder","label":"Folder","kind":"folder","required":false})
    );
    press(&mut rt, "routine-run-rt_review");
    let root = std::env::temp_dir().join(format!("routine-input-hold-{}-{tag}", std::process::id()));
    let cleanup = HeldInputsFolder(root.clone());
    rt.state.data = Some(crate::store::Store::new(root.join("native"), root.join("electron")).unwrap());
    // The fixture is paused; there is no production schedule work or external provider.
    rt.state.routines.cadence = Cadence {
        tick: Duration::MAX, watch: Duration::MAX, ended: Duration::MAX,
    };
    let engine = engine(&mut rt.state).unwrap();
    engine.last_tick = Some(Instant::now());
    engine.last_watch = Some(Instant::now());
    let (entered, observed) = mpsc::channel();
    let (answer, held) = mpsc::channel::<Result<(), String>>();
    let held = Arc::new(Mutex::new(held));
    rt.state.routines.run_inputs_stand_in = Some(Arc::new(move |id, given| {
        entered.send((id.to_owned(), given.clone())).map_err(|_| "Test ended".to_owned())?;
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap_or_else(|_| Err("Test ended".into()))
    }));

    (rt, cleanup, observed, answer)
}

// RoutineInputs.tsx:69–72: the real submit stays in its dialog with Starting…,
// refuses another press while the request is pending, and keeps the values if it fails.
#[test]
fn job209_routine_input_run_waits_for_the_answer_without_a_second_start() {
    use std::time::{Duration, Instant};
    let (mut rt, _cleanup, observed, answer) = held_input_window("retry");
    press(&mut rt, TONE);
    press(&mut rt, "routine-run-choice-0-1");
    press(&mut rt, RUN);
    assert_eq!(observed.recv_timeout(Duration::from_secs(30)).unwrap(),
        ("rt_review".into(), json!({"tone":"Detailed","length":"Short","folder":""})));
    let run = named(&rt, RUN);
    assert!(!run.focusable, "a held request disables its real button");
    assert_eq!(run.label.as_deref(), Some("Starting…"));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Starting…")));
    // RoutineInputs.tsx:56: do not reopen the host folder picker during the same start.
    press(&mut rt, "routine-run-folder-2");
    assert!(rt.file_dialog().is_none(), "busy input folder cannot be picked");
    press(&mut rt, RUN);
    assert!(observed.try_recv().is_err(), "a second press starts nothing");
    answer.send(Err("The routine could not start.".into())).unwrap();
    let limit = Instant::now() + Duration::from_secs(30);
    while !rt.elements().iter().any(|e| e.text.as_deref() == Some("The routine could not start.")) {
        assert!(Instant::now() < limit, "the refusal never landed in the dialog");
        rt.update(|s, _| { poll(s); });
        frame(&mut rt);
        std::thread::yield_now();
    }
    assert_eq!(value(&rt, TONE), "Detailed");
    assert!(named(&rt, RUN).focusable);
    press(&mut rt, "routine-run-folder-2");
    assert_eq!(rt.file_dialog().expect("the folder control is restored on refusal").0, rune::FileDialogKind::Folder);
    rt.resolve_file_dialog(None).unwrap();
    press(&mut rt, RUN);
    assert_eq!(observed.recv_timeout(Duration::from_secs(30)).unwrap().1,
        json!({"tone":"Detailed","length":"Short","folder":""}));
    answer.send(Ok(())).unwrap();
    let limit = Instant::now() + Duration::from_secs(30);
    while rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(RUN)) {
        assert!(Instant::now() < limit, "the successful answer never closed the dialog");
        rt.update(|s, _| { poll(s); });
        frame(&mut rt);
        std::thread::yield_now();
    }
    assert!(observed.try_recv().is_err());
}

// RoutineInputs.tsx:69–72: Cancel remains a real action during Starting….
// Its old worker is not the owner of the next opened dialog.
#[test]
fn job209_cancel_does_not_let_an_older_run_answer_close_the_next_dialog() {
    use std::time::{Duration, Instant};
    let (mut rt, _cleanup, observed, answer) = held_input_window("cancel");
    press(&mut rt, TONE);
    press(&mut rt, "routine-run-choice-0-1");
    press(&mut rt, RUN);
    assert_eq!(observed.recv_timeout(Duration::from_secs(30)).unwrap().1["tone"], "Detailed");
    assert_eq!(named(&rt, RUN).label.as_deref(), Some("Starting…"));
    press(&mut rt, "routine-run-cancel");
    assert!(rt.find(RUN).is_none(), "Cancel closes the held dialog");
    press(&mut rt, "routine-run-rt_review");
    press(&mut rt, TONE);
    press(&mut rt, "routine-run-choice-0-0");
    assert_eq!(value(&rt, TONE), "Brief");
    answer.send(Ok(())).unwrap();
    let limit = Instant::now() + Duration::from_secs(30);
    // Wait for the actual worker's queued answer, then take it through the ordinary poll.
    loop {
        let answers = &rt.state.routines.engine.as_ref().unwrap().answers;
        if !answers.lock().unwrap().is_empty() { break; }
        assert!(Instant::now() < limit, "old worker did not answer");
        std::thread::yield_now();
    }
    rt.update(|s, _| { poll(s); });
    frame(&mut rt);
    assert!(named(&rt, RUN).focusable);
    assert_eq!(named(&rt, RUN).label.as_deref(), Some("Run routine"));
    assert_eq!(value(&rt, TONE), "Brief", "a late success cannot replace another dialog's words");
    assert!(observed.try_recv().is_err());
}

// A fault while a routine starts is an answer too: without one the dialog says Starting… for good, and no scheduled
// routine runs again, since the schedule waits for the answer.
#[test]
fn a_fault_while_a_routine_starts_is_said_in_its_dialog_and_frees_the_schedule() {
    use std::time::{Duration, Instant};
    let (mut rt, _cleanup, _observed, _answer) = held_input_window("fault");
    rt.state.routines.run_inputs_stand_in = Some(std::sync::Arc::new(|_, _| panic!("a fault while starting")));
    press(&mut rt, TONE);
    press(&mut rt, "routine-run-choice-0-1");
    press(&mut rt, RUN);
    let limit = Instant::now() + Duration::from_secs(30);
    while !rt.elements().iter().any(|e| e.text.as_deref() == Some("The routine could not be started.")) {
        assert!(Instant::now() < limit, "the fault never answered the dialog");
        rt.update(|s, _| { poll(s); });
        frame(&mut rt);
        std::thread::yield_now();
    }
    assert!(named(&rt, RUN).focusable, "it can be tried again");
    assert_eq!(rt.state.routines.pending_input_runs, 0);
}

// The schedule waits while a start is being answered: the runner may hold its own lock all that time, and a second
// piece of work would queue behind it.
#[test]
fn the_schedule_waits_for_a_held_start_and_goes_on_after_it() {
    use std::time::{Duration, Instant};
    let (mut rt, _cleanup, observed, answer) = held_input_window("schedule");
    press(&mut rt, TONE);
    press(&mut rt, "routine-run-choice-0-1");
    press(&mut rt, RUN);
    observed.recv_timeout(Duration::from_secs(30)).unwrap();
    let ticked = |rt: &Runtime<State>| rt.state.routines.engine.as_ref().unwrap().last_tick;
    let before = ticked(&rt);
    rt.state.routines.cadence.tick = Duration::ZERO;
    rt.update(|s, _| { poll(s); });
    assert_eq!(ticked(&rt), before, "nothing starts beside a held start");
    answer.send(Err("The routine could not start.".into())).unwrap();
    let limit = Instant::now() + Duration::from_secs(30);
    while ticked(&rt) == before {
        assert!(Instant::now() < limit, "the schedule never went on");
        rt.update(|s, _| { poll(s); });
        std::thread::yield_now();
    }
}

// Two starts can be out at once: one cancelled in its dialog, one from the dialog opened after it.
#[test]
fn an_older_starts_answer_leaves_the_newer_start_waiting_for_its_own() {
    use std::time::{Duration, Instant};
    let (mut rt, _cleanup, observed, answer) = held_input_window("two");
    for choice in ["routine-run-choice-0-1", "routine-run-choice-0-0"] {
        press(&mut rt, TONE);
        press(&mut rt, choice);
        press(&mut rt, RUN);
        observed.recv_timeout(Duration::from_secs(30)).unwrap();
        if choice.ends_with('1') {
            press(&mut rt, "routine-run-cancel");
            press(&mut rt, "routine-run-rt_review");
        }
    }
    assert_eq!(rt.state.routines.pending_input_runs, 2);
    for (left, answered) in [(1, "The first could not start."), (0, "The second could not start.")] {
        answer.send(Err(answered.into())).unwrap();
        let limit = Instant::now() + Duration::from_secs(30);
        while rt.state.routines.pending_input_runs != left {
            assert!(Instant::now() < limit, "{answered}");
            rt.update(|s, _| { poll(s); });
            std::thread::yield_now();
        }
        frame(&mut rt);
        let said = &rt.state.routines.run_dialog.as_ref().expect("the newer dialog stays open").error;
        assert_eq!(said, if left == 0 { answered } else { "" }, "only its own answer is said in the dialog");
        assert_eq!(named(&rt, RUN).label.as_deref(), Some(if left == 0 { "Run routine" } else { "Starting…" }));
    }
}
