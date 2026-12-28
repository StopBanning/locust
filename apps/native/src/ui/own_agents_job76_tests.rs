//! The ACP section is driven through Settings. Electron has no renderer test for these form details.
use super::*;

fn window_with(list: Option<serde_json::Value>) -> (Dirs, store::Store, Runtime<State>) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = loop {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("locust-job76-acp-{}-{id}", std::process::id()));
        match std::fs::create_dir(&root) {
            Ok(()) => break root,
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => panic!("could not create fixture: {err}"),
        }
    };
    std::fs::create_dir(root.join("electron")).unwrap();
    if let Some(list) = list {
        let save = root.join("electron").join(locust_core::acp_agents::ACP_AGENTS_FILE);
        std::fs::write(save, list.to_string()).unwrap();
    }
    let data = store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut state = State::default();
    state.data = Some(data.clone());
    state.browser.initialized = true;
    let mut rt = Runtime::new(state, crate::view, (1100.0, 2400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, _| {
        crate::settings_panel::open(s);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
        poll(s);
    });
    finish_frame(&mut rt);
    (Dirs(root), data, rt)
}

fn window() -> (Dirs, store::Store, Runtime<State>) {
    window_with(None)
}

fn finish_frame(rt: &mut Runtime<State>) {
    // Let the pane's ordinary entering animation reach its final frame on the runtime's test clock.
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    press_without_poll(rt, key);
    finish_frame(rt);
}

fn type_into(rt: &mut Runtime<State>, key: &str, words: &str) {
    click(rt, key);
    rt.paste(words);
    finish_frame(rt);
}


#[test]
fn acp_name_refuses_extra_text_without_discarding_the_suffix() {
    // AcpAgentsSettings.tsx:95–98, maxlength=40 in UTF-16 units.
    let (_dirs, _data, mut rt) = window();
    let name = format!("{}é", "a".repeat(39));
    type_into(&mut rt, "acp-agent-name", &name);
    rt.update(|s, _| s.own_agents.name.set_selection(0, 0));
    rt.paste("X");
    rt.frame(0.016);
    assert_eq!(rt.state.own_agents.name.text, name);
    rt.update(|s, _| s.own_agents.name.set_selection(39, 41));
    rt.paste("Z");
    rt.frame(0.016);
    // Chromium checks room before the edit: at 40 it removes the selection,
    // but a separate insertion is what can use the newly freed place.
    assert_eq!(rt.state.own_agents.name.text, "a".repeat(39));
    rt.paste("Z");
    rt.frame(0.016);
    assert_eq!(rt.state.own_agents.name.text, format!("{}Z", "a".repeat(39)));
}

#[test]
fn acp_command_counts_utf16_units_and_never_splits_a_character() {
    // AcpAgentsSettings.tsx:99–109, maxlength=1000 in UTF-16 units.
    let (_dirs, _data, mut rt) = window();
    let prefix = "x".repeat(999);
    type_into(&mut rt, "acp-agent-command", &prefix);
    rt.paste("🦀");
    rt.frame(0.016);
    assert_eq!(rt.state.own_agents.command_line.text, prefix);
    rt.paste("z");
    rt.frame(0.016);
    assert_eq!(rt.state.own_agents.command_line.text, format!("{prefix}z"));
    rt.paste("q");
    rt.frame(0.016);
    assert_eq!(rt.state.own_agents.command_line.text, format!("{prefix}z"));
}

#[test]
fn acp_more_shows_electrons_two_paragraphs_under_the_summary() {
    // Screens.tsx:1395–1401,2838–2851; shell.css:12462–12469,13126–13131.
    let (_dirs, _data, mut rt) = window();
    let key = "how-it-works-acp-agents";
    let open_key = "how-it-works-acp-agents-text";
    assert_eq!(drawn(&rt, key).label.as_deref(), Some("How it works"));
    assert!(rt.find(open_key).is_none());
    click(&mut rt, key);
    let opened = text_in(&rt, open_key);
    assert!(opened.contains("goose acp or qwen --acp"));
    assert!(opened.contains("runs the command directly, never through a shell."));
    click(&mut rt, key);
    assert!(rt.find(open_key).is_none());
}

#[test]
fn acp_drafts_are_local_to_the_mounted_section() {
    // AcpAgentsSettings.tsx:24–37, Screens.tsx:2831: React destroys the draft when this section unmounts.
    let (_dirs, _data, mut rt) = window();
    type_into(&mut rt, "acp-agent-name", "Draft name");
    type_into(&mut rt, "acp-agent-command", "draft command");
    rt.update(|s, _| {
        s.settings_panel.page = crate::settings_pages::SettingsPageId::from_str("models");
        poll(s);
        s.settings_panel.page = crate::settings_pages::SettingsPageId::from_str("runtimes");
        poll(s);
    });
    assert!(rt.state.own_agents.name.text.is_empty());
    assert!(rt.state.own_agents.command_line.text.is_empty());
}

fn press_without_poll(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

#[test]
fn acp_test_press_starts_the_check_without_needing_a_name() {
    // AcpAgentsSettings.tsx:111–125.
    let (dirs, _data, mut rt) = window();
    let missing = format!("\"{}\"", dirs.0.join("missing-agent").display());
    type_into(&mut rt, "acp-agent-command", &missing);
    press_without_poll(&mut rt, "acp-agent-test");
    assert!(rt.state.own_agents.busy);
    assert_eq!(rt.state.own_agents.said.as_ref().map(|(words, _)| words.as_str()), Some(TESTING));
}

#[test]
fn acp_add_press_checks_the_agent_before_it_can_be_kept() {
    // AcpAgentsSettings.tsx:73–92,127; real press, nonexistent command, never calls a live service.
    let (dirs, data, mut rt) = window();
    let missing = format!("\"{}\"", dirs.0.join("missing-agent").display());
    type_into(&mut rt, "acp-agent-name", "Missing");
    type_into(&mut rt, "acp-agent-command", &missing);
    press_without_poll(&mut rt, "acp-agent-add");
    assert!(rt.state.own_agents.busy);
    assert_eq!(rt.state.own_agents.said.as_ref().map(|(words, _)| words.as_str()), Some(TESTING));
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists());
}

#[test]
fn an_acp_remove_write_refusal_leaves_the_list_unchanged_and_says_why() {
    // AcpAgentsSettings.tsx:57–61 reloads only after the host wrote the removal successfully, and says nothing.
    let (_dirs, data, mut rt) = window_with(Some(goose()));
    let key = "acp-agent-remove-acp_goose";
    click(&mut rt, key);
    assert!(rt.state.own_agents.armed.is_some());
    // A directory where the file would be written refuses the atomic replacement. The old
    // row still matches the fallback list, so the press reaches the real store's refusal.
    let file = data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE);
    std::fs::create_dir_all(&file).unwrap();
    rt.update(|s, _| {
        s.own_agents.armed.as_mut().unwrap().1 -= Duration::from_secs(1);
    });
    click(&mut rt, key);
    assert!(rt.state.own_agents.armed.is_none());
    assert!(rt.state.own_agents.said.as_ref().is_some_and(|(why, good)| !why.is_empty() && !good));
    assert!(rt.find("acp-agent-acp_goose").is_some());
    assert!(file.is_dir());
}
