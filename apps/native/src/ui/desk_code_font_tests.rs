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
    assert_eq!(take_desk_settings(&mut state).unwrap().0.code_font, "paper");
}

#[test]
// The window's own poll applies a code face a paired browser wrote (main.rs `poll` ->
// `settings_panel::sync_code_font`): my lane check of job 35 removed that call and no test noticed.
fn the_windows_poll_applies_a_code_face_a_browser_wrote() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let mut state = State::default();
    // Set up already, so the poll installs no browser tools for the whole test process (the dot's flag, 29 Nov).
    state.browser.initialized = true;
    let read = json!({"codeFont": "paper"});
    *state.phone_anywhere_link.desk_settings.lock().unwrap() = Some((locust_core::workspace_settings::parse_settings(&read), read));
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

/// Presses a mounted control by its key.
fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    crate::settings_panel::finish_io_test(&mut rt.state);
    rt.invalidate(); rt.frame(0.0);
}

// case: keeps Plans, the look and what teammates remember
// case: sets none of Auto, reach, relay or the check command, nor a swarm it no longer has
// case: is laid over what is stored inside the store's own lock, not over a copy read before it
// case: is shown by the window the next time it is looked at
// case: is not undone by the window: each of the window's writes sends only the key it changes
#[test]
fn a_browser_turns_plans_off_and_the_window_shows_it_and_does_not_undo_it() {
    let root = Data(std::env::temp_dir().join(format!("locust-desk-settings-{}", locust_core::invariants::unique_nanos())));
    let store = locust_core::store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    locust_core::workspace_settings::write_settings(&store, &json!({"autoMode": false, "relay": false, "keepATodoList": true,
        "checkCommands": {"ws_0123456789abcdef": "npm test"}})).unwrap();
    let mut state = State::default();
    crate::scenes::team_scene(&mut state);
    state.demo = false;
    state.browser.initialized = true;
    state.data = Some(store.clone());
    state.settings_panel.settings = locust_core::workspace_settings::load(&store).unwrap();
    // Its waiting set is read by the window a frame later, not when the browser writes.
    let host = desk_host(&mut state, Arc::new(|| Some("Preview computer".into())));
    host.handle("browser", &[DeskAsk::Take { id: "take".into() }]);
    let change = |id: &str, change: serde_json::Value| host.handle("browser", &[DeskAsk::Call {
        id: id.into(), channel: "workspace-settings:change".into(), args: json!([change]).to_string(),
    }]);
    change("one", json!({"keepATodoList": false, "replySize": "large", "layout": "compact", "plush": true, "aboutYou": "Short answers.",
        "memoryMode": "ask", "autoMode": true, "askConnectors": true, "relay": true, "relayHopCap": 3, "swarm": true,
        "checkCommands": {"ws_0123456789abcdef": "rm -rf /"}, "planRunsOut": {"runtime": "claude", "automatic": true}}));
    // Another browser write before the window has looked: both are shown.
    change("two", json!({"newChatRoute": {"runtime": "opencode", "model": "opencode/deepseek-v4.1-flash-free", "mode": "ask"}}));
    let file = || locust_core::people::team(&store).unwrap()["settings"].clone();
    let kept = file();
    for (key, want) in [("keepATodoList", json!(false)), ("replySize", json!("large")), ("layout", json!("compact")), ("plush", json!(true)),
        ("aboutYou", json!("Short answers.")), ("memoryMode", json!("ask")), ("autoMode", json!(false)), ("askConnectors", json!(false)),
        ("relay", json!(false)), ("relayHopCap", json!(12)), ("checkCommands", json!({"ws_0123456789abcdef": "npm test"})),
        ("newChatRoute", json!({"runtime": "opencode", "model": "opencode/deepseek-v4.1-flash-free", "mode": "ask"}))] {
        assert_eq!(kept[key], want, "{key}");
    }
    assert!(kept.get("swarm").is_none() && kept.get("planRunsOut").is_none(), "{kept}");

    // The window writes a setting of its own before it has read the browser's: only that one key is written.
    crate::settings_panel::toggle_transcript_view(&mut state);
    crate::settings_panel::finish_io_test(&mut state);
    let now = file();
    assert_eq!(now["transcriptView"], "verbose");
    assert_eq!((&now["keepATodoList"], &now["replySize"], &now["aboutYou"]), (&json!(false), &json!("large"), &json!("Short answers.")));

    let mut rt = rune::Runtime::new(state, |_, _| rune::col(), (400.0, 300.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, tx| { crate::settings_panel::sync_code_font(s, tx); });
    let s = &rt.state;
    assert!(!s.settings_panel.settings.keep_a_todo_list && s.settings_panel.settings.plush);
    assert_eq!((s.settings_panel.settings.reply_size.as_str(), s.layout_pref.as_str()), ("large", "compact"));
    assert_eq!((s.people_panel.note.text.as_str(), s.people_panel.memory_mode.as_str()), ("Short answers.", "ask"));
}

/// A note the person is part-way through writing is theirs: a browser's change does not take it from under them.
#[test]
fn a_note_being_written_here_is_not_replaced_by_a_browsers() {
    let mut s = State::default();
    s.people_panel.team = json!({"teammates": [], "settings": {"aboutYou": "Old."}});
    s.people_panel.note = rune::TextEdit::new("Old. And more");
    crate::people_panel::settings_changed_elsewhere(&mut s, &json!({"aboutYou": "New."}));
    assert_eq!(s.people_panel.note.text, "Old. And more");
    s.people_panel.note = rune::TextEdit::new("New.");
    crate::people_panel::settings_changed_elsewhere(&mut s, &json!({"aboutYou": "Newer."}));
    assert_eq!(s.people_panel.note.text, "Newer.");
}

/// Each switch in Settings writes the one key it changes, over a file another window has changed meanwhile.
#[test]
fn every_switch_in_settings_writes_only_its_own_key() {
    for (page, key, name) in [
        (crate::settings_pages::SettingsPageId::Teammates, "settings-plans", "keepATodoList"),
        (crate::settings_pages::SettingsPageId::Teammates, "settings-own-skills", "claudeOwnSkills"),
        (crate::settings_pages::SettingsPageId::Teammates, "settings-auto-mode", "autoMode"),
        (crate::settings_pages::SettingsPageId::Appearance, "settings-reply-size-large", "replySize"),
        (crate::settings_pages::SettingsPageId::Appearance, "settings-boot-screen-off", "tube"),
    ] {
        let root = Data(std::env::temp_dir().join(format!("locust-desk-one-key-{}", locust_core::invariants::unique_nanos())));
        let store = locust_core::store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
        locust_core::workspace_settings::write_settings(&store, &json!({"metal": "gold"})).unwrap();
        let mut s = State::default();
        crate::scenes::team_scene(&mut s);
        s.demo = false;
        s.browser.initialized = true;
        s.data = Some(store.clone());
        s.settings_panel.settings = locust_core::workspace_settings::load(&store).unwrap();
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(page);
        let before = locust_core::workspace_settings::write_settings_read_back(&store, &json!({"metal": "chromatic", "accountOnChip": true})).unwrap().1;
        let mut rt = rune::Runtime::new(s, crate::view, (1240.0, 6000.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        press(&mut rt, key);
        let after = locust_core::people::team(&store).unwrap()["settings"].clone();
        let changed: Vec<&str> = after.as_object().unwrap().iter().filter(|(k, v)| before.get(k.as_str()) != Some(*v)).map(|(k, _)| k.as_str()).collect();
        assert_eq!(changed, [name], "{key}");
    }
}

#[test]
fn job225_paired_browser_cannot_select_or_clear_native_only_fonts() {
    let root=Data(std::env::temp_dir().join(format!("locust-reader-desk-{}",locust_core::invariants::unique_nanos())));
    let store=locust_core::store::Store::new(root.0.join("native"),root.0.join("electron")).unwrap();
    use locust_core::workspace_settings as prefs;
    prefs::write_native_font(&store,"replyFont","inter").unwrap();
    prefs::write_native_font(&store,"codeFont","jetbrains").unwrap();
    let mut s=State::default();s.data=Some(store.clone());
    let host=desk_host(&mut s,Arc::new(||Some("Fixture computer".into())));
    host.handle("browser",&[DeskAsk::Take{id:"take".into()}]);
    let call=|id:&str,args:serde_json::Value|host.handle("browser",&[DeskAsk::Call{id:id.into(),channel:"workspace-settings:change".into(),args:json!([args]).to_string()}]);
    // All the access checks are real. New local keys and values are not a browser setting.
    call("new",json!({"replyFont":"atkinson","codeFont":"atkinson","nativeCodeFont":"paper"}));
    let (saved,public)=take_desk_settings(&mut s).unwrap();
    assert_eq!((saved.reply_font.as_str(),saved.code_font.as_str()),("inter","jetbrains"));
    assert!(public.get("replyFont").is_none());
    assert_ne!(public["codeFont"],"jetbrains");
    call("old",json!({"codeFont":"paper","replySize":"large"}));
    let (saved,public)=take_desk_settings(&mut s).unwrap();
    assert_eq!((saved.reply_font.as_str(),saved.code_font.as_str()),("inter","jetbrains"));
    assert_eq!(public["codeFont"],"paper");
    // Nor can a browser reset something it didn't know existed by naming a new value.
    prefs::write_native_font(&store,"codeFont","paper").unwrap();
    call("unknown",json!({"codeFont":"jetbrains"}));
    assert_eq!(prefs::load(&store).unwrap().code_font,"paper");
}

#[test]
fn job253_window_poll_does_not_wait_for_a_browser_settings_writer() {
    use std::sync::mpsc;
    use std::time::Duration;

    #[inline(never)]
    fn mount() -> Box<rune::Runtime<State>> {
        let mut rt = Box::new(rune::Runtime::new(State::default(), |_, _| rune::col(), (400.0, 300.0), rune::Env::new(true, 1.0)));
        rt.frame(0.0);
        rt
    }
    let mut rt = mount();
    let pending = rt.state.phone_anywhere_link.desk_settings.clone();
    let (entered, holding) = mpsc::sync_channel(0);
    let (returned, poll_returned) = mpsc::sync_channel(1);
    let writer = std::thread::spawn(move || {
        // The real browser write holds this exact mutex across the checked teammates.json
        // write. Let that write finish only once the local window handled its next tick.
        let mut slot = pending.lock().unwrap();
        entered.send(()).unwrap();
        let responsive = poll_returned.recv_timeout(Duration::from_secs(3)).is_ok();
        let change = json!({"codeFont":"paper"});
        *slot = Some((locust_core::workspace_settings::parse_settings(&change),change));
        responsive
    });
    holding.recv().unwrap();
    rt.update(|s, tx| {crate::settings_panel::sync_code_font(s,tx);});
    let _ = returned.send(());
    assert!(writer.join().unwrap(), "the local window waited for the paired browser's disk write");
    rt.update(|s,tx| {crate::settings_panel::sync_code_font(s,tx);});
    assert_eq!(rt.state.settings_panel.settings.code_font,"paper","the next tick lands the receipt");
}
