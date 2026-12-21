use super::*;
use locust_core::desk_host::DeskAsk;
use serde_json::json;
use std::path::PathBuf;

struct Data(PathBuf);
impl Drop for Data {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

#[test]
// case: apps/desktop/src/main/the-code-font-can-be-paper-mono.test.ts:61
// case: may be changed from a browser, like the reply size: it grants nothing
fn a_browser_changes_the_code_face_without_changing_what_agents_may_do() {
    let root = Data(std::env::temp_dir().join(format!("locust-desk-codefont-{}", std::process::id())));
    let store = locust_core::store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    locust_core::workspace_settings::write_settings(&store, &json!({"autoMode": false, "askConnectors": true})).unwrap();
    let mut state = State::default();
    state.data = Some(store.clone());
    let host = desk_host(&mut state, Arc::new(|| Some("Preview computer".into())));
    // A known but not active device cannot write it.
    let ask = DeskAsk::Call {
        id: "font".into(),
        channel: "workspace-settings:change".into(),
        args: json!([{"codeFont":"paper", "autoMode":true, "askConnectors":false}]).to_string(),
    };
    host.handle("browser", &[ask.clone()]);
    assert_eq!(locust_core::workspace_settings::startup_code_font(Some(&store)), "geist");

    host.handle("browser", &[DeskAsk::Take { id: "take".into() }]);
    host.handle("browser", &[ask]);
    let saved = locust_core::workspace_settings::load(&store).unwrap();
    assert_eq!(saved.code_font, "paper");
    assert!(!saved.auto_mode && saved.ask_connectors);
    assert_eq!(take_desk_code_font(&mut state).as_deref(), Some("paper"));
}

#[test]
// The window's own poll applies a code face a paired browser wrote (main.rs `poll` ->
// `settings_panel::sync_code_font`): my lane check of job 35 removed that call and no test noticed.
fn the_windows_poll_applies_a_code_face_a_browser_wrote() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let mut state = State::default();
    // Set up already, so the poll installs no browser tools for the whole test process (the dot's flag, 29 Nov).
    state.browser.initialized = true;
    *state.phone_anywhere_link.desk_code_font.lock().unwrap() = Some("paper".into());
    let mut rt = rune::Runtime::new(state, |_, _| rune::col(), (400.0, 300.0), rune::Env::new(true, 1.0));
    rt.set_font_families("Figtree", "Geist Mono"); // as the app starts on Geist Mono
    rt.frame(0.0);
    assert_eq!(rt.font_families(), ("Figtree", "Geist Mono"));
    rt.update(|s, tx| {
        crate::poll(s, 0.0, tx);
    });
    rt.frame(0.016);
    assert_eq!(rt.font_families(), ("Figtree, Geist", "Paper Mono, Geist Mono"), "the poll applied the browser's code face");
    assert_eq!(rt.state.settings_panel.settings.code_font, "paper");
}
