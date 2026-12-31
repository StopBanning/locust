//! Renderer parity for an unaddressed New routine from the Routines screen.
use super::*;
use rune::{Env, Runtime};

fn shelf(team_size: usize, picked: Option<usize>) -> Runtime<State> {
    let mut state = State::default();
    crate::scenes::team_scene(&mut state);
    state.teammates.truncate(team_size);
    state.selected = picked.unwrap_or(usize::MAX);
    crate::pages::show(&mut state, crate::pages::Page::Routines);
    let mut rt = Runtime::new(state, crate::view, (1219.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(0.05);
    }
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is missing"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|item| !item.exiting && item.key.as_deref() == Some(key))
}

fn words(rt: &Runtime<State>, phrase: &str) -> bool {
    rt.elements().iter().any(|item| !item.exiting && item.text.as_deref().is_some_and(|said| said.contains(phrase)))
}

// case: New routine asks who runs it when nobody is addressed
// Electron App.tsx:6834–6848,9660,11689–11694; RoutineDialog.tsx:197–207,394–412;
// AutomationsScreen.tsx:165–169. With more than one teammate, neither the roster's first
// entry nor the composer's fallback can answer the dialog; choose through its real list.
#[test]
fn new_routine_without_a_picked_teammate_waits_for_an_explicit_runner() {
    let mut rt = shelf(2, None);
    press(&mut rt, "routine-new");
    assert!(has(&rt, "routine-editor"));
    assert!(words(&rt, "Who runs it"));
    assert!(words(&rt, "Pick a teammate"));
    assert!(rt.state.routines.entry["teammateId"].is_null(), "never guess the first teammate");
    press(&mut rt, "routine-new-runner");
    let picked = rt.state.teammates[1].id.clone();
    assert!(has(&rt, &format!("routine-new-runner-{picked}")));
    press(&mut rt, &format!("routine-new-runner-{picked}"));
    assert_eq!(rt.state.routines.entry["teammateId"], picked.as_str());
    assert!(!has(&rt, "routine-new-runner-menu"));
    assert!(words(&rt, &rt.state.teammates[1].name));
}

fn assert_named(rt: &Runtime<State>, index: usize) {
    assert!(has(rt, "routine-editor"));
    let owner = &rt.state.teammates[index];
    assert_eq!(rt.state.routines.entry["teammateId"], owner.id.as_str());
    assert!(!has(rt, "routine-new-runner"));
    assert!(words(rt, &format!("{} runs it", owner.name)));
}

// case: New routine uses the only teammate when none was picked
// Electron App.tsx:6834–6848; RoutineDialog.tsx:201,252–256.
#[test]
fn new_routine_inherits_a_single_runner_or_the_picked_teammate() {
    {
        let mut rt = shelf(1, None);
        press(&mut rt, "routine-new");
        assert_named(&rt, 0);
    }
    let mut rt = shelf(2, Some(1));
    press(&mut rt, "routine-new");
    assert_named(&rt, 1);
}

// case: New routine says why nobody can run it before a teammate is added
// Electron App.tsx:6834–6848; RoutineDialog.tsx:204,221,415–424.
#[test]
fn new_routine_without_any_teammates_explains_why_it_cannot_save() {
    let mut rt = shelf(0, None);
    press(&mut rt, "routine-new");
    assert!(has(&rt, "routine-editor"));
    assert!(words(&rt, "there are no teammates yet"));
    assert!(!has(&rt, "routine-new-runner"));
    press(&mut rt, "routine-save");
    assert!(rt.state.routines.error.is_empty(), "Save must not reach persistence");
    assert!(has(&rt, "routine-editor"));
}

/// While a new routine is being saved, who runs it is settled: another pick showed in the box and was not what was saved.
#[test]
fn who_runs_a_new_routine_cannot_change_while_it_is_being_saved() {
    let mut rt = shelf(2, None);
    press(&mut rt, "routine-new");
    rt.update(|s, _| {
        choose_new_runner(s, 1);
        let scope = ShelfScope { root: std::path::PathBuf::new(), electron: std::path::PathBuf::new(), recent: Vec::new() };
        let opening = s.routines.editor_generation;
        s.routines.write_pending = Some((scope, WriteTarget::Save(opening), s.page_visit, opening, None));
        choose_new_runner(s, 2);
    });
    assert_eq!(rt.state.routines.entry["teammateId"], rt.state.teammates[0].id.as_str());
    let options = new_runner_options(&rt.state);
    assert!(new_runner_select(&rt.state, &options).disabled);
}
