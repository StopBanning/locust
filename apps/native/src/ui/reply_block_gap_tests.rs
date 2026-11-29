use super::*;

#[test]
fn the_table_and_divider_add_their_own_margins_to_the_eight_point_gap() {
    let table_css = last_rule(".lc-tablewrap", "margin");
    let rule_css = last_rule(".lc-hr", "margin");
    let (table_top, table_bottom) = margin_top_bottom(value(table_css, "margin"));
    let (rule_top, rule_bottom) = margin_top_bottom(value(rule_css, "margin"));
    let weight = number(value(rule_css, "border-top").split_whitespace().next().unwrap());
    let rt = window("Before.\n\n| Figure |\n| --- |\n| 123 |\n\n---\n\nAfter.");
    let elems = rt.elements();
    let table = elems.iter().find(|e| e.role == "table").unwrap().rect;
    let rule = elems.iter().find(|e| e.role == "separator" && e.rect[1] > table[1]).unwrap().rect;
    near(between(words(&rt, "Before.").rect, table), body_gap() + table_top, "before table");
    near(between(table, rule), table_bottom + body_gap() + rule_top, "between table and divider");
    near(rule[3], weight, "divider thickness");
    near(between(rule, words(&rt, "After.").rect), body_gap() + rule_bottom, "after divider");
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
