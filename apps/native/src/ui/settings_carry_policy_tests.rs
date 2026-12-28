//! Drive the Settings mount, not just the policy row. All writes go to a fresh private fixture.
use super::*;
use locust_core::carry_on::{PlanRunsOut, parse_plan_runs_out};
use rune::{ElementInfo, Env, FontSmoothing, Runtime};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const SCREENS: &str = include_str!("../../../desktop/src/renderer/src/components/Screens.tsx");

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let index = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("locust-carry-policy-{}-{index}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }

    fn store(&self) -> crate::store::Store {
        crate::store::Store::new(self.0.join("native"), self.0.join("electron")).unwrap()
    }

    fn saved(&self) -> Option<PlanRunsOut> {
        let team = locust_core::people::team(&self.store()).unwrap();
        parse_plan_runs_out(&team["settings"]["planRunsOut"])
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn draw(s: &State, _: &mut Cx<State>) -> El {
    super::view(s, &Palette::new(s.appearance.unwrap_or(true)))
}

fn window(fixture: &Fixture, plan: Option<PlanRunsOut>, dark: bool, smoothing: FontSmoothing) -> Runtime<State> {
    let mut s = State::default();
    s.appearance = Some(dark);
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Runtimes);
    s.settings_panel.theme = if dark { ThemeChoice::Dark } else { ThemeChoice::Light };
    let store = fixture.store();
    locust_core::people::set_plan_runs_out(&store, plan.as_ref()).unwrap();
    s.data = Some(store);
    s.settings_panel.plan_runs_out = plan;
    s.settings_panel.carry_choices = vec!["claude".into(), "codex".into()];
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, draw, (1215.0, 4000.0), Env::new(dark, 1.0), fonts);
    rt.set_font_smoothing(smoothing);
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("not drawn: {key}"))
}

fn text_element(rt: &Runtime<State>, words: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("not drawn: {words}"))
}

fn push(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("cannot press {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn press(rt: &mut Runtime<State>, key: &str) {
    push(rt, key);
    rt.frame(1.0);
    crate::settings_panel::finish_io_test(&mut rt.state);
    rt.invalidate(); rt.frame(0.0);
}

fn selection(agent: &str, automatic: bool) -> PlanRunsOut {
    PlanRunsOut { runtime: agent.into(), model: None, automatic }
}

// a-provider-that-fails-first-is-carried-on.test.ts:94–103, the Settings half of “says why on the card and on the
// seam, and Settings says it covers both.” The already-named case in core/src/provider_carry_on_tests.rs checks
// the same words from source; this test checks what's actually drawn at the Settings mount.
#[test]
fn settings_shows_the_carry_policy_for_a_plan_limit_or_a_provider_error() {
    let f = Fixture::new();
    let rt = window(&f, None, true, FontSmoothing::Off);
    text_element(&rt, "When an agent cannot go on");
    let lede = "A run whose plan runs out, or whose provider fails before it does anything, stops where it is. Its card offers to carry the work on with the first AI agent that is ready, told what was done. Pick one here to choose which.";
    assert!(SCREENS.contains(lede));
    text_element(&rt, lede);
}

#[test]
fn pressing_more_opens_three_policy_rows_and_pressing_again_shuts_them() {
    let f = Fixture::new();
    let mut rt = window(&f, Some(selection("codex", true)), true, FontSmoothing::Off);
    const MORE: &str = "how-it-works-plan-runs-out";
    let ids = ["carry-policy-hand-off", "carry-policy-continue-elsewhere", "carry-policy-carry-on"];
    assert_eq!(element(&rt, MORE).expanded, Some(false));
    assert!(ids.iter().all(|id| rt.find(id).is_none()));
    press(&mut rt, MORE);
    assert_eq!(element(&rt, MORE).expanded, Some(true));
    let rows = ids.map(|id| element(&rt, id));
    for (i, words) in ["Hand off", "Continue elsewhere", "Carry on"].into_iter().enumerate() {
        let [_, y, _, h] = rows[i].rect;
        let label = text_element(&rt, words);
        assert!(label.rect[1] >= y && label.rect[1] + label.rect[3] <= y + h);
    }
    let last = text_element(&rt, "When a plan runs out, one press on the stopped run’s card carries the work on with the agent picked above, or, with Without asking on, it goes on by itself. Claude Code and Codex say when their plan runs out; an agent that does not say so is not carried on. The same goes for a sign-in that expired, a provider that is down or no network, but only when the run had not used a single tool yet, so nothing is done twice.");
    assert!(last.rect[1] > rows[1].rect[1]);
    assert!(rows.windows(2).all(|w| w[0].rect[1] + w[0].rect[3] <= w[1].rect[1]));
    press(&mut rt, MORE);
    assert_eq!(element(&rt, MORE).expanded, Some(false));
    assert!(ids.iter().all(|id| rt.find(id).is_none()));
}

#[test]
fn choosing_an_agent_keeps_the_automatic_policy_and_first_one_ready_clears_it() {
    let f = Fixture::new();
    let mut rt = window(&f, Some(selection("claude", true)), true, FontSmoothing::Off);
    press(&mut rt, "carry-on-choice-codex");
    assert_eq!(f.saved(), Some(selection("codex", true)));
    assert_eq!(rt.state.settings_panel.plan_runs_out, f.saved());
    press(&mut rt, "carry-on-first");
    assert_eq!(f.saved(), None);
    assert_eq!(rt.state.settings_panel.plan_runs_out, None);
    let switch = element(&rt, "carry-on-without-asking");
    assert_eq!(switch.role, "switch");
    assert!(!switch.focusable);
    text_element(&rt, "Pick an agent above first: Locust never moves your work on its own to an agent you did not choose.");
}

#[test]
fn without_asking_writes_the_selected_agents_policy_and_explains_each_state_inline() {
    let f = Fixture::new();
    let mut rt = window(&f, Some(selection("codex", false)), true, FontSmoothing::Off);
    text_element(&rt, "Off. The card waits for your press.");
    press(&mut rt, "carry-on-without-asking");
    assert_eq!(f.saved(), Some(selection("codex", true)));
    text_element(&rt, "On. Only for messages you send yourself, never a comparison, a routine or a reply between teammates.");
    press(&mut rt, "carry-on-without-asking");
    assert_eq!(f.saved(), Some(selection("codex", false)));
    text_element(&rt, "Off. The card waits for your press.");
}

#[test]
fn a_press_on_the_unredrawn_policy_cannot_select_a_missing_agent_or_toggle_a_new_pick() {
    let initial = selection("claude", false);
    let f = Fixture::new();
    let mut rt = window(&f, Some(initial.clone()), true, FontSmoothing::Off);
    let (x, y) = rt.find("carry-on-choice-codex").unwrap();
    rt.pointer_down(x, y);
    rt.state.settings_panel.carry_choices.retain(|id| id != "codex");
    rt.pointer_up(x, y);
    rt.frame(1.0);
    assert_eq!(f.saved(), Some(initial.clone()));
    assert_eq!(rt.state.settings_panel.plan_runs_out, f.saved());

    let f = Fixture::new();
    let mut rt = window(&f, Some(initial), true, FontSmoothing::Off);
    let (x, y) = rt.find("carry-on-without-asking").unwrap();
    rt.pointer_down(x, y);
    let replacement = selection("codex", false);
    set_plan(&mut rt.state, Some(replacement.clone()));
    rt.pointer_up(x, y);
    rt.frame(1.0);
    crate::settings_panel::finish_io_test(&mut rt.state);
    assert_eq!(f.saved(), Some(replacement));
    assert_eq!(rt.state.settings_panel.plan_runs_out, f.saved());
}

#[test]
fn carry_policy_radio_and_inline_subrow_measure_as_electrons_styles_in_both_smoothings() {
    // No renderer case for geometry: .lc-carryon and .lc-settingline--sub are the measuring sticks.
    let box_rule = CSS.split_once(".lc-carryon > .lc-button {").unwrap().1.split('}').next().unwrap();
    let h = box_rule.split_once("height: ").unwrap().1.split_once("px").unwrap().0.parse::<f32>().unwrap();
    let sub_rule = CSS.rsplit_once(".lc-settings__pane .lc-settingline--sub {").unwrap().1.split('}').next().unwrap();
    let mt = sub_rule.split_once("margin-top: ").unwrap().1.split_once("px").unwrap().0.parse::<f32>().unwrap();
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            let f = Fixture::new();
            let rt = window(&f, Some(selection("codex", false)), dark, smoothing);
            let first = element(&rt, "carry-on-first");
            let radio = element(&rt, "carry-on-choice-claude");
            assert_eq!(first.rect[3], h);
            assert_eq!(radio.rect[0] - first.rect[0] - first.rect[2], 4.0); // --lc-space-2
            let group = element(&rt, "carry-on-choices");
            let sub = element(&rt, "carry-on-without-asking-row");
            assert_eq!(sub.rect[1] - group.rect[1] - group.rect[3], mt);
            assert_eq!(sub.rect[0], group.rect[0]); // late rule removes left indent
        }
    }
}
