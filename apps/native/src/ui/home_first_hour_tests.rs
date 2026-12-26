use super::*;
use locust_core::agents::{Auth, Found, Probe};
use locust_core::engine::{ConversationRow, Model, Models};

const FREE: &str = "Use a free model";
/// Home's box is nobody's (App.tsx:740): the teammate in the team never lends it an agent.
const TARGET: &str = crate::LEDGER_TARGET;
const MODEL: &str = "opencode/example-free";

fn state(runtime: Option<&str>) -> State {
    let mut s = State::default();
    s.browser.initialized = true;
    s.scene_live_now_ms = Some(1_700_000_000_000);
    let ready = |id: &str, name: &str| Found {
        id: id.into(), display_name: name.into(), installed: true, ready: true,
        version: None, auth: Auth::NotApplicable, status: Probe::Ready, unsupported_note: None,
        through_cli: false, checking: false,
    };
    // `runtime` is what the box starts on: the first agent that is ready here.
    s.settings_panel.agents = Some(runtime.map(|id| ready(id, "Claude Code")).into_iter().chain([ready("opencode", "OpenCode")]).collect());
    s.teammates.push(Teammate {
        id: "launch-fixture".into(), name: "Mira".into(), role: "Code & Migrations".into(),
        runtime: runtime.map(str::to_owned), model: None, account: None, busy: false,
        runs_in: "ask".into(), folder: None,
    });
    s.models.insert(TARGET.into(), vec![Models {
        teammate: None, runtime: "opencode".into(), model: None, effort: None,
        models: vec![Model { id: MODEL.into(), name: "Example Free".into(), efforts: vec![] }],
    }]);
    crate::pages::show(&mut s, crate::pages::Page::Home);
    s
}

fn window(s: State, dark: bool, smoothing: rune::FontSmoothing) -> rune::Runtime<State> {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = rune::Runtime::with_text(s, crate::view, (1215.0, 1200.0), rune::Env::new(dark, 1.0), fonts);
    for _ in 0..8 { rt.frame(0.25); }
    rt
}

fn press(rt: &mut rune::Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

// Electron: a-first-hour-starts-plainly.test.ts:15–20; FirstLaunch.tsx:915,939–953;
// App.tsx:10119–10124. Press the real Home link in the app, not a fixture-only route setter.
// case: Home's free sentence has a button that puts the chat box on the free model
#[test]
fn the_first_hour_button_changes_this_home_box_to_the_free_model_without_sending() {
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut s = state(Some("claude"));
            s.draft.text = "Keep my draft".into();
            let mut rt = window(s, dark, smoothing);
            let intro = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("home-intro")).expect("Home mounts the first-hour sentence");
            assert_eq!(intro.text.as_deref(), Some("Your AI agents, on your own accounts. OpenCode works without one. Use a free model"));
            assert!(rt.accessibility_tree().nodes.iter().any(|(_, n)| n.label() == Some(FREE) && n.role() == rune::accesskit::Role::Button));
            let at = rt.find(FREE).expect("the real Home sentence mounts its button");
            press(&mut rt, at);
            let picked = rt.state.page_picks.get(&(crate::pages::Page::Home, TARGET.into())).expect("the button sets the Home composer pick");
            assert_eq!((picked.runtime.as_deref(), picked.model.as_str(), picked.effort.as_deref(), &picked.account),
                (Some("opencode"), MODEL, None, &Some(None)));
            let chip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("model-chip-name")).expect("the newly picked model appears in the actual composer");
            assert_eq!(chip.text.as_deref(), Some("Example"));
            assert!(rt.find("model-chip-free").is_some(), "the model is marked Free on the composer");
            assert_eq!(rt.state.draft.text, "Keep my draft");
            assert!(rt.state.picks.is_empty() && rt.state.flight.is_none() && !rt.state.sending.is_pending());
            assert!(rt.find(FREE).is_none(), "the button is absent once the composer already uses OpenCode");
        }
    }
}

#[test]
fn the_home_button_is_absent_when_open_code_is_the_unchosen_default() {
    // App.tsx:10122 uses the effective route, not merely the teammate's stored preference.
    let rt = window(state(None), true, rune::FontSmoothing::Off);
    assert_eq!(default_composer_runtime(&rt.state), "opencode");
    assert!(rt.find("home-intro").is_some());
    assert!(rt.find(FREE).is_none(), "OpenCode default already makes the action redundant");
}

#[test]
fn a_stale_free_press_cannot_change_a_home_box_after_its_first_hour_ended() {
    // FirstLaunch.tsx:915. Keep the drawn handle while the first listed conversation arrives.
    let mut rt = window(state(Some("claude")), true, rune::FontSmoothing::Off);
    let at = rt.find(FREE).expect("first hour draws the button");
    rt.update(|s, _| s.recent.push(ConversationRow {
        id: "mission_1".into(), teammate: TARGET.into(), title: "First turn".into(),
        started_by: "the person".into(), state: "completed".into(), updated: "2026-12-01T10:00:00Z".into(),
    }));
    press(&mut rt, at);
    assert!(rt.state.page_picks.is_empty(), "the obsolete first-hour button must not change the route");
    assert!(rt.find(FREE).is_none());
}
