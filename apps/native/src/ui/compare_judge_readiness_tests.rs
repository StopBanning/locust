use super::*;
use crate::working_spark::working_spark_tests::benchmark;
use rune::{Env, Runtime};

const JUDGE: &str = "compare-ask-judge";
const COMPARE: &str = "cmp_origin";
const POINTS_HELP: &str = "Write the points they vote on first";

fn state(choices: usize, three: bool, points: &str) -> State {
    let mut s = benchmark(false, false);
    s.compare.compares[0].judge = None;
    s.compare.three_judges = three;
    for mission in ["cmp_origin_a", "cmp_origin_b"] {
        s.compare.snapshots.get_mut(mission).unwrap().items.push(ledger::Item::Assistant {
            item_id: mission.into(),
            text: "A finished answer.".into(),
            r#final: true,
        });
    }
    s.models.insert("opencode".into(), vec![engine::Models {
        teammate: None,
        runtime: "opencode".into(),
        model: None,
        effort: None,
        models: (0..choices).map(|i| engine::Model {
            id: format!("opencode/judge-{i}"),
            name: format!("Judge {i}"),
            efforts: vec![],
        }).collect(),
    }]);
    s.compare.criteria.entry(COMPARE.into()).or_default().replace_text(points);
    s
}

fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1280.0, 2000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.05);
    rt
}

fn judge(rt: &Runtime<State>) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(JUDGE))
        .expect("Judge mounts below the two finished answers")
}

fn assert_disabled(rt: &Runtime<State>, label: &str, help: Option<&str>) {
    let b = judge(rt);
    assert_eq!(b.label.as_deref(), Some(label));
    assert!(!b.focusable, "{label} has the disabled button's keyboard behavior");
    assert_eq!(b.help.as_deref(), help);
    let disabled_css = include_str!("../../../desktop/src/renderer/src/shell.css")
        .split_once(".lc-button:disabled {").unwrap().1.split_once('}').unwrap().0;
    let opacity: f32 = disabled_css.split_once("opacity:").unwrap().1.split_once(';').unwrap().0.trim().parse().unwrap();
    assert!((b.opacity - opacity).abs() < 0.01, "Judge dims as one disabled control");
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:715,737,759 — three judges wait for written points.
#[test]
fn job181_a45_three_judges_wait_for_written_points_and_explain_why() {
    let mut rt = window(state(3, true, " \r\n\t\u{feff} "));
    assert_disabled(&rt, "Judge", Some(POINTS_HELP));
    let criterion = rt.find("compare-judge-criteria").expect("points field");
    rt.pointer_down(criterion.0, criterion.1);
    rt.pointer_up(criterion.0, criterion.1);
    rt.paste("Names the assumptions.");
    rt.frame(0.05);
    rt.settle_all();
    rt.frame(0.05);
    let b = judge(&rt);
    assert!(b.focusable, "typing a point releases the gate");
    assert_eq!(b.help, None);
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:711–715,737,759 — enough distinct judges must still be offered.
#[test]
fn job181_a45_three_judges_disable_if_a_choice_disappears() {
    let mut rt = window(state(3, true, "Names the assumptions."));
    assert!(judge(&rt).focusable);
    rt.update(|s, _| s.models.get_mut("opencode").unwrap()[0].models.truncate(2));
    rt.frame(0.05);
    rt.settle_all();
    rt.frame(0.05);
    assert_disabled(&rt, "Judge", None);
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:713,737,759 — single Judge needs a model, not criteria.
#[test]
fn job181_a45_single_judge_requires_a_model_but_no_points() {
    let mut rt = window(state(0, false, ""));
    assert_disabled(&rt, "Judge", None);
    rt.update(|s, _| s.models.get_mut("opencode").unwrap()[0].models.push(engine::Model {
        id: "opencode/judge-0".into(),
        name: "Judge 0".into(),
        efforts: vec![],
    }));
    rt.frame(0.05);
    rt.settle_all();
    rt.frame(0.05);
    let b = judge(&rt);
    assert!(b.focusable, "the one judge can still draft its own points");
    assert_eq!(b.help, None);
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:720–737,759–760 — a draft in flight disables Judge without saying Asking.
#[test]
fn job181_a45_drafting_disables_its_own_judge_even_after_the_person_types() {
    let mut s = state(3, true, "Names the assumptions.");
    s.compare.drafting = true;
    s.compare.draft_compare_id = Some(COMPARE.into());
    let mut rt = window(s);
    assert_disabled(&rt, "Judge", None);
    rt.update(|s, _| s.compare.draft_compare_id = Some("cmp_rerun".into()));
    rt.frame(0.05);
    rt.settle_all();
    rt.frame(0.05);
    assert!(judge(&rt).focusable, "another comparison's drafting does not disable this Judge");
}

#[test]
fn job234_ask_a_judge_has_the_real_input_height_and_row_gaps() {
    let mut rt=Box::new(window(state(3,false,"")));
    let elements=rt.elements();
    let get=|key:&str|elements.iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap();
    let picker=get("compare-judge-model");
    let criteria=get("compare-judge-criteria");
    let judge=get(JUDGE);
    let note=get("compare-judge-note");
    let same=|a:f32,b:f32|assert!((a-b).abs()<0.6,"{a} != {b}");
    same(picker.rect[3],34.0);
    same(criteria.rect[3],34.0);
    same(judge.rect[3],30.0);
    same(judge.rect[1],criteria.rect[1]);
    same(picker.rect[1],criteria.rect[1]);
    same(criteria.rect[0]-picker.rect[0]-picker.rect[2],4.0);
    same(judge.rect[0]-criteria.rect[0]-criteria.rect[2],4.0);
    same(note.rect[1]-criteria.rect[1]-criteria.rect[3],4.0);
    let l=crate::look::controls::Look::new(true);
    assert_eq!(picker.fill,l.c("bg-raised"));
    assert_eq!(picker.border,l.c("border-card"));
    assert_eq!(criteria.fill,l.c("bg-raised"));
    assert_eq!(criteria.border,l.c("border-card"));
    same(picker.radius,l.t.px("radius-button"));
    same(criteria.radius,l.t.px("radius-button"));
    rt.update(|s,_|s.compare.criteria.get_mut(COMPARE).unwrap().replace_text("First point\nSecond point\nThird point"));
    rt.frame(0.0);rt.settle_all();rt.frame(0.0);
    let elements=rt.elements();
    let get=|key:&str|elements.iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap();
    let criteria=get("compare-judge-criteria");
    assert!(criteria.rect[3]>34.0);
    same(get(JUDGE).rect[1],criteria.rect[1]);
    same(get("compare-judge-model").rect[1],criteria.rect[1]);
}
