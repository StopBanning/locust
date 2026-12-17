use super::*;
use locust_core::benchmark::RunCost;
use locust_core::compare::{CompareKept, CompareRoute, CompareSlotId};

fn finished_blind_comparison(keep: bool) -> (Dirs, Runtime<State>) {
    let (dirs, store, mut rt) = window();
    let mut comparison = recorded_comparison(&store);
    comparison.blind = true;
    comparison.slots[0].route = CompareRoute {
        label: Some("Mimo V2.6 Flash Free".into()),
        ..CompareRoute::new("opencode", "opencode/mimo-v2.6-flash-free")
    };
    comparison.slots[1].route = CompareRoute {
        label: Some("Sonnet 5.5".into()),
        ..CompareRoute::new("claude", "sonnet")
    };
    if keep {
        comparison.kept = Some(CompareKept { slot: CompareSlotId::B, at: "2026-09-28T12:05:00Z".into(), brought: None });
    }
    // Give both real Compare column heads room for the runtime caption.
    rt.set_viewport((1920.0, 900.0), 1.0);
    rt.update(move |s, _| {
        s.layout_pref = "wide".into();
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some(comparison.compare_id.clone());
        s.compare.compares = vec![comparison];
        for (id, cost) in [
            ("m_a1", RunCost { input_tokens: Some(9100), output_tokens: Some(2200), ..Default::default() }),
            ("m_b1", RunCost { plan: true, ..Default::default() }),
        ] {
            s.compare.snapshots.insert(id.into(), ledger::Snapshot {
                items: vec![ledger::Item::Assistant { item_id: "reply".into(), text: "Done.".into(), r#final: true }],
                timings: vec![locust_core::time_marker::TurnTiming {
                    before_item: 0, first_at: Some("2026-09-28T12:00:00Z".into()),
                    last_at: Some("2026-09-28T12:00:40Z".into()),
                }],
                cost: Some(cost), ..Default::default()
            });
        }
    });
    settle(&mut rt);
    (dirs, rt)
}

// apps/desktop/src/renderer/src/a-blind-comparison-hides-the-names.test.tsx:59
// case: names its columns Model A and Model B, and shows nothing that names the model
#[test]
fn the_blind_compare_view_masks_marks_names_and_cost_but_not_time() {
    let (_dirs, rt) = finished_blind_comparison(false);
    assert!(text_in(&rt, "compare-bar-said").join(" ").contains("Comparing Model A and Model B, names hidden until you keep one."));
    for (letter, name) in [("a", "Model A"), ("b", "Model B")] {
        assert!(text_in(&rt, &format!("compare-head-{letter}")).iter().any(|words| words == name));
        let foot = text_in(&rt, &format!("compare-foot-{letter}")).join(" ");
        assert!(foot.contains("40s"));
        assert!(!foot.contains("in your plan") && !foot.contains("9.1k in"), "blind footer cost must be hidden");
        for key in [format!("compare-mark-{letter}"), format!("compare-runtime-{letter}")] {
            assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some(&*key)));
        }
        for area in ["head", "col", "foot"] {
            let actual = text_in(&rt, &format!("compare-{area}-{letter}")).join(" ");
            for giveaway in ["OpenCode", "Claude Code", "Mimo", "Sonnet", "in your plan", "9.1k in"] {
                assert!(!actual.contains(giveaway), "blind column must not expose {giveaway}: {actual}");
            }
        }
    }
}

// apps/desktop/src/renderer/src/a-blind-comparison-hides-the-names.test.tsx:67
// case: shows the names once one is kept
#[test]
fn compare_view_reveals_names_runtime_and_cost_after_keep() {
    let (_dirs, rt) = finished_blind_comparison(true);
    assert!(text_in(&rt, "compare-bar-said").join(" ").contains("You kept Sonnet 5.5"));
    let first = text_in(&rt, "compare-head-a").join(" ");
    assert!(first.contains("Mimo V2.6 Flash Free") && first.contains("OpenCode"), "the other model and runtime are revealed: {first}");
    let second = text_in(&rt, "compare-head-b").join(" ");
    assert!(second.contains("Sonnet 5.5") && second.contains("Claude Code"), "the kept model and runtime are revealed: {second}");
    assert!(text_in(&rt, "compare-foot-b").join(" ").contains("in your plan"), "the kept cost is revealed");
}
