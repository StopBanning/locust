use super::*;
use rune::{Env, Runtime};

fn opacity(rt: &Runtime<State>, key: &str) -> f32 {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .map_or(0.0, |e| e.opacity)
}

fn panes(s: &State, cx: &mut Cx<State>) -> El {
    el().w_full().h_full().child(pane(
        s,
        el().w_full().h_full().child(text(format!("{:?}", s.page))),
        cx,
    ))
}

// case: Motion review M9: the conversation fades first, Settings fades in after it, and the page stops drawing.
#[test]
fn page_switch_fades_in_turn_and_sleeps_within_130_ms() {
    let mut rt = Runtime::new(State::default(), panes, (1215.0, 800.0), Env::new(true, 1.0));
    let old = "page-pane-Conversation-0";
    let new = "page-pane-Settings-1";
    rt.frame(0.0);
    assert!(!rt.frame(0.0), "the first measured pane is already at rest");
    assert_eq!(opacity(&rt, old), 1.0);
    rt.update(|s, _| show(s, Page::Settings));
    rt.frame(0.0);
    assert_eq!(opacity(&rt, old), 1.0);
    assert_eq!(opacity(&rt, new), 0.0);
    let mut prior = (1.0, 0.0);
    let mut fading_in = false;
    for ms in (5..=130).step_by(5) {
        rt.frame(0.005);
        let frame = (opacity(&rt, old), opacity(&rt, new));
        assert!(frame.0 == 0.0 || frame.1 == 0.0, "{ms} ms: both pages painted {frame:?}");
        assert!(frame.0 <= prior.0 && frame.1 >= prior.1, "{ms} ms: backward fade {frame:?}");
        if ms == 5 {
            assert!((0.0..1.0).contains(&frame.0) && frame.0 > 0.0, "the old page fades, not a cut");
        }
        if ms < 40 {
            assert_eq!(frame.1, 0.0, "no entrance before the 40 ms handoff");
        } else if ms == 40 {
            assert_eq!(frame.0, 0.0, "the old pane is gone at the handoff");
        }
        fading_in |= frame.1 > 0.0 && frame.1 < 1.0;
        prior = frame;
    }
    assert!(fading_in, "the new page fades, not a cut");
    assert_eq!(prior, (0.0, 1.0));
    assert_eq!(rt.wake_deadline(), None);
    assert!(!rt.frame(0.005), "the finished fade must not request another frame");
}

// case: Motion review M9: opening Settings in the full window uses the staged fade.
#[test]
fn page_switch_uses_the_sequence_in_the_real_main_pane() {
    let mut state = State::default();
    crate::team_scene(&mut state);
    state.browser.initialized = true;
    let mut rt = Runtime::new(state, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let old = format!("page-pane-{:?}-{}", rt.state.page, rt.state.page_visit);
    let new = format!("page-pane-Settings-{}", rt.state.page_visit.wrapping_add(1));
    assert_eq!(opacity(&rt, &old), 1.0);
    let (x, y) = rt.find("sidebar-footer-settings").expect("Settings in the sidebar");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.page, Page::Settings);
    rt.frame(0.005);
    assert!(opacity(&rt, &old) > 0.0);
    assert_eq!(opacity(&rt, &new), 0.0);
    rt.frame(0.040);
    assert_eq!(opacity(&rt, &old), 0.0);
    let first_settings = opacity(&rt, &new);
    assert!(first_settings > 0.0);
    for key in ["settings-title", "settings-pane", "settings-page-heading"] {
        assert_eq!(opacity(&rt, key), first_settings, "{key} shares the pane's fade, not its own");
    }
    for _ in 0..17 { rt.frame(0.005); }
    for key in ["settings-title", "settings-pane", "settings-page-heading"] {
        assert_eq!(opacity(&rt, key), 1.0, "{key} is fully visible after 130 ms");
    }
}

// case: Motion review M9: a quick return must not paint two copies of a page.
#[test]
fn a_fast_return_does_not_revive_the_outgoing_pane() {
    let mut rt = Runtime::new(State::default(), panes, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, _| show(s, Page::Settings));
    rt.frame(0.0);
    rt.frame(0.005);
    rt.update(|s, _| show(s, Page::Conversation));
    rt.frame(0.0);
    assert_eq!(opacity(&rt, "page-pane-Conversation-2"), 0.0);
    assert_eq!(opacity(&rt, "page-pane-Settings-1"), 0.0);
    rt.frame(0.010);
    assert_eq!(opacity(&rt, "page-pane-Conversation-2"), 0.0);
}

// case: Motion review M9: Reduce Motion skips the fade and has no animation wake.
#[test]
fn reduced_motion_lands_the_new_page_without_a_fade_or_a_wake() {
    let mut rt = Runtime::new(State::default(), panes, (1215.0, 800.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    rt.update(|s, _| show(s, Page::Settings));
    rt.frame(0.0); // Paint the changed page once, even without animation.
    let words = |rt: &Runtime<State>| rt.elements().into_iter()
        .filter_map(|e| e.text.map(|t| (t.to_string(), e.opacity)))
        .collect::<Vec<_>>();
    assert_eq!(words(&rt), vec![("Settings".into(), 1.0)], "one new pane, fully painted");
    assert_eq!(rt.wake_deadline(), None);
    assert!(!rt.frame(0.005), "the instant page change leaves no animation frame");
    assert_eq!(words(&rt), vec![("Settings".into(), 1.0)]);
}
