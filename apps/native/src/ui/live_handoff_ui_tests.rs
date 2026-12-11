use super::*;
use rune::{Env, Runtime};

fn thread() -> Runtime<State> {
    let mut state = State::default();
    crate::scenes::thread_end_scene(&mut state);
    state.demo = false;
    state.engine = Some(Kind::Native);
    // The handoff assertions cover the running source, not process-wide runtime discovery.
    let mut installed = crate::remote_control_card::found_claude(true);
    installed.ready = true;
    installed.status = locust_core::agents::Probe::Ready;
    state.settings_panel.agents = Some(vec![installed]);
    let pane = state.ledger.as_mut().unwrap();
    pane.snapshot.running = true;
    pane.snapshot.turn_metas[0].run_id = None;
    let mut rt = Runtime::new(state, |s, _| crate::thread_view(s, &Palette::new(true)), (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn help(rt: &Runtime<State>) -> (Option<String>, bool) {
    let chip = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("model-chip")).expect("the drawn Composer model chip");
    (chip.help, chip.focusable)
}

fn publish_receipt(rt: &mut Runtime<State>, now: f64) {
    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.turn_metas[0].run_id = Some("run_native_receipt".into()));
    rt.frame(now);
}

fn click_chip(rt: &mut Runtime<State>, now: f64) {
    let (x, y) = rt.find("model-chip").unwrap();
    let previous = MODEL_REQUEST.with(|r| r.replace(Some(|_, _| {})));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(now);
    MODEL_REQUEST.with(|r| r.set(previous));
}

// case: offers a handoff only once the mission has a runId to address
// Electron: apps/desktop/src/renderer/src/status.test.ts:353–357, components/Composer.tsx:2963–3004.
#[test]
fn the_live_model_chip_waits_for_its_run_receipt_before_opening_the_handoff() {
    let mut rt = thread();
    assert!(!help(&rt).1, "the live route chip is disabled before the run receipt");
    click_chip(&mut rt, 0.04);
    assert!(rt.find("model-picker").is_none(), "the same real chip press cannot open the menu before a run id");
    publish_receipt(&mut rt, 0.1);
    assert!(help(&rt).1, "the run receipt enables the live route chip");
    click_chip(&mut rt, 0.2);
    assert!(rt.find("model-picker").is_some(), "the named run's real chip opens its menu");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("live-handoff-notice")));
    rt.update(|s, _| assert_eq!(s.handoff_menu.as_ref().unwrap().run, "run_native_receipt"));
}

// case: says why whenever the control cannot do its job
// Electron: apps/desktop/src/renderer/src/status.test.ts:372–378 and status.ts:583–594.
#[test]
fn the_real_chip_says_why_it_is_waiting_switching_or_available() {
    let mut rt = thread();
    assert_eq!(help(&rt), (Some("Waiting for it to start before it can be handed over".into()), false));
    publish_receipt(&mut rt, 0.1);
    assert_eq!(help(&rt), (Some("Hand this to another AI agent".into()), true));
    rt.update(|s, _| {
        let Availability::Available(source) = availability(s) else { panic!("active source") };
        s.handoff_source = Some(source);
        s.ledger.as_mut().unwrap().snapshot.running = false;
    });
    rt.frame(0.2);
    assert_eq!(help(&rt), (Some("Handing it over".into()), false), "switching outlives the stopped source while the successor is pending");
    rt.update(|s, _| s.handoff_source = None);
    rt.frame(0.3);
    assert_eq!(availability_from(&mut rt), Availability::Idle);
    assert!(!help(&rt).0.is_some_and(|tip| tip.contains("hand it over") || tip.contains("Handing it over")));

    // Composer.tsx:2991–2996 keeps the ordinary title first and adds the live reason on its own line.
    rt.update(|s, _| s.hover.set("model-chip-tip", true));
    rt.frame(0.4);
    let title = |rt: &Runtime<State>| rt.elements().into_iter()
        .find(|e| e.key.as_deref() == Some("model-chip-tip-tooltip"))
        .and_then(|e| e.label).expect("the drawn route tooltip");
    let ordinary = title(&rt);
    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.running = true);
    rt.frame(0.5);
    assert_eq!(title(&rt), format!("{ordinary}\nHand this to another AI agent"));
}

fn availability_from(rt: &mut Runtime<State>) -> Availability {
    let mut phase = Availability::Idle;
    rt.update(|s, _| phase = availability(s));
    phase
}
