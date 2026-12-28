//! AcpAgentsSettings.tsx:33–44, 57–68, 71–92 and 111–130. The Electron component has no
//! renderer tests for these presses; the store cases are named in core/src/acp_agents_tests.rs.
use super::*;

/// Use the hit target from the last frame. Apply a state change between pointer down and up,
/// without pumping the window. A disabled or replaced control in the next frame is not the guard.
fn press_before_next_frame(rt: &mut Runtime<State>, key: &str, change: impl FnOnce(&mut State)) {
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_down(x, y);
    rt.update(|s, _| change(s));
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

#[test]
fn test_a_stale_press_cannot_start_a_second_agent_while_one_is_busy() {
    let (_dirs, data, mut rt) = window(None);
    type_into(&mut rt, "acp-agent-command", "not-an-agent-fixture");
    press_before_next_frame(&mut rt, "acp-agent-test", |s| s.own_agents.busy = true);
    assert!(rt.state.own_agents.said.is_none());
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists());
}

#[test]
fn stale_add_cannot_save_an_agent_while_one_is_busy() {
    let (_dirs, data, mut rt) = window(None);
    type_into(&mut rt, "acp-agent-name", "Goose");
    type_into(&mut rt, "acp-agent-command", "not-an-agent-fixture");
    press_before_next_frame(&mut rt, "acp-agent-add", |s| s.own_agents.busy = true);
    assert!(rt.state.own_agents.said.is_none());
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists());
}

#[test]
fn an_old_remove_press_cannot_remove_the_agent_that_replaced_its_row() {
    let (_dirs, data, mut rt) = window(Some(goose()));
    let key = "acp-agent-remove-acp_goose";
    click(&mut rt, key);
    assert!(text_in(&rt, "acp-agent-acp_goose").contains("Remove Goose?"));
    press_before_next_frame(&mut rt, key, |s| {
        s.own_agents.armed.as_mut().unwrap().1 -= Duration::from_secs(1);
        s.own_agents.agents.as_mut().unwrap()[0].name = "New Goose".to_owned();
    });
    assert!(rt.state.own_agents.armed.is_none());
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists());
    assert!(text_in(&rt, "acp-agent-acp_goose").contains("New Goose"));
}

#[test]
fn a_confirm_press_does_not_remove_a_saved_agent_replaced_since_the_list_was_read() {
    let (_dirs, data, mut rt) = window(Some(goose()));
    let key = "acp-agent-remove-acp_goose";
    click(&mut rt, key);
    let file = data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE);
    let mut changed = goose();
    changed["agents"][0]["name"] = serde_json::json!("New Goose");
    std::fs::write(&file, changed.to_string()).unwrap();
    press_before_next_frame(&mut rt, key, |s| {
        s.own_agents.armed.as_mut().unwrap().1 -= Duration::from_secs(1);
    });
    let kept = locust_core::acp_agents::read_saved_agents(data.root());
    assert_eq!(kept.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["New Goose", "Kimi"]);
    assert!(rt.state.own_agents.armed.is_none());
}

#[test]
fn leaving_the_agent_page_cancels_its_armed_remove() {
    let (_dirs, data, mut rt) = window(Some(goose()));
    let key = "acp-agent-remove-acp_goose";
    click(&mut rt, key);
    assert!(rt.state.own_agents.armed.is_some());
    rt.update(|s, _| s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Appearance));
    rt.update(|s, _| { poll(s); });
    assert!(rt.state.own_agents.armed.is_none());
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists());
}

#[test]
fn the_replacement_agent_requires_its_own_confirmation_even_after_redraw() {
    let (_dirs, data, mut rt) = window(Some(goose()));
    let key = "acp-agent-remove-acp_goose";
    click(&mut rt, key);
    let file = data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE);
    let mut changed = goose();
    changed["agents"][0]["name"] = serde_json::json!("New Goose");
    std::fs::write(&file, changed.to_string()).unwrap();
    rt.update(|s, _| {
        s.own_agents.armed.as_mut().unwrap().1 -= Duration::from_secs(1);
        s.own_agents.agents.as_mut().unwrap()[0].name = "New Goose".to_owned();
    });
    rt.frame(0.016);
    assert!(!text_in(&rt, "acp-agent-acp_goose").contains("Remove New Goose?"));
    click(&mut rt, key);
    assert!(text_in(&rt, "acp-agent-acp_goose").contains("Remove New Goose?"));
    assert_eq!(locust_core::acp_agents::read_saved_agents(data.root()).len(), 2);
}

#[test]
fn old_agent_controls_cannot_act_after_leaving_their_settings_page() {
    let (_dirs, data, mut rt) = window(Some(goose()));
    type_into(&mut rt, "acp-agent-name", "New");

    type_into(&mut rt, "acp-agent-command", "not-an-agent-fixture");
    for key in ["acp-agent-test", "acp-agent-add"] {
        press_before_next_frame(&mut rt, key, |s| {
            s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Appearance);
        });
        assert!(!rt.state.own_agents.busy);
        assert!(rt.state.own_agents.said.is_none());
        rt.update(|s, _| s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes));
        rt.frame(0.016);
    }

    let key = "acp-agent-remove-acp_goose";
    click(&mut rt, key);
    press_before_next_frame(&mut rt, key, |s| {
        s.own_agents.armed.as_mut().unwrap().1 -= Duration::from_secs(1);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Appearance);
    });
    assert!(rt.state.own_agents.armed.is_none());
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists());
}

#[test]
fn the_agent_controls_work_from_search_and_a_hidden_section_cannot_act() {
    let (_dirs, data, mut rt) = window(Some(goose()));
    let key = "acp-agent-remove-acp_goose";
    rt.update(|s, _| {
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Appearance);
        s.settings_panel.search.replace_text("Your own agents".to_owned());
    });
    rt.frame(0.016);
    click(&mut rt, key);
    assert!(text_in(&rt, "acp-agent-acp_goose").contains("Remove Goose?"));
    press_before_next_frame(&mut rt, key, |s| {
        s.own_agents.armed.as_mut().unwrap().1 -= Duration::from_secs(1);
        // A search draws the whole page (Screens.tsx:2831, `shownPage === 'runtimes'` alone), so the section goes only
        // when the search moves the pane to another page: "trash" is Privacy's (settingsPages.ts:150).
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
        s.settings_panel.search.replace_text("trash".to_owned());
    });
    assert!(rt.state.own_agents.armed.is_none());
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists());
}

#[test]
fn job256_s4_the_remove_writer_checks_the_exact_row_after_the_last_read() {
    let (_dirs, data, rt) = window(Some(goose()));
    let mut rt = Box::new(rt);
    let key = "acp-agent-remove-acp_goose";
    click(&mut rt, key);
    let file = data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE);
    let mut changed = goose();
    changed["agents"][0]["name"] = serde_json::json!("New Goose");
    rt.state.own_agents.before_remove_for_test = Some(Box::new(move || {
        // A completed save of the other window's replacement, only in this synthetic profile.
        std::fs::write(file, changed.to_string()).unwrap();
    }));
    press_before_next_frame(&mut rt, key, |s| {
        s.own_agents.armed.as_mut().unwrap().1 -= Duration::from_secs(1);
    });
    let kept = locust_core::acp_agents::read_saved_agents(data.root());
    assert_eq!(kept.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["New Goose", "Kimi"]);
    assert!(rt.state.own_agents.armed.is_none());
}
