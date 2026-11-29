use super::*;

fn table() -> &'static str {
    "| Figure | Meaning |\n| --- | --- |\n| 111 | Small |\n| 888 | Large |"
}

// Measurements from .lc-table and its th/td rules. Electron has no named case for the measurements.
#[test]
fn a_reply_table_scales_with_prose_and_does_not_carry_an_outer_frame() {
    let style = last_rule(".lc-table", "font-size");
    assert_eq!(value(style, "font-size"), "calc(var(--lc-text-prose) - 2px)");
    assert_eq!(value(style, "font-variant-numeric"), "tabular-nums");
    let cells = rule(SHELL_CSS, ".lc-table th,\n.lc-table td", 0);
    let [py, px] = value(cells, "padding").split_whitespace().map(super::px).collect::<Vec<_>>()[..] else { panic!("cell padding") };
    for size in ["standard", "large", "largest"] {
        let rt = window_with(table(), 1280.0, size);
        let all = rt.elements();
        let h = words(&rt, "Figure");
        let a = words(&rt, "111");
        let b = words(&rt, "888");
        let first = all.iter().find(|e| e.role == "columnheader").unwrap();
        near(h.rect[0] - first.rect[0], px, "left padding");
        near(h.rect[1] - first.rect[1], py, "top padding");
        let prose = token("text-prose", (size != "standard").then_some(size));
        near(h.rect[3], (prose - 2.0) * token("leading-prose", None), "header line height");
        near(a.rect[3], h.rect[3], "body line height");
        assert_eq!(h.text_color, Some(color(value(TOKENS_CSS, "--lc-text-secondary"))));
        let table = all.iter().find(|e| e.role == "table").unwrap();
        assert_eq!(table.fill.a, 0.0);
        assert_eq!(table.radius, 0.0);
        assert!(all.iter().filter(|e| e.role == "row").all(|row| row.fill.a == 0.0));
        let rules: Vec<_> = all.iter().filter(|e| e.key.as_deref().is_some_and(|k| matches!(k, "s-head" | "s0" | "s-end")) && e.path.starts_with(&table.path)).collect();
        assert_eq!(rules.len(), 2);
        assert!(rules.iter().all(|rule| rule.rect[3] == number(value(cells, "border-bottom").split_whitespace().next().unwrap())));
        near(a.rect[0], b.rect[0], "figures line up");
    }
}

#[test]
fn each_wide_table_scrolls_its_cells_without_moving_the_other_table() {
    let wrap = last_rule(".lc-tablewrap", "overflow-x");
    assert_eq!(value(wrap, "overflow-x"), "auto");
    assert_eq!(value(rule(SHELL_CSS, ".lc-table th,\n.lc-table td", 0), "white-space"), "nowrap");
    let long = "keep this text on a single line ".repeat(50) + "far end";
    let second = "second table has its own line ".repeat(50) + "other end";
    let reply = format!("| First |\n| --- |\n| {long} |\n\nBetween.\n\n| Second |\n| --- |\n| {second} |");
    let mut rt = window(&reply);
    let first = words(&rt, &long).rect;
    let other = words(&rt, &second).rect;
    let between = words(&rt, "Between.").rect;
    assert!(first[2] > between[2] * 2.0);
    rt.wheel_xy(first[0] + 100.0, first[1] + first[3] / 2.0, -350.0, 0.0);
    rt.frame(0.032);
    rt.frame(0.2);
    assert_ne!(words(&rt, &long).rect[0], first[0]);
    assert_eq!(words(&rt, &second).rect, other);
    assert_eq!(words(&rt, "Between.").rect, between);
}

// case: reads a table as columns
#[test]
fn a_reply_table_keeps_the_heading_over_its_own_value() {
    let rt = window("| Metric | Q2 2026 | Q2 2025 |\n|---|---|---|\n| Revenue | $30.4M | $60.9M |");
    for (h, value) in [("Metric", "Revenue"), ("Q2 2026", "$30.4M"), ("Q2 2025", "$60.9M")] {
        near(words(&rt, h).rect[0], words(&rt, value).rect[0], "a heading above its value");
        assert!(words(&rt, value).rect[1] > words(&rt, h).rect[1]);
    }
}
