use super::*;
use locust_core::{approval::{Decision, Mode, Request}, approval_rules::RuleEffect, engine_api::EngineApi};
use std::{sync::{Arc, mpsc}, time::Duration};

struct Capture(mpsc::Sender<(native::Send, native::Origin)>);
impl EngineApi for Capture {
    fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
        Some(locust_core::engine_api::PresentationReads::from_local(self))
    }
    fn send(&self, send: native::Send, origin: native::Origin) -> Result<engine::Started, String> {
        self.0.send((send, origin)).unwrap();
        Err("The test stops here, at the app-to-engine boundary.".into())
    }
    fn stop(&self, _: &str) -> Result<String, String> { unreachable!() }
    fn owns(&self, _: &str) -> bool { false }
    fn running(&self) -> Vec<String> { vec![] }
    fn waiting(&self) -> Vec<Request> { vec![] }
    fn decide(&self, _: &str, _: Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
    fn save_rule_and_decide(&self, _: &Request, _: RuleEffect) -> Result<(), String> { unreachable!() }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
}

pub(super) fn home(dark: bool) -> State {
    let mut s = State::default();
    crate::home_panel::home_reference_scene(&mut s);
    // The reference Home has an explicit saved route; this helper also
    // supplies the otherwise identical new profile before that choice.
    s.saved_home_setup = None;
    s.appearance = Some(dark);
    s.demo = false;
    s.engine = Some(Kind::Native);
    s.browser.initialized = true;
    s.teammates[0].runs_in = "ask".into();
    s.teammates[0].model = Some("gpt-6.1-sol".into());
    s
}

// App.tsx:2381–2387,2414 initially; :5852–5869 sends the mode and route the box shows.
// :3880–3884 restores a saved unaddressed route. :8143–8153 is a
// DIFFERENT path, when a teammate was addressed and its own saved route applies.
#[test]
fn fresh_home_shows_and_sends_edit_and_account_default_without_erasing_an_explicit_pick() {
    const CHILD: &str = "LOCUST_TEST_JOB171_ROUTE_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = concat!(module_path!(), "::fresh_home_shows_and_sends_edit_and_account_default_without_erasing_an_explicit_pick");
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture"])
            .env(CHILD, "1").output().unwrap();
        assert!(result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
        return;
    }
    let (sender, receiver) = mpsc::channel();
    locust_core::engine_api::install(Arc::new(Capture(sender))).unwrap();
    for (explicit, saved, acp, expected_mode, expected_model) in [
        (false, false, false, Mode::AcceptEdits, "account-default"),
        (true, false, false, Mode::Ask, "gpt-6.1-sol"),
        (false, true, false, Mode::Ask, "synthetic-model"),
        (true, true, false, Mode::Ask, "gpt-6.1-sol"),
        (false, false, true, Mode::ApproveEach, "acp_fixture"),
    ] {
        let mut s = home(true);
        if saved {
            take_team_connectors(&mut s, serde_json::json!({ "settings": { "newChatRoute": {
                "runtime": "codex", "model": "synthetic-model", "mode": "ask", "effort": "high"
            }}}));
        }
        if explicit {
            pick_composer_mode(&mut s, "ask".into());
            pick_composer_model(&mut s, LEDGER_TARGET, TurnPick {
                runtime: Some("codex".into()), model: "gpt-6.1-sol".into(), effort: None, account: None,
            });
        }
        if acp {
            // On this fallback destination the model ID is the configured agent ID.
            // There is no provider default that can identify that agent (runtime/acp.rs:81–88).
            pick_composer_mode(&mut s, "approve-each".into());
            pick_composer_model(&mut s, LEDGER_TARGET, TurnPick {
                runtime: Some("acp".into()), model: "acp_fixture".into(), effort: None, account: None,
            });
        }
        s.draft.replace_text("Say hello.");
        let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0)));
        let (sans, mono) = crate::look::FAMILIES;
        rt.set_font_families(sans, mono);
        for t in [0.0, 0.16, 0.35] { rt.frame(t); }
        let all = rt.elements();
        let mode = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some("mode-chip")).unwrap();
        let model = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some("model-chip")).unwrap();
        if !acp {
            assert_eq!(mode.label.as_deref(), Some(if explicit || saved { "Mode: Ask" } else { "Mode: Edit" }));
            let label = model.label.as_deref().unwrap();
            if explicit { assert!(label.contains("GPT-6.1 Sol"), "{label}"); }
            else if saved { assert!(label.contains("Synthetic Model"), "{label}"); }
            else { assert_eq!(label, "Codex", "do not advertise a saved teammate model"); }
        }
        let reusable = group_settings_dialog::current_composer_route(&rt.state).expect("the visible route is usable");
        assert_eq!(reusable.model, expected_model);
        assert_eq!(reusable.mode, expected_mode.as_str());
        let (x, y) = rt.find("send").expect("send from the mounted fresh Home composer");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.5);
        let (sent, origin) = receiver.recv_timeout(Duration::from_secs(3)).expect("the real Send reached the engine boundary");
        assert!(sent.conversation.is_none());
        assert_eq!(sent.prompt, "Say hello.");
        assert_eq!(sent.model.as_deref(), Some(expected_model), "an added agent is picked for the turn like any other");
        if saved && !explicit {
            assert_eq!(sent.effort.as_deref(), Some("high"));
            assert_eq!(origin.account, Some(None), "an unaddressed saved route reads its own account");
        }
        if acp {
            assert_eq!(sent.teammate.runtime.as_deref(), Some("acp"));
            assert_eq!(sent.teammate.model.as_deref(), Some(expected_model));
        }
        assert_eq!(origin.mode, Some(expected_mode));
    }
}

// Electron App.tsx:3880–3884 reads the saved route for an unaddressed new chat.
// electron-refs.mjs:405,653–657 supplies Codec's saved route for "home".
// parity-compare.mjs:735 renders the public scene name, not "home-reference".
#[test]
fn the_named_home_scene_draws_the_saved_new_chat_model() {
    let mut s = State::default();
    let (_, init) = SCENES.iter().find(|(name, _)| *name == "home").expect("the parity scene");
    init(&mut s);
    let mut rt = Box::new(rune::Runtime::new(
        s, crate::view, (1215.0, 800.0), rune::Env::new(true, 1.0),
    ));
    for t in [0.0, 0.16, 0.35] { rt.frame(t); }
    let all = rt.elements();
    let model = all.iter().find(|el| !el.exiting && el.key.as_deref() == Some("model-chip"))
        .and_then(|el| el.label.as_deref()).expect("the Home model chip");
    assert_eq!(model, "GPT-6.1 Sol");
    assert_eq!(crate::group_settings_dialog::current_composer_route(&rt.state)
        .expect("the visible route is usable").model, "gpt-6.1-sol");
}

#[test]
fn the_models_list_starts_with_a_teammates_own_agent_only_when_it_has_one() {
    let mut s = State::default();
    let mate = |id: &str, runtime: Option<&str>| Teammate {
        id: id.into(), name: "Wren".into(), role: "Custom".into(), runtime: runtime.map(str::to_owned), model: None, account: None, busy: false, runs_in: "ask".into(), folder: None,
    };
    s.teammates = vec![mate("tm_new", None), mate("tm_wren", Some("codex"))];
    assert_eq!(models_start_with(&s, "tm_wren").as_deref(), Some("tm_wren"));
    assert_eq!(models_start_with(&s, "tm_new"), None, "it has no agent of its own to ask first");
    assert_eq!(models_start_with(&s, LEDGER_TARGET), None);
    assert_eq!(models_start_with(&s, CARRY_TARGET), None);
}

// App.tsx:4916, RoutePicker.tsx: a chat not started yet may start on any agent; a started one goes on with its own.
#[test]
fn the_models_list_on_home_has_every_agents_models() {
    let mut s = home(true);
    let agent = |runtime: &str, id: &str, name: &str| engine::Models {
        teammate: None, runtime: runtime.into(), model: None, effort: None,
        models: vec![engine::Model { id: id.into(), name: name.into(), efforts: vec![] }],
    };
    s.models.insert(LEDGER_TARGET.into(), vec![agent("codex", "gpt-6.1-sol", "GPT-6.1 Sol"), agent("claude", "sonnet", "Sonnet")]);
    s.model_menu = Some(LEDGER_TARGET.into());
    let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0)));
    for t in [0.0, 0.16, 0.35] { rt.frame(t); }
    for key in ["model-codex-gpt-6.1-sol", "model-claude-sonnet"] {
        assert!(rt.find(key).is_some(), "{key} is not on Home's list");
    }
}

// App.tsx:10018–10078: with nobody picked, New conversation goes to Home. Each box keeps its own words on the way: the
// boxes are swapped once, or Home's words end up under the conversation just left.
#[test]
fn a_new_conversation_with_nobody_picked_keeps_the_words_of_both_boxes() {
    let mut s = State::default();
    crate::ledger_live_scene(&mut s);
    s.demo = false;
    s.teammates.clear();
    crate::pages::show_without_draft(&mut s, crate::pages::Page::Home);
    let home_key = conversation_draft_key(&s);
    crate::pages::show_without_draft(&mut s, crate::pages::Page::Conversation);
    let left_key = conversation_draft_key(&s);
    assert!(home_key.is_some() && left_key.is_some() && home_key != left_key, "{home_key:?} {left_key:?}");
    s.draft.replace_text("For Home.");
    crate::composer_wiring::switch_draft_box(&mut s, home_key.clone(), left_key.clone());
    s.draft.replace_text("For this conversation.");

    fresh_conversation(&mut s);
    assert!(crate::pages::is(&s, crate::pages::Page::Home));
    assert_eq!(s.draft.text, "For Home.");
    crate::composer_wiring::switch_draft_box(&mut s, home_key, left_key);
    assert_eq!(s.draft.text, "For this conversation.");
}
