//! The real route picker, the kept turn choice, and the CLI command it selects.
use super::*;
const FLASH: &str = "gemini-3.8-flash";

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let teammate = &s.teammates[0];
    let pick = &s.picks[LEDGER_TARGET];
    let current = s.models[LEDGER_TARGET].iter().find(|a| a.runtime == "antigravity");
    model_picker(s, &crate::look::controls::Look::new(cx.system_dark()), LEDGER_TARGET, teammate, current,
        &pick.model, pick.effort.as_deref(), false)
}

fn picker_state(model: &str) -> State {
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: LEDGER_TARGET.into(), name: "Antigravity".into(), role: String::new(), model: Some(model.into()),
        runtime: Some("antigravity".into()), account: None, busy: false, runs_in: "ask".into(), folder: None,
    });
    s.picks.insert(LEDGER_TARGET.into(), TurnPick { model: model.into(), effort: None, runtime: None, account: None });
    // Give another agent the same id, as a model gateway can. The mounted footer
    // must take its levels from the chosen agent, not the first model id it sees.
    let rows = r#"[{"runtime":"opencode","models":[{"id":"gemini-3.8-flash","name":"Flash","efforts":[]}]},
        {"runtime":"antigravity","models":[{"id":"gemini-3.8-flash","name":"Gemini 3.8 Flash","efforts":["low","medium","high"]},
            {"id":"gemini-pro-orchestrator-neon","name":"Gemini Pro (Orchestrator, Neon)","efforts":[]}]}]"#;
    s.models.insert(LEDGER_TARGET.into(), engine::parse_models(rows).unwrap());
    s
}

fn window(model: &str) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(picker_state(model), view, (600.0, 700.0), rune::Env::new(true,1.0));
    rt.frame(0.0);
    rt
}

#[test]
fn the_named_flash_model_has_three_stops_and_defaults_at_medium() {
    let rt = window(FLASH);
    assert_eq!(rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("effort-notch-"))).count(), 3);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Medium")));
}

// case: carries an app tier, or an id with its effort on the end, to a model and an effort; the effort chosen in the box wins
#[test]
fn the_effort_pressed_in_the_flash_picker_is_the_arg_for_the_next_run() {
    let mut rt = window(FLASH);
    let scale = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("effort-scale")).unwrap().rect;
    for (offset, level) in [(13.0,"low"),(scale[2]/2.0,"medium"),(scale[2]-13.0,"high")] {
        let (x,y) = (scale[0]+offset,scale[1]+scale[3]/2.0);
        rt.pointer_down(x,y);
        rt.pointer_up(x,y);
        rt.frame(1.0/60.0);
        let pick = &rt.state.picks[LEDGER_TARGET];
        assert_eq!(pick.effort.as_deref(), Some(level));
        assert_eq!(pick.model, FLASH);
        let argv = locust_core::runtime::antigravity::print_args(
            locust_core::approval::Mode::Ask, Some(&pick.model), pick.effort.as_deref(), None, &[], None
        );
        assert_eq!(argv, ["--output-format","stream-json","--input-format","stream-json","--model",FLASH,"--effort",level,"-p="]);
    }
}

// case: sends an Orchestrator model with no effort at all, even one left over from another model
#[test]
fn the_orchestrator_picker_draws_no_slider_and_its_cli_gets_no_effort() {
    let id = "gemini-pro-orchestrator-neon";
    assert!(window(id).find("effort-scale").is_none());
    let argv = locust_core::runtime::antigravity::print_args(
        locust_core::approval::Mode::Ask, Some(id), Some("high"), None, &[], None
    );
    assert_eq!(argv, ["--output-format","stream-json","--input-format","stream-json","--model",id,"-p="]);
}

#[test]
fn render_job75_agy_evidence() {
    let Ok(path) = std::env::var("JOB75_AGY_PNG") else { return };
    let theme = std::env::var("JOB75_AGY_THEME").unwrap_or_else(|_| "dark".into());
    let app = App::new(AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..AppSpec::new("Antigravity effort", (600.0, 620.0), || picker_state(FLASH), view)
    }).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(
        ["--snap",&path,"--crop","effort-panel","--scale","1","--at","0","--theme",&theme].map(str::to_owned).into()
    ));
}
