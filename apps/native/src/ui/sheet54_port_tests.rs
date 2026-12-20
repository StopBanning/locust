//! Live viewer measurements from the pinned Electron SheetView; nothing computes formulas.
use super::*;

fn sample(rows: usize) -> Workbook {
    let data = vec![
        cell(&"a long label ".repeat(20), SheetCellKind::Text),
        cell("233.50", SheetCellKind::Number),
        cell("TRUE", SheetCellKind::Boolean),
        cell("=SUM(B2:B2)", SheetCellKind::Formula),
        cell("#N/A", SheetCellKind::Error),
    ];
    let mut book = budget();
    book.sheets[0].rows = vec![data; rows];
    book
}

fn window(dir: &Temp, book: Workbook, size: (f32, f32)) -> rune::Runtime<State> {
    keep(&dir.0, "measured.xlsx", book);
    let mut s = conversation_in(&dir.0);
    s.file_view = Some((crate::reply_actions::FileTarget { path: "measured.xlsx".into(), start: 1, end: 1 }, Ok("words".into())));
    let mut rt = rune::Runtime::with_text(
        s,
        |s, _| row().w_full().h_full().children(crate::reply_actions::viewer_on(s, &Palette::new(true), "darwin", &[])),
        size,
        rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    );
    rt.frame(0.0);
    rt
}

fn item(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("sheet element missing: {key}"))
}

fn near(actual: f32, expected: f32, label: &str) {
    assert!((actual - expected).abs() < 0.2, "{label}: {actual} instead of {expected}");
}

// Shell.css:21278–21365 and tokens.css:310, 545, 566, 570, 575, 583. Not a named Electron case.
#[test]
fn sheet_headers_and_cells_fit_one_framed_grid() {
    let dir = temp("css-grid");
    let rt = window(&dir, sample(2), (1100.0, 720.0));
    let scroller = item(&rt, "sheet/grid");
    assert_eq!((scroller.border_width, scroller.radius), (1.0, 7.0));
    let corner = item(&rt, "sheet/corner");
    near(corner.rect[2], 34.0, "fixed corner width");
    near(corner.rect[3], 10.5 * 1.55 + 5.0, "padded header line plus bottom rule");
    let a = item(&rt, "sheet/A1/text");
    let b = item(&rt, "sheet/B1/number");
    let a_head = item(&rt, "sheet/col/A");
    let b_head = item(&rt, "sheet/col/B");
    near(a.rect[2], 280.0, "maximum cell width");
    assert!(b.rect[2] < a.rect[2], "content sizes each column instead of fixed widths");
    near(a.rect[0], a_head.rect[0], "cells under their letters");
    near(b.rect[0], b_head.rect[0], "cells under their letters");
    near(a.rect[0] + a.rect[2], b.rect[0], "no inter-cell gap");
    near(a.rect[1] + a.rect[3], item(&rt, "sheet/A2/text").rect[1], "no inter-row gap");
    near(a.rect[3], 13.0 * 1.55 + 9.0, "padded data line plus bottom rule");
    assert_eq!(a.border_width, 1.0);
    let tabs = item(&rt, "sheet/tabs").rect;
    near(tabs[1] - scroller.rect[1] - scroller.rect[3], 6.0, "sheet block gap");
}

// Electron SheetView.tsx:53–56, shell.css:21338–21365. The 24-character cutoff is in code, not an Electron test.
#[test]
fn only_cells_longer_than_twenty_four_utf16_units_offer_their_full_contents() {
    let dir = temp("css-help");
    let long = format!("{}a", "🟩".repeat(12));
    let exactly = "🟩".repeat(12);
    let mut book = sample(1);
    book.sheets[0].rows[0][0].text = long.clone();
    book.sheets[0].rows[0][1] = cell(&exactly, SheetCellKind::Text);
    let rt = window(&dir, book, (1100.0, 720.0));
    assert_eq!(item(&rt, "sheet/A1/text").help.as_deref(), Some(long.as_str()));
    assert!(item(&rt, "sheet/B1/text").help.is_none());
    let colours = crate::look::tokens(true);
    assert_eq!(item(&rt, "sheet/D1/formula").text_color, Some(colours.color("text-muted")));
    assert_eq!(item(&rt, "sheet/E1/error").text_color, Some(colours.color("red-text")));
}

// Shell.css:21304–21336 (sticky header, row numbers and both-axis corner). No named Electron case.
#[test]
fn scrolling_the_live_sheet_keeps_both_headers_and_the_corner_in_place() {
    let dir = temp("css-sticky");
    let mut book = sample(40);
    for cells in &mut book.sheets[0].rows {
        cells.push(cell(&"a second long column ".repeat(25), SheetCellKind::Text));
    }
    let mut rt = window(&dir, book, (1100.0, 380.0));
    let viewport = item(&rt, "sheet/grid").rect;
    let pane = item(&rt, "file-reader");
    let inset = token_px("space-5");
    assert!(css_rule(".lc-viewer__scroll").contains("padding: var(--lc-space-5)"));
    // The body is inset from the viewer’s inner box, excluding its left rule
    // (shell.css:20901,21192–21198); the panel is no longer 340pt wide.
    near(viewport[2], pane.rect[2] - pane.border_width - 2.0 * inset, "sheet inside the reader rule and scroll inset");
    near(viewport[0], pane.rect[0] + pane.border_width + inset, "left scroll inset");
    let corner = item(&rt, "sheet/corner").rect;
    let col = item(&rt, "sheet/col/A").rect;
    let row = item(&rt, "sheet/row/5").rect;
    let last = item(&rt, "sheet/col/F").rect;
    assert!(last[0] + last[2] > viewport[0] + viewport[2], "fixture must overflow sideways: {last:?} vs {viewport:?}");
    // Target the real scroll viewport by key, rather than a pointer that might hit overlapping viewer chrome.
    rt.update(|_, tx| tx.scroll_to_instant("sheet/viewport", 120.0, 0.0));
    rt.frame(0.016);
    let moved = item(&rt, "sheet/col/A");
    assert!(moved.rect[0] < col[0] - 2.0, "letters move sideways with cells: {:?} vs {col:?}", moved.rect);
    near(item(&rt, "sheet/corner").rect[0], corner[0], "corner stays on the left");
    near(item(&rt, "sheet/row/5").rect[0], row[0], "numbers stay on the left");
    rt.update(|_, tx| tx.scroll_to_instant("sheet/viewport", 120.0, 155.0));
    rt.frame(0.016);
    assert!(item(&rt, "sheet/row/5").rect[1] < row[1] - 2.0, "row numbers move vertically with cells");
    near(item(&rt, "sheet/col/A").rect[1], col[1], "letters stay on top");
    near(item(&rt, "sheet/corner").rect[1], corner[1], "corner stays on top");
}

// shell.css:21284–21289 and :21317–21336 — scrolled glyphs cannot paint across the scroll frame's inside edges.
#[test]
fn sheet_sticky_cells_clip_to_the_inside_of_the_frame_border() {
    let dir = temp("sheet-border-clip");
    let mut book = sample(40);
    for row in &mut book.sheets[0].rows {
        row.push(cell(&"a second long column ".repeat(22), SheetCellKind::Text));
    }
    let mut rt = window(&dir, book, (1100.0, 380.0));
    let scroller = if rt.find("sheet/viewport").is_some() { "sheet/viewport" } else { "sheet/grid" };
    rt.update(|_, tx| tx.scroll_to_instant(scroller, 120.0, 35.0));
    rt.frame(0.016);
    let frame = item(&rt, "sheet/grid");
    let cell = item(&rt, "sheet/A1/text");
    assert!(cell.rect[0] < frame.rect[0] && cell.rect[1] < frame.rect[1], "fixture overflows both edges");
    // The frame's new header has fractional leading. Rune snaps these
    // edges to device pixels (paint/build.rs); the inner edge still has to
    // paint a full pixel after the outer edge, on both axes at 1x.
    let scroll = item(&rt, "sheet/viewport");
    for (axis, edge) in ["left", "top"].into_iter().enumerate() {
        near(scroll.rect[axis], frame.rect[axis] + frame.border_width, "scroll viewport starts inside the frame");
        let inner = scroll.rect[axis].round();
        near(inner - frame.rect[axis].round(), frame.border_width, "painted border remains a whole pixel");
        near(cell.visible[axis], inner, &format!("clip starts inside the {edge} rule"));
    }
}

fn selected(rt: &rune::Runtime<State>, key: &str) -> bool {
    fn seek(node: &serde_json::Value, key: &str) -> bool {
        let here = node["key"].as_str() == Some(key) && node["states"].as_array()
            .is_some_and(|states| states.iter().any(|s| s == "selected"));
        here || node["children"].as_array().is_some_and(|kids| kids.iter().any(|kid| seek(kid, key)))
    }
    seek(&rt.accessibility_json(), key)
}

// Shell.css:21374–21399 and SheetView.tsx:65–77. Measures paint and the selected tab after the real press.
#[test]
fn sheet_pills_keep_their_control_ground_and_announce_the_selected_tab() {
    let dir = temp("css-tabs");
    let mut rt = window(&dir, sample(2), (1100.0, 720.0));
    let before = item(&rt, "sheet/tab/0");
    let otherwise = item(&rt, "sheet/tab/1");
    assert_eq!(before.rect[3], 26.0);
    assert_eq!(before.radius, 999.0);
    near(otherwise.rect[0] - before.rect[0] - before.rect[2], 4.0, "tab gap");
    let colours = crate::look::tokens(true);
    assert_eq!(before.border, colours.color("border-strong"));
    assert_eq!(otherwise.border, colours.color("border-control"));
    assert_eq!(before.fill, colours.color("bg-control"));
    assert_eq!(otherwise.fill, before.fill);
    assert!(otherwise.focusable);
    assert!(selected(&rt, "sheet/tab/0"));
    assert!(!selected(&rt, "sheet/tab/1"));
    let (x, y) = rt.find("sheet/tab/1").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(selected(&rt, "sheet/tab/1"));
    assert!(!selected(&rt, "sheet/tab/0"));
    assert_eq!(at(&rt, "sheet/A1/text").as_deref(), Some("Yellow cells are yours."));
}

// Local viewer lifetime safety. Electron unmounts SheetView with the file viewer (FileViewer.tsx:359, App.tsx viewer).
#[test]
fn a_tab_from_the_closed_viewer_cannot_select_a_sheet() {
    let dir = temp("stale-tab");
    let mut rt = window(&dir, sample(2), (1100.0, 720.0));
    let (x, y) = rt.find("sheet/tab/1").unwrap();
    rt.update(|s, _| s.file_view = None);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    let key = (dir.0.clone(), "measured.xlsx".into());
    assert!(SHOWN.lock().unwrap_or_else(|err| err.into_inner()).get(&key).is_none());
    rt.update(|s, _| {
        s.file_view = Some((crate::reply_actions::FileTarget {
            path: "measured.xlsx".into(), start: 1, end: 1,
        }, Ok("words".into())));
    });
    rt.frame(0.032);
    assert!(selected(&rt, "sheet/tab/0"));
}

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn css_rule(selector: &str) -> &'static str {
    SHELL_CSS.split_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0
}

fn px(rule: &str, property: &str) -> f32 {
    rule.lines().find_map(|line| line.trim().strip_prefix(property)?.strip_suffix("px;")?.trim().parse().ok()).unwrap()
}

fn frames(rt: &mut rune::Runtime<State>) {
    for _ in 0..30 { rt.frame(1.0 / 60.0); }
}

fn measured(s: &State, cx: &mut rune::Cx<State>) -> El {
    crate::view(s, cx)
}

// shell.css:21284–21292 — the real viewer caller applies the viewport maximum, even after resize.
#[test]
fn full_sheet_uses_electrons_viewport_height_cap_in_the_main_window() {
    let dir = temp("viewer-cap");
    let mut s = conversation_in(&dir.0);
    keep(&dir.0, "tall.xlsx", sample(40));
    s.file_view = Some((crate::reply_actions::FileTarget { path: "tall.xlsx".into(), start: 0, end: 0 }, Ok("words".into())));
    // FileViewer is mounted only in the workroom (App.tsx:11180).
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    let clearance: f32 = css_rule(".lc-sheet__scroll").split_once("max-height: calc(100vh - ").unwrap()
        .1.split_once("px)").unwrap().0.parse().unwrap();
    let mut rt = rune::Runtime::with_text(s, measured, (1215.0, 800.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    for h in [800.0, 630.0, 950.0] {
        rt.set_viewport((1215.0, h), 1.0);
        frames(&mut rt);
        near(item(&rt, "sheet/grid").rect[3], h - clearance, "the capped grid, including the frame");
    }
}

fn same_colour(actual: Color, expected: Color) {
    assert_eq!(actual.hex(), expected.hex());
}

fn hover_ink(ground: Color, hover: Color) -> Color {
    let (encode, decode) = (rune::color::srgb_encode, rune::color::srgb_decode);
    let blend = |under, over| decode(encode(under) * (1.0 - hover.a) + encode(over) * hover.a);
    Color { r: blend(ground.r, hover.r), g: blend(ground.g, hover.g), b: blend(ground.b, hover.b), a: 1.0 }
}

fn painted_tab(rt: &rune::Runtime<State>, key: &str) -> Vec<[f32; 4]> {
    let r = item(rt, key).rect;
    rt.instances.iter().filter(|i| (0..4).all(|k| (i.rect[k] - r[k]).abs() < 0.75) && i.fill[3] > 0.0)
        .map(|i| i.fill).collect()
}

fn same_paint(rgba: [f32; 4], ink: Color) {
    assert!((0..4).all(|i| (rgba[i] - ink.premul(1.0)[i]).abs() < 0.0005), "{rgba:?} vs {ink:?}");
}

// shell.css:21374–21394 — hover replaces the ground, and is-active's later border rule still wins.
#[test]
fn sheet_tab_hover_replaces_the_control_wash_and_keeps_the_selected_edge() {
    let dir = temp("tab-hover");
    let mut rt = window(&dir, sample(2), (1100.0, 720.0));
    let theme = crate::look::tokens(true);
    assert!(css_rule(".lc-sheet__tab:hover").contains("background: var(--lc-hover-surface)"));
    assert!(css_rule(".lc-sheet__tab.is-active").contains("border-color: var(--lc-border-strong)"));
    for (key, edge) in [("sheet/tab/0", "border-strong"), ("sheet/tab/1", "border-hover")] {
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        frames(&mut rt);
        same_colour(item(&rt, key).border, theme.color(edge));
        let desired = hover_ink(Palette::new(true).sidebar, theme.color("hover-surface"));
        same_paint(*painted_tab(&rt, key).last().expect("hover fill"), desired);
        // Pointer-down has no separate CSS background or border.
        rt.pointer_down(x, y);
        frames(&mut rt);
        same_colour(item(&rt, key).border, theme.color(edge));
        same_paint(*painted_tab(&rt, key).last().expect("held fill"), desired);
        // Release outside, so the next fixture keeps its original selected tab.
        rt.pointer_up(1.0, 1.0);
        frames(&mut rt);
    }
}

fn focus_first_tab(rt: &mut rune::Runtime<State>) {
    for _ in 0..12 {
        rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods::default() });
        frames(rt);
        if item(rt, "sheet/tab/0").focus_visible { return; }
    }
    panic!("keyboard never reached the sheet tabs");
}

// shell.css:21396–21399 — a keyboard ring has both the width and the outside offset, unchanged fill.
#[test]
fn sheet_tab_focus_visible_draws_electrons_ring_without_changing_the_ground() {
    let dir = temp("tab-focus");
    let mut rt = window(&dir, sample(2), (1100.0, 720.0));
    focus_first_tab(&mut rt);
    let tab = item(&rt, "sheet/tab/0");
    let rule = css_rule(".lc-sheet__tab:focus-visible");
    let width: f32 = rule.split_once("outline: ").unwrap().1.split_once("px ").unwrap().0.parse().unwrap();
    let offset = px(rule, "outline-offset:");
    let target = crate::look::tokens(true).color("focus-ring").premul(1.0);
    assert!(rt.instances.iter().any(|i| (i.params[0] - width).abs() < 0.05
        && (i.rect[0] - tab.rect[0] + width + offset).abs() < 0.1
        && (0..4).all(|k| (i.border[k] - target[k]).abs() < 0.004)), "CSS focus outline around {:?}", tab.rect);
    same_paint(painted_tab(&rt, "sheet/tab/0")[0], crate::look::tokens(true).color("bg-control"));
}

const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn token_px(name: &str) -> f32 {
    px(TOKENS_CSS, &format!("--lc-{name}:"))
}

fn css_face(rule: &str, prop: &str) -> f32 {
    let name = css_rule(rule).split_once(&format!("{prop}: var(--lc-")).unwrap()
        .1.split_once(')').unwrap().0;
    token_px(name)
}

fn drawn_size(rt: &rune::Runtime<State>, e: &rune::ElementInfo) -> f32 {
    let tree: Vec<serde_json::Value> = serde_json::from_str(&rt.a11y_json()).unwrap();
    tree.iter().find(|v| v["p"] == e.path).unwrap()["s"].as_f64().unwrap() as f32
}

fn glyph_mid_x(rt: &rune::Runtime<State>, e: &rune::ElementInfo) -> f32 {
    let glyphs: Vec<_> = rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
        && i.rect[0] + i.rect[2] * 0.5 > e.rect[0] && i.rect[0] + i.rect[2] * 0.5 < e.rect[0] + e.rect[2]
        && i.rect[1] + i.rect[3] * 0.5 > e.rect[1] && i.rect[1] + i.rect[3] * 0.5 < e.rect[1] + e.rect[3]).collect();
    assert!(!glyphs.is_empty(), "no painted glyphs in {} {:?}", e.path, e.rect);
    let left = glyphs.iter().map(|i| i.rect[0]).fold(f32::INFINITY, f32::min);
    let right = glyphs.iter().map(|i| i.rect[0] + i.rect[2]).fold(f32::NEG_INFINITY, f32::max);
    (left + right) * 0.5 - e.rect[0]
}

// shell.css:21304–21365 — the real glyphs show the labelled sizes and alignments, not just cell boxes.
#[test]
fn full_sheet_headers_boolean_number_and_formula_paint_with_electrons_faces() {
    let dir = temp("sheet-faces");
    let mut book = budget();
    book.sheets[0].rows = vec![
        vec![cell("Boolean column", SheetCellKind::Text), cell("Number column", SheetCellKind::Text), cell("Formula column", SheetCellKind::Text)],
        vec![cell("TRUE", SheetCellKind::Boolean), cell("9", SheetCellKind::Number), cell("=C1", SheetCellKind::Formula)],
    ];
    let rt = window(&dir, book, (1100.0, 720.0));
    let boolean = item(&rt, "sheet/A2/boolean");
    let number = item(&rt, "sheet/B2/number");
    let formula = item(&rt, "sheet/C2/formula");
    let head = item(&rt, "sheet/row/2");
    let header_rule = SHELL_CSS.split_once(".lc-sheet__row {").unwrap().1.split_once('}').unwrap().0;
    assert!(header_rule.contains("font-family: var(--lc-font-mono)") && header_rule.contains("font-size: var(--lc-text-mono-label)"));
    near(drawn_size(&rt, &head), token_px("text-mono-label"), "row number face");
    near(drawn_size(&rt, &boolean), css_face(".lc-sheet__grid", "font-size"), "Boolean face");
    near(drawn_size(&rt, &number), css_face(".lc-sheet__grid", "font-size"), "number face");
    near(drawn_size(&rt, &formula), css_face(".lc-sheet__cell.is-formula", "font-size"), "formula face");
    assert!(css_rule(".lc-sheet__cell.is-boolean").contains("text-align: center"));
    assert!(css_rule(".lc-sheet__cell.is-number").contains("text-align: right"));
    assert!((glyph_mid_x(&rt, &boolean) - boolean.rect[2] * 0.5).abs() < 1.8, "Boolean ink is centred");
    assert!(glyph_mid_x(&rt, &number) > number.rect[2] * 0.75, "number ink is on the right");
    assert!(glyph_mid_x(&rt, &head) > head.rect[2] * 0.5, "row-number ink is on the right");
}

// shell.css:21368–21383 — a forced narrow file viewer makes additional sheet pills wrap.
#[test]
fn sheet_tabs_wrap_with_the_css_gap_without_shrinking_their_pills() {
    let dir = temp("sheet-wrap");
    let mut book = sample(2);
    for name in ["A second long year of detailed notes and a complete review pass", "Notes continued"] {
        book.sheets.push(SheetTable { name: name.into(), rows: vec![], more_rows: 0, more_columns: 0 });
    }
    let rt = window(&dir, book, (1100.0, 720.0));
    let first = item(&rt, "sheet/tab/0");
    let third = item(&rt, "sheet/tab/2");
    let gap = px(css_rule(".lc-sheet__tabs"), "gap:");
    near(first.rect[0], third.rect[0], "the third tab starts the next row");
    near(third.rect[1] - first.rect[1] - first.rect[3], gap, "gap between wrapped tab rows");
    near(third.rect[3], px(css_rule(".lc-sheet__tab"), "height:"), "wrapped tab keeps its height");
}

#[cfg(feature = "tooling")]
#[test]
#[ignore = "Job 156 sheet capture: set LOCUST_JOB156_SHEET_PNG, LOCUST_JOB156_SHEET_MODE and LOCUST_JOB156_THEME"]
fn render_job156_sheet_on_its_own_ground() {
    let Ok(out) = std::env::var("LOCUST_JOB156_SHEET_PNG") else { return };
    let mode = std::env::var("LOCUST_JOB156_SHEET_MODE").unwrap_or_else(|_| "full".into());
    let theme = std::env::var("LOCUST_JOB156_THEME").unwrap_or_else(|_| "dark".into());
    thread_local! {
        static CAPTURE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }
    CAPTURE.with(|c| *c.borrow_mut() = mode.clone());
    let dir = temp("sheet-ref");
    let folder = dir.0.clone();
    let app = rune::App::new(rune::tooling::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("SheetView", (408.0, 800.0), State::default, |s, cx| {
            let mode = CAPTURE.with(|m| m.borrow().clone());
            cx.focus_on_activation_keys();
            let p = Palette::new(cx.system_dark());
            let mut content = row().key("app-window").w_full().h_full();
            if mode.starts_with("compact") {
                let empty = mode == "compact-empty";
                let rows: Vec<String> = if empty { vec!["+".into()] } else {
                    (0..11).map(|i| if i == 0 { "+Category,Budgeted".into() } else { format!("+Item {i},{i}") }).collect()
                };
                let item = ledger::Item::Tool {
                    name: "edit".into(), summary: "budget.csv".into(), status: ledger::Status::Done,
                    detail: Box::new(ledger::ToolDetail {
                        id: "sheet-ref".into(), finished: true,
                        patch: Some(locust_core::activity_entries::Patch {
                            text: format!("--- /dev/null\n+++ b/budget.csv\n@@ -0,0 +1,{} @@\n{}", rows.len(), rows.join("\n")),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                };
                content = content.child(col().w_full().px(28.0).pt(16.0)
                    .fill(crate::window_glass::pane_ground(s, &p))
                    .child(crate::activity_drawers::activity_item(&item, &p, s, "sheet-ref")));
            } else {
                let viewport = cx.layout_with("app-window", |r| r[3]);
                content = content.children(crate::reply_actions::viewer_with_height(s, &p, viewport));
            }
            crate::window_glass::window_ground(content, s, &p)
        })
    }).init(move || {
        use SheetCellKind::*;
        let mut s = conversation_in(&folder);
        let mut book = budget();
        let rows = vec![
            vec![cell("Category", Text), cell("US Dollars", Text), cell("Paid?", Text), cell("Notes", Text)],
            vec![cell("Rent", Text), cell("1400.00", Number), cell("TRUE", Boolean), cell("", Text)],
            vec![cell("Total", Text), cell("=SUM(B2:B2)", Formula), cell("#N/A", Error),
                cell("A very long descriptive label that needs its complete contents in the title", Text)],
        ];
        book.sheets[0].rows = match mode.as_str() {
            "empty" => Vec::new(),
            "scroll" => (0..40).map(|i| {
                let mut row = rows[i % 3].clone();
                row.push(cell("A second long column for horizontal overflow", Text));
                row
            }).collect(),
            _ => rows,
        };
        if mode == "scroll" { book.sheets[0].more_rows = 5; }
        if mode == "no-sheets" { book.sheets.clear(); }
        if mode == "wrap" {
            for name in ["A second long year of detailed notes and a complete review pass", "Notes continued"] {
                book.sheets.push(SheetTable { name: name.into(), rows: vec![], more_rows: 0, more_columns: 0 });
            }
        }
        keep(&folder, "budget.xlsx", book);
        s.file_view = Some((crate::reply_actions::FileTarget { path: "budget.xlsx".into(), start: 0, end: 0 }, Ok("sheet-ref".into())));
        s
    }).tab_visits_controls(true).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let mut args = vec!["--snap", &out, "--at", "0.5", "--scale", "1", "--theme", &theme];
    let script = std::env::var("LOCUST_JOB156_SHEET_SCRIPT").ok();
    if let Some(script) = &script { args.extend(["--script", script]); }
    let tree = std::env::var("LOCUST_JOB156_SHEET_TREE").ok();
    if let Some(tree) = &tree { args.extend(["--tree", tree]); }
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.into_iter().map(str::to_owned).collect()));
}
