use super::*;
use locust_core::compare::{CompareRoute, CompareSlotId};
use locust_core::tune::{TuneEdit, tune_routes};

fn edits() -> (TuneEdit, TuneEdit) {
    (TuneEdit { instructions: "Check your work.".into(), why: "Check first.".into(), skill: None },
     TuneEdit { instructions: "Name your assumptions.".into(), why: "Name the facts.".into(), skill: None })
}

// apps/desktop/src/renderer/src/a-tune-names-its-setups.test.tsx:21
// case: as Setup A, B and C while blind, and Model A, B and C in any other comparison
#[test]
fn comparison_columns_name_blind_setups_and_models_from_their_kind() {
    for (tune, names) in [(true, ["Setup A", "Setup B", "Setup C"]), (false, ["Model A", "Model B", "Model C"])] {
        let (_dirs, store, mut rt) = window();
        let mut comparison = recorded_comparison(&store);
        let (work, know) = edits();
        let routes = tune_routes("claude", "sonnet", None, None, None, "Be concise.", &work, &know);
        let mut third = comparison.slots[1].clone();
        third.slot = CompareSlotId::C;
        comparison.slots.push(third);
        comparison.blind = true;
        for (col, route) in comparison.slots.iter_mut().zip(routes) {
            col.route = if tune { route } else { CompareRoute::new("claude", "sonnet") };
        }
        rt.set_viewport((1920.0, 900.0), 1.0);
        rt.update(move |s, _| {
            s.layout_pref = "wide".into();
            crate::pages::show(s, crate::pages::Page::Compare);
            s.compare.active_id = Some(comparison.compare_id.clone());
            s.compare.compares = vec![comparison];
        });
        settle(&mut rt);
        for (letter, wanted) in ["a", "b", "c"].into_iter().zip(names) {
            assert!(text_in(&rt, &format!("compare-head-{letter}")).iter().any(|name| name == wanted),
                "blind column {letter} must be called {wanted}");
        }
    }
}

// apps/desktop/src/renderer/src/a-tune-says-when-a-setup-repeats.test.tsx:25
// case: says nothing when the three setups differ
#[test]
fn tune_dialog_does_not_call_distinct_setups_repeats() {
    let (_dirs, _store, mut rt) = window();
    rt.set_viewport((1920.0, 1400.0), 1.0);
    rt.update(|s, _| s.tune_card = Some(crate::tune_teammate::sample_card("claude")));
    settle(&mut rt);
    let words = text_in(&rt, "tune-modal").join(" ");
    for heading in ["Current", "How it works", "What it knows"] {
        assert!(words.contains(heading), "the actual Tune dialog must show {heading}");
    }
    assert!(!words.contains("Same as") && !words.contains("changes by chance"),
        "three different setups are not described as repeats: {words}");
}

// apps/desktop/src/renderer/src/a-comparison-shows-its-models-on-hover.test.tsx:16
// case: draws the judge as a styled select with a decorative standard chevron and all model options
#[test]
fn the_compare_screen_mounts_a_named_judge_combobox_with_every_choice() {
    let (_dirs, store, mut rt) = window();
    let cmp = recorded_comparison(&store);
    rt.set_viewport((1920.0, 1300.0), 1.0);
    rt.update(move |s, _| {
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some(cmp.compare_id.clone());
        s.compare.compares = vec![cmp];
        s.models.insert("opencode".into(), vec![locust_core::engine::Models {
            teammate: None, runtime: "opencode".into(), model: None, effort: None,
            models: [("judge-free", "Free judge"), ("judge-other", "Another judge")].into_iter().map(|(id, name)| {
                locust_core::engine::Model { id: id.into(), name: name.into(), efforts: vec![] }
            }).collect(),
        }]);
        for id in ["m_a1", "m_b1"] {
            s.compare.snapshots.insert(id.into(), ledger::Snapshot {
                items: vec![ledger::Item::Assistant { item_id: "reply".into(), text: "Answer".into(), r#final: true }],
                ..Default::default()
            });
        }
    });
    settle(&mut rt);
    let tree = rt.elements();
    let (index, face) = tree.iter().enumerate().find(|(_, e)| e.key.as_deref() == Some("compare-judge-model"))
        .expect("the actual Compare screen mounts a judge picker");
    assert_eq!((face.role, face.label.as_deref()), ("combobox", Some("The model that judges")));
    assert_eq!(face.border_width, 1.0, "the judge select has the control rim from .lc-compare__select");
    assert!(tree.iter().any(|e| e.parent == Some(index) && e.role == "icon"),
        "the judge select uses the decorative standard chevron");
    click(&mut rt, "compare-judge-model");
    let items = rt.elements();
    assert!(items.iter().any(|group| group.role == "group" && group.label.as_deref() == Some("OpenCode")),
        "the judge options are grouped by their agent");
    for wanted in ["Free judge", "Another judge"] {
        assert!(items.iter().any(|option| option.role == "option" && option.label.as_ref().is_some_and(|x| x.ends_with(wanted))),
            "the judge menu includes {wanted}");
    }
}

// apps/desktop/src/renderer/src/a-tune-names-its-setups.test.tsx:30
// case: says which setup was kept, in the bar over the conversation
#[test]
fn kept_tune_conversation_names_the_model_and_the_kept_setup() {
    use locust_core::compare::CompareKept;
    use locust_core::tune::TuneSkill;
    for (skill, expected) in [
        (None, "You tried 3 sets of instructions on Sonnet and kept How it works."),
        (Some(TuneSkill { name: "check".into(), description: "Checks the work.".into(), body: "Check twice.".into() }),
         "You tried 3 setups on Sonnet and kept How it works."),
    ] {
        let (_dirs, store, mut rt) = window();
        let mut compare = recorded_comparison(&store);
        let mut third = compare.slots[1].clone();
        third.slot = CompareSlotId::C;
        third.mission_ids = vec!["m_c1".into()];
        compare.slots.push(third);
        for (column, angle) in compare.slots.iter_mut().zip(["Current", "How it works", "What it knows"]) {
            column.route = CompareRoute { label: Some(format!("Sonnet · {angle}")), instructions: Some(angle.into()),
                ..CompareRoute::new("claude", "sonnet") };
        }
        compare.slots[2].route.skill = skill;
        compare.kept = Some(CompareKept { slot: CompareSlotId::B, at: "2026-09-28T12:05:00Z".into(), brought: None });
        let id = compare.compare_id.clone();
        rt.update(move |s, _| {
            s.compare.compares = vec![compare];
            recorded_sidebar_turn(s, "m_b1", None, 1);
        });
        settle(&mut rt);
        click(&mut rt, "recent-m_b1");
        rt.update(|s, _| {
            let pane = s.ledger.as_mut().unwrap();
            pane.loading = false;
            pane.items = vec![ledger::Item::User("Add a discount code field.".into())];
        });
        settle(&mut rt);
        assert_eq!(text_in(&rt, "thread-kept-tune-said").join(" "), expected, "kept Tune is named over its conversation");
        click(&mut rt, "open-thread-comparison");
        assert_eq!(rt.state.compare.active_id.as_deref(), Some(id.as_str()));
    }
}
