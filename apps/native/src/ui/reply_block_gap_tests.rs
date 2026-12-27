use super::*;

// Known difference (27 Dec 2026): 14 over a table, and a divider well clear of both sides.
#[test]
fn the_table_and_divider_stand_clear_of_the_blocks_around_them() {
    let rule_css = last_rule(".lc-hr", "border-top");
    let weight = number(value(rule_css, "border-top").split_whitespace().next().unwrap());
    let rt = window("Before.\n\n| Figure |\n| --- |\n| 123 |\n\n---\n\nAfter.");
    let elems = rt.elements();
    let table = elems.iter().find(|e| e.role == "table").unwrap().rect;
    let rule = elems.iter().find(|e| e.role == "separator" && e.rect[1] > table[1]).unwrap().rect;
    near(between(words(&rt, "Before.").rect, table), 14.0, "before table");
    near(between(table, rule), 28.0, "between table and divider");
    near(rule[3], weight, "divider thickness");
    near(between(rule, words(&rt, "After.").rect), 22.0, "after divider");
}

// case: leaves a row of hyphens with nothing above it as a rule, not a table
#[test]
fn three_hyphens_between_paragraphs_are_a_divider_not_a_table() {
    let rt = window("Before.\n\n---\n\nAfter.");
    let all = rt.elements();
    let top = words(&rt, "Before.").rect[1];
    let bottom = words(&rt, "After.").rect[1];
    assert!(all.iter().any(|e| e.role == "separator" && e.rect[1] > top && e.rect[1] < bottom));
    assert!(!all.iter().any(|e| e.role == "table"));
}
