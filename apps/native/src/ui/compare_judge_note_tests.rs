use super::*;
use crate::working_spark::working_spark_tests::benchmark;
use rune::{Env, Runtime};

const ACTION: &str = "compare-judge-three-toggle";
const NOTE: &str = "compare-judge-note";
const ASK: &str = "Ask three judges to vote";

fn window(model_count: usize) -> Runtime<State> {
    let mut s = benchmark(false, false);
    s.compare.compares[0].judge = None;
    let id = s.compare.active_id.clone().unwrap();
    s.compare.criteria.entry(id).or_default().replace_text("Names the assumptions.");
    for mission in ["cmp_origin_a", "cmp_origin_b"] {
        s.compare.snapshots.get_mut(mission).unwrap().items.push(ledger::Item::Assistant {
            item_id: mission.into(), text: "A finished answer.".into(), r#final: true,
        });
    }
    s.models.insert("opencode".into(), vec![engine::Models {
        teammate: None, runtime: "opencode".into(), model: None, effort: None,
        models: (0..model_count).map(|i| engine::Model {
            id: format!("opencode/judge-{i}"), name: format!("Judge {i}"), efforts: vec![],
        }).collect(),
    }]);
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1219.0, 1800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    rt.frame(0.05);
    rt.settle_all();
    rt.frame(0.05);
}

fn press(rt: &mut Runtime<State>, at: (f32, f32)) {
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    settle(rt);
}

fn note(rt: &Runtime<State>) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(NOTE))
        .expect("the comparison shows one prose note containing its trailing Ask action")
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:770–779 and shell.css:4029–4037,14555–14559.
#[test]
fn job182_a44_ask_three_is_the_trailing_hit_in_the_judges_note() {
    let mut rt = window(3);
    let drawn = note(&rt);
    let prose = drawn.text.as_deref().unwrap();
    assert!(prose.starts_with("It reads the answers"));
    assert!(prose.ends_with(&format!(" End a point with ×2 to count it twice. {ASK}")), "{prose:?}");
    let look = crate::look::controls::Look::new(true);
    assert_eq!(drawn.text_color, Some(look.c("text-muted")));
    assert_eq!(drawn.border_width, 0.0);
    let link = rt.find(ACTION).expect("the inline action has a hit target");
    assert!(link.0 >= drawn.rect[0] && link.0 < drawn.rect[0] + drawn.rect[2]);
    assert!(link.1 > drawn.rect[1] && link.1 < drawn.rect[1] + drawn.rect[3]);
    let leading_word = (drawn.rect[0] + rune::text::advance("It", type_::LABEL) / 2.0, drawn.rect[1] + type_::LABEL.size / 2.0);
    press(&mut rt, leading_word);
    assert!(!rt.state.compare.three_judges, "plain prose does not act as a button");
    press(&mut rt, link);
    assert!(rt.state.compare.three_judges, "the inline action only changes panel mode");
    assert!(!note(&rt).text.unwrap().contains(ASK));
    let return_button = rt.find(ACTION).expect("One judge replaces the Ask action");
    press(&mut rt, return_button);
    assert!(!rt.state.compare.three_judges);
    assert!(note(&rt).text.unwrap().ends_with(ASK));
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:775–779 — offer a panel only when three choices are available.
#[test]
fn job182_a44_note_leaves_out_ask_three_when_only_two_models_are_offered() {
    let mut rt = window(2);
    assert!(!note(&rt).text.unwrap().contains(ASK));
    assert!(rt.find(ACTION).is_none());
    rt.update(|s, _| s.models.get_mut("opencode").unwrap()[0].models.push(engine::Model {
        id: "opencode/judge-2".into(), name: "Judge 2".into(), efforts: vec![],
    }));
    settle(&mut rt);
    assert!(note(&rt).text.unwrap().ends_with(ASK));
    assert!(rt.find(ACTION).is_some());
}
