//! a-chain-template-opens-in-the-editor.test.tsx, the window's half: the editor opened on a chain (4 cases), drawn
//! headless, and "Use template" on a chain opening it there instead of the one-teammate preview (fixed 20 Nov: every
//! template went to the preview; the editor had no Role line and dropped the choices for one teammate on a chain).
//! The draft, card and list cases are in core/src/chain_draft_tests.rs.
use super::*;
use locust_core::routine_io::RoutineImportPreview;

fn mate(id: &str, name: &str, role: &str) -> Teammate {
    Teammate { id: id.into(), name: name.into(), role: role.into(), runtime: Some("opencode".into()), model: Some("opencode/free".into()), account: None, busy: false, runs_in: "accept-edits".into(), folder: None }
}

fn fix(with_roles: bool) -> RoutineImportPreview {
    RoutineImportPreview {
        token: String::new(),
        name: "Fix a bug, then check the fix".into(),
        steps: vec!["Find the cause.".into(), "Fix it.".into(), "Check the fix.".into()],
        inputs: vec![],
        hand_off_roles: if with_roles { vec![Some("Research & Briefs".into()), Some("Code & Migrations".into()), Some("Docs & QA".into())] } else { vec![None, None, None] },
        hand_off_checks: vec![false, false, true],
        hand_off_asks: None,
        changes_files: true,
        hand_off_on_another_agent: None,
        runtime: None,
        connectors: vec![],
    }
}

fn opened(team: Vec<Teammate>, preview: &RoutineImportPreview) -> rune::Runtime<State> {
    let mut s = State::default();
    s.teammates = team;
    crate::pages::show(&mut s, crate::pages::Page::Routines);
    open_chain_draft(&mut s, preview);
    let mut rt = rune::Runtime::new(s, draw_routine_window, (1100.0, 2400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn editor(team: Vec<Teammate>, preview: &RoutineImportPreview) -> Vec<rune::ElementInfo> {
    opened(team, preview).elements()
}

/// Which steps' "Checker: must approve" boxes are ticked (RoutineDialog.tsx:505–517, a real checkbox).
fn checkers(rt: &rune::Runtime<State>) -> Vec<bool> {
    let tree = rt.accessibility_tree();
    (0..3).map(|i| {
        let key = format!("routine-step-check-{i}");
        let (_, node) = tree.nodes.iter().find(|(_, n)| n.author_id() == Some(key.as_str())).expect("each step's checkbox");
        node.toggled() == Some(rune::accesskit::Toggled::True)
    }).collect()
}

fn three() -> Vec<Teammate> {
    vec![mate("tm_wren", "Wren", "Code & Migrations"), mate("tm_atlas", "Atlas", "Research & Briefs"), mate("tm_sable", "Sable", "Docs & QA")]
}

fn words(all: &[rune::ElementInfo]) -> String {
    all.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n")
}

fn who_buttons(all: &[rune::ElementInfo]) -> usize {
    all.iter().filter(|e| e.label.as_deref().is_some_and(|l| l.starts_with("Who takes step "))).count()
}

// case: shows who takes each step, the checker marked on the last, and the run set to change files in a copy
#[test]
fn the_editor_shows_who_takes_each_step_the_checker_and_the_copy() {
    let rt = opened(three(), &fix(true));
    let all = rt.elements();
    assert_eq!(who_buttons(&all), 3);
    // RoutineDialog.tsx:491–505 and Select.tsx:329–354: the step
    // number is its spoken label; the chosen teammate is the visible value.
    // Check each name beneath its own trigger, not an unrelated row's text.
    for (i, name) in ["Atlas (runs it)", "Wren", "Sable"].into_iter().enumerate() {
        let key = format!("routine-step-who-{i}");
        let picker = all.iter().find(|e| e.key.as_deref() == Some(key.as_str()))
            .expect("each step has its own owner picker");
        assert_eq!(picker.role, "combobox");
        assert_eq!(picker.label.as_deref(), Some(format!("Who takes step {}", i + 1).as_str()));
        assert!(all.iter().any(|e| e.path.starts_with(&format!("{}/",picker.path))
            && e.text.as_deref() == Some(name)), "step {} must show {name}", i + 1);
    }
    assert_eq!(checkers(&rt), [false, false, true], "the last step alone checks");
    assert!(all.iter().any(|e| e.label.as_deref() == Some("In a copy, you keep, chosen")), "set to change files in a copy");
}

// case: says beside each step the role it was proposed for, and nothing when the routine has no roles
#[test]
fn each_step_says_its_proposed_role() {
    let said = words(&editor(three(), &fix(true)));
    for role in ["Role: Research & Briefs", "Role: Code & Migrations", "Role: Docs & QA"] {
        assert!(said.contains(role), "{role}");
    }
    assert!(!words(&editor(three(), &fix(false))).contains("Role: "));
}

// case: keeps the checker for a teammate on their own: every step is theirs and the last still has to approve
#[test]
fn one_teammate_keeps_the_checker() {
    let rt = opened(vec![mate("tm_wren", "Wren", "Code & Migrations")], &fix(true));
    let all = rt.elements();
    assert_eq!(who_buttons(&all), 3);
    let said = words(&all);
    assert!(said.contains("Wren (runs it)"));
    assert_eq!(checkers(&rt), [false, false, true]);
}

// case: still draws no choice for one teammate on a plain routine
#[test]
fn one_teammate_on_a_plain_routine_has_no_choice() {
    let mut s = State::default();
    s.teammates = vec![mate("tm_wren", "Wren", "Code & Migrations")];
    crate::pages::show(&mut s, crate::pages::Page::Routines);
    edit(&mut s, json!({"name": "n", "steps": ["a", "b"], "teammateId": "tm_wren", "handOffs": [{}, {}]}));
    let mut rt = rune::Runtime::new(s, draw_routine_window, (1100.0, 2400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(who_buttons(&rt.elements()), 0);
}

#[test]
fn use_template_opens_a_chain_in_the_editor_and_a_plain_one_in_the_preview() {
    let mut s = State::default();
    s.teammates = three();
    crate::pages::show(&mut s, crate::pages::Page::Routines);
    s.routines.templates_open = true;
    let mut rt = rune::Runtime::new(s, draw_routine_window, (1100.0, 4000.0), rune::Env::new(true, 1.0));
    for _ in 0..6 { rt.frame(0.05); }
    let press = |rt: &mut rune::Runtime<State>, key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..6 { rt.frame(0.05); }
    };
    press(&mut rt, "routine-use-template-fix-a-bug");
    assert!(rt.state.routines.import_preview.is_none(), "a chain is not given to one teammate");
    assert_eq!(rt.state.routines.entry["teammateId"], "tm_atlas", "{}", rt.state.routines.entry);
    assert!(rt.state.routines.entry["handOffs"].as_array().unwrap().iter().any(|h| h["check"] == true));
    assert_eq!(rt.state.routines.entry["mode"], "accept-edits");

    let mut plain_state = State::default();
    plain_state.teammates = three();
    crate::pages::show(&mut plain_state, crate::pages::Page::Routines);
    plain_state.routines.templates_open = true;
    let mut plain_rt = rune::Runtime::new(plain_state, draw_routine_window, (1100.0, 4000.0), rune::Env::new(true, 1.0));
    for _ in 0..6 { plain_rt.frame(0.05); }
    let plain = locust_core::routine_templates::list_shipped_templates().into_iter().find(|t| !t.chain).expect("a plain template");
    press(&mut plain_rt, &format!("routine-use-template-{}", plain.id));
    assert!(plain_rt.state.routines.import_preview.is_some(), "a plain template opens in the preview ({})", plain.id);
    assert!(plain_rt.state.routines.entry["steps"].is_null(), "a plain template does not open in the chain editor");
}
