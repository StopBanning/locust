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
    // A word nothing can break is what still makes a table scroll; words that can wrap do (the test under this one).
    let long = "x".repeat(400);
    let second = "y".repeat(400);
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

// Colin's call, 23 Dec 2026, not Electron's `white-space: nowrap` (shell.css:19070): a long cell wraps inside the reply,
// as Claude and ChatGPT draw it, so nothing has to be scrolled to be read.
#[test]
fn a_long_cell_in_a_reply_wraps_inside_the_reply_at_every_size() {
    let long = "This sentence is far too long for one line of a reply, so it goes on under itself. ".repeat(4);
    let long = long.trim_end();
    let before = "A paragraph that is long enough to fill its line from one side of the reply to the other, and then some more. ".repeat(3);
    for size in ["standard", "large", "largest"] {
        let rt = window_with(&format!("{before}\n\n| Part | What it does | State |\n| --- | --- | --- |\n| Queue | {long} | Done |\n| Dock | Short. | Next |"), 1280.0, size);
        let (part, cell, state) = (words(&rt, "Queue").rect, words(&rt, long).rect, words(&rt, "Done").rect);
        let prose = words(&rt, before.trim_end()).rect;
        assert!(cell[3] > 2.5 * part[3], "{size}: several lines: {cell:?}");
        assert!(state[0] + state[2] <= prose[0] + prose[2] + 1.0, "{size}: the last column is in the reply: {state:?} {prose:?}");
        near(part[1], cell[1], "cells of a row share their top");
        near(words(&rt, "What it does").rect[0], cell[0], "the heading over its own column");
        near(words(&rt, "Short.").rect[0], cell[0], "one left edge down the column");
        near(words(&rt, "Next").rect[0], state[0], "one left edge down the last column");
        assert!(words(&rt, "Dock").rect[1] >= cell[1] + cell[3], "{size}: the next row is under the last line");
    }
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

/// How wide `words` draws alone in `style`, measured by the same text system the window uses.
fn drawn_width(words: &'static str, style: rune::TextStyle) -> f32 {
    let mut rt = rune::Runtime::new((words, style), |(w, st): &(&'static str, rune::TextStyle), _| rune::row().child(rune::text(*w).font(*st)), (600.0, 200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).expect("measured").rect[2]
}

// Electron's CSS decides these, no named case: `.lc-table th { font-weight: 500 }` and `.lc-table { font-variant-numeric:
// tabular-nums }`. Measured on the drawn window against the same words drawn at the CSS's own values. Each measured word
// is the widest in its column, so the column is as wide as the word.
#[test]
fn a_reply_tables_header_is_weight_500_and_its_figures_are_one_width() {
    let weight = number(value(last_rule(".lc-table th", "font-weight"), "font-weight"));
    assert_eq!(weight, 500.0);
    assert_eq!(value(last_rule(".lc-table", "font-variant-numeric"), "font-variant-numeric"), "tabular-nums");
    let rt = window_with("| Figure | a | b |\n| --- | --- | --- |\n| x | 1111 | 8888 |", 1280.0, "standard");
    let plain = type_::reply_table("standard");
    let cell = rune::TextStyle { features: "'tnum' 1", ..plain };
    // Tabular figures: four ones take the room four eights do; the face's own figures don't, so the test can tell.
    assert!(drawn_width("1111", plain) < drawn_width("8888", plain) - 1.0, "the face's own figures differ");
    near(words(&rt, "1111").rect[2], words(&rt, "8888").rect[2], "tabular figures");
    near(words(&rt, "1111").rect[2], drawn_width("1111", cell), "the ones at tabular width");
    // The header's weight: 500 against 600 moves a word's width by under a point, which the drawn window rounds away, so
    // the test reads the weight the reply's style hands the table, in both themes and at every reply size.
    for dark in [true, false] {
        for size in ["standard", "large", "largest"] {
            assert_eq!(reply_style(&Palette::new(dark), size).header_weight_drawn(), weight, "th weight, {size}");
        }
    }
}

// Electron ThreadItems.tsx:485–505 uses the same inline reader in its cells;
// shell.css:19064–19075 keeps that line at the top and does not wrap it.
#[test]
fn a_reply_table_with_inline_code_aligns_the_first_text_baselines() {
    let cells = rule(SHELL_CSS, ".lc-table th,\n.lc-table td", 0);
    assert_eq!(value(cells, "vertical-align"), "top");
    assert_eq!(value(cells, "white-space"), "nowrap");
    let top_pad = super::px(value(cells, "padding").split_whitespace().next().unwrap());
    const PLAIN: &str = "H Same line";
    const CHIP: &str = "xxyy";
    let pad = "\u{202f}\u{202f}";
    const CELL_LEAD: &str = "H ";
    let code = format!("{CELL_LEAD}{pad}{CHIP}{pad}");
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for size in ["standard", "largest"] {
        let rt = window_with("| Plain | Code |\n| --- | --- |\n| H Same line | H `xxyy` |", 1280.0, size);
        let plain = words(&rt, PLAIN);
        let chip = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|text| text.starts_with('H') && text.contains(CHIP)))
            .expect("drawn prose with a code chip");
        let first_mark = |cell: &rune::ElementInfo| {
            rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
                && i.rect[0] >= cell.rect[0] - 1.0 && i.rect[0] < cell.rect[0] + cell.rect[2]
                && i.rect[1] >= cell.rect[1] - 1.0 && i.rect[1] < cell.rect[1] + cell.rect[3])
                .min_by(|a, b| a.rect[0].total_cmp(&b.rect[0]))
                .expect("each cell draws its identical opening H").rect
        };
        let a = first_mark(&plain);
        let b = first_mark(&chip);
        assert_eq!(a[3], b[3], "both cells draw the same opening H");
        assert!((a[1] - b[1]).abs() <= 1.0, "same painted baseline to one device pixel: {a:?} vs {b:?}");
        let style = reply_style(&Palette::new(true), size);
        let font = rune::TextStyle { features: "'tnum' 1", ..type_::reply_table(size) };
        // CSS inline padding cannot move the baseline. Shape the ordinary-size spacer
        // and the 0.92em chip without changing either run's vertical metrics.
        let mut text = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let a = text.layout_rich(PLAIN, &[], font, 1.0, None);
        let b = text.layout_rich(&code, &[
            style.inline_code_span_drawn(CELL_LEAD.len() + pad.len(), CELL_LEAD.len() + pad.len() + CHIP.len(), font.size),
        ], font, 1.0, None);
        let base_a = a.get(0).unwrap().metrics().baseline;
        let base_b = b.get(0).unwrap().metrics().baseline;
        let line_a = plain.rect[1] + base_a;
        let line_b = chip.rect[1] + base_b;
        near(line_a, line_b, "one table-row baseline for prose and code");
        let all = rt.elements();
        let row = all.iter().find(|e| e.role == "row" && e.key.as_deref() == Some("r0")).expect("the cells' table row");
        near(line_a, row.rect[1] + top_pad + base_a.max(base_b), "first line is top-aligned within the padded row");
        let table = all.iter().find(|e| e.role == "table").unwrap();
        let rules: Vec<_> = all.iter().filter(|e| e.path.starts_with(&table.path))
            .filter_map(|e| e.key.as_deref().filter(|k| *k == "s-head" || k.strip_prefix('s').is_some_and(|n| n.parse::<usize>().is_ok())))
            .collect();
        assert_eq!(rules, ["s-head"], "the only body row is last, so it has no rule");
    }
}
