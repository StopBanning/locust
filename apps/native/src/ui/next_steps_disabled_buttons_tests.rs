use super::*;
use rune::{Env, Runtime};

#[test]
fn next_steps_buttons_render_disabled_when_a_turn_cannot_start() {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    s.demo = false;
    s.route_can_run = false;
    let mut rt = Runtime::new(
        s,
        |s, _| {
            let steps = [NextStep {
                title: "Clean the Linux cache too".into(),
                brief: "Do the same for the AppImage cache.".into(),
            }];
            view(s, &steps, "scope-1", true, &Palette::new(true)).unwrap()
        },
        (700., 300.),
        Env::new(true, 1.),
    );
    for _ in 0..4 {
        rt.frame(0.05);
    }

    let find = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|el| !el.exiting && el.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
    };
    let here = find(&rt, "next-step-here-scope-1-0");
    let start = find(&rt, "next-step-start-scope-1-0");
    assert!(!here.focusable, "Do it here renders disabled while a turn cannot start");
    assert!(!start.focusable, "Start renders disabled while a turn cannot start");

    rt.update(|s, _| s.route_can_run = true);
    for _ in 0..4 {
        rt.frame(0.05);
    }
    assert!(find(&rt, "next-step-here-scope-1-0").focusable, "Do it here is focusable once a turn may start");
    assert!(find(&rt, "next-step-start-scope-1-0").focusable, "Start is focusable once a turn may start");
}

// case: NextSteps.tsx:27,47–51 — a named section, the complete hover brief, and an actionable disclosure by keyboard.
#[test]
fn suggestions_name_the_region_and_the_put_away_tab_stop_and_keep_the_full_hover_brief() {
    const TITLE: &str = "Check the fixture";
    const BRIEF: &str = "Read the long test description, rerun the case and check the quiet result independently.";
    let mut rt = Runtime::new(
        State::default(),
        |s, _| view(s, &[NextStep { title: TITLE.into(), brief: BRIEF.into() }], "fixture", false, &Palette::new(true))
            .unwrap_or_else(|| col()),
        (460., 360.),
        Env::new(true, 1.),
    );
    rt.frame(0.0);
    let elements = rt.elements();
    let section = elements.iter().find(|e| e.key.as_deref() == Some("next-steps-fixture")).unwrap();
    assert_eq!((section.role, section.label.as_deref()), ("region", Some("Suggested tasks")));
    let brief = elements.iter().find(|e| e.text.as_deref() == Some(BRIEF)).unwrap();
    assert_eq!(brief.help.as_deref(), Some(BRIEF));
    let away = elements.iter().find(|e| e.key.as_deref() == Some("next-step-away-fixture-0")).unwrap();
    assert_eq!((away.role, away.label.as_deref(), away.focusable), ("button", Some("Put away: Check the fixture"), true));
    let (x, y) = rt.find("next-step-away-fixture-0").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.find("next-steps-fixture").is_none(), "the exact put-away press removes the only task");
    // Let the existing press/hover exit settle; it is the resting window that must go quiet.
    for _ in 0..24 { rt.frame(0.033); }
    assert!(!rt.frame(0.0), "the settled dismissal asks for no more frames");
}

// case: NextSteps.tsx:49 — Tab reaches the exact task's dismissal button and Enter dismisses it.
#[test]
fn the_suggested_task_cross_can_be_pressed_by_tab_and_enter() {
    let mut rt = Runtime::new(
        State::default(),
        |s, _| view(s, &[NextStep { title: "Check the fixture".into(), brief: "Do it.".into() }], "fixture", false, &Palette::new(true))
            .unwrap_or_else(col),
        (460., 360.),
        Env::new(true, 1.),
    );
    rt.set_tab_visits_controls(true);
    rt.frame(0.0);
    rt.key(Key::Tab.into());
    rt.frame(0.016);
    let away = rt.elements().into_iter().find(|e| e.focused).unwrap();
    assert_eq!(away.label.as_deref(), Some("Put away: Check the fixture"));
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    assert!(rt.find("next-steps-fixture").is_none());
}

// case: NextSteps.tsx:49–51 — only a fresh keyboard activation of the named dismiss button puts the task away.
#[test]
fn held_return_does_not_dismiss_a_suggested_task_but_fresh_return_does() {
    let mut rt = Runtime::new(
        State::default(),
        |s, _| view(s, &[NextStep { title: "Check the fixture".into(), brief: "Do it.".into() }], "fixture", false, &Palette::new(true))
            .unwrap_or_else(col),
        (460., 360.),
        Env::new(true, 1.),
    );
    rt.set_tab_visits_controls(true);
    rt.frame(0.0);
    rt.key(Key::Tab.into());
    rt.frame(0.016);
    let focused = rt.elements().into_iter().find(|e| e.focused).unwrap();
    assert_eq!(focused.label.as_deref(), Some("Put away: Check the fixture"));

    // Begin holding Shift+Return without activating the control. Release Shift while
    // Return is still held: the OS now sends unmodified Return repeats to the same focus.
    rt.key(rune::KeyEvent { key: Key::Enter, mods: rune::Mods { shift: true, ..Default::default() } });
    rt.frame(0.016);
    assert!(rt.state.next_steps_gone.is_empty(), "Shift+Return must not activate");
    rt.repeat_key(Key::Enter.into());
    rt.frame(0.016);
    assert!(rt.state.next_steps_gone.is_empty(), "held Return repeat dismissed the suggested task");
    assert!(rt.find("next-step-away-fixture-0").is_some());

    // A deliberate new keydown should activate exactly the control the repeat did not.
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    assert_eq!(rt.state.next_steps_gone.len(), 1, "fresh Return must dismiss exactly one task");
    assert!(rt.find("next-steps-fixture").is_none());
}
