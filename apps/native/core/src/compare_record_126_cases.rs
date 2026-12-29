//! Electron's two compare records, through the same readers the Compare window uses.
use super::*;
use crate::compare::{CompareKept, CompareSlot};

fn comparison(id: &str, a: (&str, &str), b: (&str, &str), kept: Option<CompareSlotId>, b_answered: bool) -> Compare {
    let column = |slot: CompareSlotId, route: (&str, &str), answered: bool| CompareSlot {
        slot,
        route: CompareRoute { label: Some(route.1.to_uppercase()), ..CompareRoute::new(route.0, route.1) },
        mission_ids: if answered { vec![format!("m_{id}_{}", slot.as_str())] } else { vec![] },
        refused: (!answered).then(|| "It could not start.".into()),
        retried: vec![],
        folder: None,
    };
    Compare {
        compare_id: id.into(), teammate_id: None, prompt: id.into(),
        created_at: "2026-10-01T00:00:00Z".into(),
        slots: vec![column(CompareSlotId::A, a, true), column(CompareSlotId::B, b, b_answered)],
        changes: false, changes_in: None, blind: false,
        kept: kept.map(|slot| CompareKept { slot, at: "2026-10-01T00:01:00Z".into(), brought: None }),
        judge: None, base: None, rerun_of: None, reruns: vec![], settled: false, point_drafts: vec![],
    }
}

fn table() -> Vec<CompareRecordRow> {
    let cmp = |id, a, b, kept| comparison(id, ("opencode", a), ("opencode", b), kept, true);
    let a = Some(CompareSlotId::A);
    let comparisons = [cmp("c1","mimo","ling",a), cmp("c2","mimo","muse",a),
        cmp("c3","ling","mimo",a), cmp("undecided","muse","ling",None)];
    compare_record_rows(&comparisons, |one, slot| {
        let secs = match (one.compare_id.as_str(), slot) {
            ("c1", CompareSlotId::A) => 20,
            ("c1", CompareSlotId::B) => 40,
            ("c2", CompareSlotId::A) => 30,
            ("c2", CompareSlotId::B) => 60,
            ("c3", CompareSlotId::A) => 50,
            ("c3", CompareSlotId::B) => 90, // far from the others: the middle is not the mean
            _ => panic!("an undecided comparison is not measured"),
        };
        Some(ColumnTook { ms: Some(secs * 1000), cost: Some(RunCost {
            input_tokens: Some(2000), output_tokens: Some(secs * 10), ..Default::default()
        }) })
    }, |route| route.label.clone().unwrap_or_else(|| route.model.clone()))
}

// apps/desktop/src/renderer/src/a-compare-record-is-a-table.test.ts:24
// case: counts only decided comparisons, the most kept first
#[test]
fn compare_table_orders_decided_model_counts() {
    let rows = table();
    let order: Vec<_> = rows.iter().map(|r| (r.name.as_str(), r.kept, r.compared)).collect();
    assert_eq!(order, [("MIMO", 2, 3), ("LING", 1, 2), ("MUSE", 0, 1)], "the most kept model is first");
}

// apps/desktop/src/renderer/src/a-compare-record-is-a-table.test.ts:28
// case: gives each model the middle of its answers' times and costs
#[test]
fn compare_table_reports_middle_time_and_cost() {
    let rows = table();
    assert_eq!((rows[0].time.as_deref(), rows[0].cost.as_deref()), (Some("30s"), Some("2.0k in · 300 out")));
    assert_eq!(rows[2].time.as_deref(), Some("1m 00s"));
}

// apps/desktop/src/renderer/src/a-compare-record-is-a-table.test.ts:33
// case: a column that never answered counts for nothing, and a model with no reported cost has none
#[test]
fn compare_table_excludes_silent_columns_and_has_no_invented_cost() {
    let cmp = comparison("c", ("opencode","mimo"), ("opencode","ling"), Some(CompareSlotId::A), false);
    let rows = compare_record_rows(&[cmp], |_, _| Some(ColumnTook { ms: None, cost: None }), |route| route.model.clone());
    assert_eq!(rows, [CompareRecordRow { key: "opencode:mimo".into(), name: "mimo".into(),
        kept: 1, compared: 1, time: None, cost: None }]);
}

// apps/desktop/src/renderer/src/a-blind-comparison-hides-the-names.test.tsx:77
// case: counts, per model, the decided comparisons it answered in and the ones you kept it
#[test]
fn blind_compare_record_counts_only_answered_decided_columns() {
    let m = ("opencode", "opencode/mimo-v2.6-flash-free");
    let s = ("claude", "sonnet");
    let comparisons = [
        comparison("c1", m, s, Some(CompareSlotId::B), true),
        comparison("c2", m, s, Some(CompareSlotId::A), true),
        comparison("c3", m, s, Some(CompareSlotId::B), true),
        comparison("c4", m, s, None, true),
        comparison("c5", m, ("cursor", "grok-4.6"), Some(CompareSlotId::A), false),
    ];
    let record = crate::compare::compare_record(&comparisons);
    assert_eq!(record.get("claude:sonnet"), Some(&(2, 3)));
    assert_eq!(record.get("opencode:opencode/mimo-v2.6-flash-free"), Some(&(2, 4)));
    assert!(!record.contains_key("cursor:grok-4.6"));
    // The window consumes the record table, not the narrower shared map.
    // Check it routes the same comparisons to exactly the same model counts.
    let table: BTreeMap<_, _> = compare_record_rows(&comparisons, |_, _| None, |r| r.model.clone())
        .into_iter().map(|r| (r.key, (r.kept, r.compared))).collect();
    assert_eq!(table, record);
}
