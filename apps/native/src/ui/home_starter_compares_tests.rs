//! Electron's `a-home-starter-starts-with-a-teammate-or-compares.test.ts`, case by case, on the starter rows Home
//! draws (`home_view`): a row each, the row for the teammate, a quiet Compare beside every row, nothing sent until Send.
use super::*;

fn home() -> rune::Runtime<State> {
    let mut s = State::default();
    home_scene(&mut s);
    // FirstLaunch.tsx:646–652,871–873 mounts starters once discovery has folded.
    crate::scenes::seed_picture_agents(&mut s);
    s.home.splash_open = false;
    let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 3000.0), rune::Env::new(true, 1.0));
    for _ in 0..8 { rt.frame(0.05); }
    rt
}

/// The rows drawn, top to bottom then left to right, as the starter's own button names them.
fn rows(rt: &rune::Runtime<State>) -> Vec<String> {
    let mut drawn: Vec<_> = rt.elements().into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("starter-") && !k.starts_with("starter-compare-")))
        .filter_map(|e| {
            let label = rt.elements().into_iter().find(|x| x.path.starts_with(&format!("{}/", e.path)) && x.role == "button")?.label?;
            Some((e.rect[1], e.rect[0], label))
        })
        .collect();
    drawn.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    drawn.into_iter().map(|(_, _, label)| label).collect()
}

fn press(rt: &mut rune::Runtime<State>, key: &str, start: bool) {
    let point = |rt: &rune::Runtime<State>| {
        let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
        let [x, y, w, h] = e.rect;
        (if start { x + w / 4.0 } else { x + w / 2.0 }, y + h / 2.0)
    };
    let (x, y) = point(rt);
    rt.pointer_move(x, y);
    rt.frame(0.15);
    let (x, y) = point(rt);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
}

#[test]
fn home_draws_four_starter_rows_each_saying_what_it_does() {
    // case: are four rows, each saying what it does
    let rt = home();
    assert_eq!(rows(&rt), ["Plan before building", "Debug an issue", "Review my changes", "Build a landing page"]);
    for starter in starters::coder_starters() {
        assert!(starter.line.chars().count() > 10, "{}", starter.id);
        assert!(starter.prompt.chars().count() > 20, "{}", starter.id);
    }
}

#[test]
fn a_starter_sets_the_mode_it_suits_and_compares_work_only_where_work_is_made() {
    // case: suit their mode: a plan changes nothing yet, and a review only reads
    for (id, mode) in [("plan", "plan"), ("review", "ask")] {
        let mut rt = home();
        press(&mut rt, &format!("starter-{id}"), true);
        assert_eq!(rt.state.composer_mode.as_deref(), Some(mode), "{id}");
    }
    let mut rt = home();
    press(&mut rt, "starter-review", true);
    assert!(rt.state.draft.text.ends_with("Change nothing."), "{}", rt.state.draft.text);
    // A fix and a page are compared as work, each model in its own copy; a plan and a review compare answers.
    let compared_as_work: Vec<String> = starters::coder_starters().into_iter().map(|st| st.id).filter(|id| {
        let mut rt = home();
        press(&mut rt, &format!("starter-compare-{id}"), false);
        rt.state.compare.changes
    }).collect();
    assert_eq!(compared_as_work, ["debug", "page"]);
}

#[test]
fn a_starter_leaves_the_words_for_the_person_to_finish() {
    // case: leave the words for the person to finish where the ask needs them
    for id in ["plan", "debug"] {
        let mut rt = home();
        press(&mut rt, &format!("starter-{id}"), true);
        assert!(rt.state.draft.text.ends_with(": "), "{id}: {:?}", rt.state.draft.text);
    }
}

#[test]
fn every_row_has_a_compare_that_fills_the_box_and_sends_nothing() {
    // case: draw a Compare beside every row, and fill the box rather than send
    let rt = home();
    for starter in starters::coder_starters() {
        let compare = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&format!("starter-compare-{}", starter.id)))
            .unwrap_or_else(|| panic!("no Compare beside {}", starter.label));
        // StarterList.tsx:143–152: the button holds both the Columns mark and its Compare text.
        assert_eq!(compare.role, "button");
        assert!(rt.elements().iter().any(|e| e.path.starts_with(&format!("{}/", compare.path))
            && e.text.as_deref() == Some("Compare")));
    }
    let mut rt = home();
    press(&mut rt, "starter-compare-debug", false);
    let debug = starters::coder_starters().into_iter().find(|st| st.id == "debug").unwrap();
    assert_eq!(rt.state.draft.text, debug.prompt);
    assert_eq!(rt.state.compare.composer_mode, crate::compare_view::CompareComposerMode::Compare);
    assert!(rt.state.flight.is_none() && rt.state.compare.compares.is_empty(), "nothing is sent until Send");
    // The row itself starts it with a teammate, not a comparison. Leave the comparison set by its
    // own real button above. If there are not enough offers, its model picker must first be closed.
    rt.update(|s, _| s.compare.model_menu = None);
    for _ in 0..8 { rt.frame(0.05); }
    // StarterList.tsx:137–142 makes the first child, not the whole list-item, the start button.
    press(&mut rt, "home-start-button-debug", false);
    assert_eq!(rt.state.compare.composer_mode, crate::compare_view::CompareComposerMode::Direct);
    assert_eq!(rt.state.draft.text, debug.prompt);
    assert!(rt.state.flight.is_none());
}

// case: StarterList.tsx:143–152; shell.css:25587–25596 (fine pointer).
#[test]
fn each_home_compare_waits_for_its_own_row_to_be_hovered() {
    let mut rt = home();
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let fine = CSS.split_once("@media (hover: hover) and (pointer: fine) {\n  .lc-homestart__compare {").unwrap().1;
    let opacity = |rule: &str| rule.split_once("opacity: ").unwrap().1.split(';').next().unwrap().parse::<f32>().unwrap();
    let rest = opacity(fine);
    let shown = opacity(fine.split_once(".lc-homestart:focus-within .lc-homestart__compare {").unwrap().1);
    fn button(rt: &rune::Runtime<State>, id: &str) -> rune::ElementInfo {
        let key = format!("starter-compare-{id}");
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(&key)).unwrap()
    }
    for id in ["plan", "debug", "review", "page"] {
        let compare = button(&rt, id);
        assert_eq!(compare.opacity, rest, "only the row under the pointer shows its Compare: {id}");
        assert!(compare.focusable, "keyboard access stays, even at rest");
    }
    let (x, y) = rt.find("home-start-button-plan").unwrap();
    rt.pointer_move(x, y);
    for _ in 0..8 { rt.frame(0.1); }
    assert_eq!(button(&rt, "plan").opacity, shown, "hovering the lead action reveals its sibling");
    assert_eq!(button(&rt, "debug").opacity, rest, "a nearby row stays quiet");
    rt.pointer_move(10.0, 10.0);
    for _ in 0..8 { rt.frame(0.1); }
    assert_eq!(button(&rt, "plan").opacity, rest, "leaving the row hides its Compare again");
}

fn offer(runtime: &str, id: &str) -> locust_core::engine::Models {
    locust_core::engine::Models {
        teammate: None, runtime: runtime.into(), model: None, effort: None,
        models: vec![locust_core::engine::Model { id: id.into(), name: id.into(), efforts: Vec::new() }],
    }
}

fn picked(runtime: &str, id: &str) -> crate::compare_view::ComparePick {
    crate::compare_view::ComparePick {
        runtime: runtime.into(), model: id.into(), account: None, effort: None, label: Some(id.into()),
    }
}

fn routes(rt: &rune::Runtime<State>) -> Vec<(&str, &str)> {
    rt.state.compare.picks.iter().map(|p| (p.runtime.as_str(), p.model.as_str())).collect()
}

#[test]
fn a_starter_replaces_one_partial_pick_with_the_two_that_can_edit() {
    // Electron App.tsx:10135–10146: with less than a pair, ask startingPicks(true) even for Answers.
    let mut rt = home();
    let ready_apple = {
        let mut ready = rt.state.settings_panel.agents.as_ref().unwrap().iter().find(|agent| agent.id == "codex").unwrap().clone();
        ready.id = "apple".into();
        ready
    };
    rt.update(move |s, _| {
        s.settings_panel.agents.as_mut().unwrap().push(ready_apple);
        s.models = Default::default();
        s.models.insert("job170-choices".into(), vec![
            offer("codex", "gpt-6.1-sol"), offer("apple", "apple-chat"), offer("opencode", "opencode/second")
        ]);
        s.recent_route_keys = vec!["codex:gpt-6.1-sol".into(), "apple:apple-chat".into(), "opencode:opencode/second".into()];
        s.compare.picks = vec![picked("apple", "apple-chat")];
    });
    rt.frame(0.15);
    press(&mut rt, "starter-compare-review", false);
    assert_eq!(routes(&rt), [("codex", "gpt-6.1-sol"), ("opencode", "opencode/second")]);
    assert!(!rt.state.compare.changes, "Review compares answers, though the seed was edit-capable");
    assert!(rt.state.compare.model_menu.is_none(), "a complete pair waits for Send without a picker");
    assert!(rt.state.draft.text.ends_with("Change nothing."));
    assert!(rt.state.flight.is_none() && rt.state.compare.compares.is_empty());
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Home));
}

#[test]
fn a_starter_needing_one_more_model_keeps_the_partial_pick() {
    // App.tsx:10144–10146 and :4908–4913: if defaults cannot fill two, the picker adds to the present selection.
    let mut rt = home();
    rt.update(|s, _| {
        s.settings_panel.agents.as_mut().unwrap().retain(|agent| agent.id == "codex");
        s.models = Default::default();
        s.models.insert("job170-choices".into(), vec![offer("codex", "gpt-6.1-sol")]);
        s.recent_route_keys.clear();
        s.compare.picks = vec![picked("codex", "gpt-6.1-sol")];
    });
    rt.frame(0.15);
    press(&mut rt, "starter-compare-plan", false);
    assert_eq!(routes(&rt), [("codex", "gpt-6.1-sol")]);
    assert_eq!(rt.state.compare.model_menu, Some(1), "the first pick is not the one the chooser should replace");
    assert_eq!(rt.state.draft.text, "Read the code first, change nothing, and plan how to: ");
    assert!(rt.state.flight.is_none() && rt.state.compare.compares.is_empty());
}

#[test]
fn a_starter_keeps_the_existing_pair_and_switches_to_work_without_sending() {
    // App.tsx:10135–10146: keep two already chosen and set Compare Changes from the pressed row only.
    let mut rt = home();
    rt.update(|s, _| {
        s.models.insert("job170-choices".into(), vec![
            offer("codex", "gpt-6.1-sol"), offer("opencode", "opencode/second")
        ]);
        s.compare.picks = vec![picked("codex", "chosen-a"), picked("codex", "chosen-b")];
    });
    rt.frame(0.15);
    press(&mut rt, "starter-compare-page", false);
    assert_eq!(routes(&rt), [("codex", "chosen-a"), ("codex", "chosen-b")]);
    assert!(rt.state.compare.changes);
    assert!(rt.state.compare.model_menu.is_none());
    assert!(rt.state.draft.text.ends_with("It is for: "));
    assert!(rt.state.flight.is_none() && rt.state.compare.compares.is_empty());
}
