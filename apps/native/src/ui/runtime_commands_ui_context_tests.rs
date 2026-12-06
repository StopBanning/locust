use super::*;

fn window(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, crate::view, (1215.0, 900.0), rune::Env::new(true, 1.0));
    for _ in 0..25 {
        rt.frame(0.016);
    }
    rt
}

fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key)
}

// case: Claude Code rail: the dropdown remains available when token usage is unavailable
#[test]
fn the_dropdown_remains_available_when_token_usage_is_unavailable() {
    let mut s = State::default();
    crate::scenes::context_menu_compact_scene(&mut s);
    s.ledger.as_mut().unwrap().snapshot.context = None;
    s.runtime_commands.compact_choice.as_mut().unwrap().reading = None;
    s.runtime_commands.breakdown = None;
    s.runtime_commands.ring_open = false;
    let mut rt = window(s);
    let (x, y) = rt.find("context-ring").expect("the context button with no usage reading");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..25 {
        rt.frame(0.016);
    }
    assert_eq!(element(&rt, "context-menu-reading").text.as_deref(), Some("Context usage unavailable"));
    assert_eq!(element(&rt, "auto-compact-select").role, "combobox");
    assert!(rt.find("auto-compact-until").is_none());
}

// case: Claude Code rail: Auto is recommended and the selected level is marked
#[test]
fn auto_is_recommended_and_the_selected_level_is_marked() {
    let mut s = State::default();
    crate::scenes::context_menu_compact_scene(&mut s);
    let rt = window(s);
    assert_eq!(element(&rt, "auto-compact-recommended").text.as_deref(), Some("Recommended"));
    assert_eq!(element(&rt, "auto-compact-option-0").label.as_deref(), Some("Auto (400K)"));
    assert_eq!(element(&rt, "auto-compact-note").text.as_deref(),
        Some("Lower uses less of your limit. Claude summarizes older messages sooner."));
    fn find_checked(node: &serde_json::Value) -> bool {
        if node["key"] == "auto-compact-option-0" {
            return node["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "checked"));
        }
        node["children"].as_array().is_some_and(|children| children.iter().any(find_checked))
    }
    assert!(find_checked(&rt.accessibility_json()));
}
