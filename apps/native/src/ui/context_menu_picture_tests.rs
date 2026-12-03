use super::*;

fn draw(scene: fn(&mut State), dark: bool) -> rune::Runtime<State> {
    let mut state = State::default();
    scene(&mut state);
    let mut window = rune::Runtime::new(state, crate::view, (1215.0, 800.0), rune::Env::new(dark, 1.0));
    for _ in 0..60 {
        window.frame(1.0 / 60.0);
    }
    window
}

fn element(window: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    window.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key)
}

#[test]
fn both_paired_pictures_draw_the_finished_claude_turns_open_context_menu() {
    let scenes = [
        ("context-menu", true),
        ("context-menu-light", false),
    ];
    for (name, dark) in scenes {
        let scene = LOCKED.iter().find(|(label, _)| *label == name).expect(name).1;
        let window = draw(scene, dark);
        assert_eq!(window.state.appearance, Some(dark));
        assert!(!window.state.ledger.as_ref().unwrap().snapshot.running);
        let menu = element(&window, "context-ring-menu");
        assert_eq!(menu.role, "menu");
        assert_eq!(menu.label.as_deref(), Some("Context"));
        assert_eq!(element(&window, "context-menu-reading").text.as_deref(), Some("Context: 118k of 400k used, 30%"));
        assert_eq!(element(&window, "context-estimate").text.as_deref(), Some("Estimated by Claude Code"));
        assert_eq!(element(&window, "context-category-0").text.as_deref(), Some("Messages"));
        assert_eq!(element(&window, "context-count-0").text.as_deref(), Some("75k"));
        assert_eq!(element(&window, "context-category-4").text.as_deref(), Some("Free space"));
        assert_eq!(element(&window, "compact-name").text.as_deref(), Some("Compact now"));
        assert!(window.find("auto-compact-section").is_none(), "the Electron twin has no dropdown");
    }
}

#[test]
fn the_rust_only_context_picture_shows_the_open_auto_compact_dropdown() {
    let window = draw(context_menu_compact_scene, true);
    element(&window, "context-ring-menu");
    assert_eq!(element(&window, "context-count-0").text.as_deref(), Some("75k"));
    let options: Vec<_> = window.elements().into_iter().filter(|e| !e.exiting && e.role == "option")
        .filter_map(|e| e.label).collect();
    assert_eq!(options, ["Auto (400K)", "400K", "300K", "100K"]);
    assert_eq!(element(&window, "auto-compact-until").text.as_deref(), Some("282K until auto-compact"));
}

#[test]
fn the_rust_only_context_scene_cannot_replace_a_paired_picture() {
    let twins = electron_scene_names(&electron_refs_script());
    for (name, reason) in UNLOCKED_SCENES {
        assert!(!reason.is_empty());
        assert!(!LOCKED.iter().any(|(scene, _)| scene == name));
        assert!(!twins.iter().any(|scene| scene == name));
    }
    for name in ["context-menu", "context-menu-light"] {
        assert!(twins.iter().any(|scene| scene == name), "{name} needs the Electron twin");
    }
}
