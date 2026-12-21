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
