//! Settings' "Plans" switch ("keep a todo list") changes what a teammate is sent (round 34 Track A piece 3, row 50).
//! Electron at 3f8b2e0b2 still sends it: Screens.tsx:2908-2918 is the switch, App.tsx:9814 saves `keepATodoList`,
//! index.ts:3027 reads it for each run, and peer-exchange.ts:266-267 puts `todoSection()` in the brief
//! (workroom-briefing.ts:724) only when the switch is on and the runtime is one of RUNTIMES_THAT_KEEP_A_TODO_LIST,
//! `['codex', 'cursor', 'opencode']` (workroom-briefing.ts:631). Claude Code is never asked (workroom-briefing.ts:624).
use super::*;
use rune::{Env, Runtime};

/// workroom-briefing.ts:680, the todo section's first line.
const ASK: &str = "KEEP A TODO LIST for this work, using your own todo tool, and keep it current.";

fn view(s: &State, _: &mut Cx<State>) -> El {
    super::view(s, &Palette::new(true))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    crate::settings_panel::finish_io_test(&mut rt.state);
    rt.invalidate(); rt.frame(0.0);
}

/// What a teammate on `runtime` is sent for "Do the thing.", from the settings the window saved.
fn brief(store: &crate::store::Store, folder: &std::path::Path, runtime: &str) -> String {
    locust_core::people::turn_brief(store, "tm_wren", folder, "Do the thing.", None, Some(runtime), &[], 0).unwrap().0
}

#[test]
fn the_plans_switch_changes_whether_the_runtimes_with_a_todo_tool_are_asked_to_keep_one() {
    let root = std::env::temp_dir().join(format!("todo-switch-{}", locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    std::fs::create_dir_all(root.join("shop")).unwrap();
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    store
        .save_json("teammates.json", &serde_json::json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_wren", "name": "Wren", "role": "builder"}], "missionOwners": {}, "settings": {"keepATodoList": true}}))
        .unwrap();
    let folder = root.join("shop");
    let mut s = State::default();
    s.data = Some(store.clone());
    s.settings_panel.settings = locust_core::workspace_settings::load(&store).unwrap();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Teammates);
    let mut rt = Runtime::new(s, view, (1200.0, 4000.0), Env::new(true, 1.0));
    rt.frame(0.0);

    // On: the three with the tool are asked, once each; the rest never.
    for runtime in ["codex", "cursor", "opencode"] {
        assert_eq!(brief(&store, &folder, runtime).matches(ASK).count(), 1, "{runtime}, switch on");
    }
    for runtime in ["claude", "antigravity", "acp"] {
        assert!(!brief(&store, &folder, runtime).contains(ASK), "{runtime}, switch on");
    }
    // Off, from the window: nobody is asked.
    press(&mut rt, "settings-plans");
    assert!(!rt.state.settings_panel.settings.keep_a_todo_list);
    for runtime in ["codex", "cursor", "opencode", "claude"] {
        assert!(!brief(&store, &folder, runtime).contains(ASK), "{runtime}, switch off");
    }
    // On again: asked again.
    press(&mut rt, "settings-plans");
    assert_eq!(brief(&store, &folder, "codex").matches(ASK).count(), 1, "codex, switch on again");
    let _ = std::fs::remove_dir_all(&root);
}
