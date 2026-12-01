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
    let mut rt = rune::Runtime::new(
        s,
        |s, _| row().w_full().h_full().children(crate::reply_actions::viewer_on(s, &Palette::new(true), "darwin", &[])),
        size,
        rune::Env::new(true, 1.0),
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
    near(viewport[2], 308.0, "the file-reader pane leaves its own 16pt on either side");
    let corner = item(&rt, "sheet/corner").rect;
    let col = item(&rt, "sheet/col/A").rect;
    let row = item(&rt, "sheet/row/5").rect;
    let last = item(&rt, "sheet/col/F").rect;
    assert!(last[0] + last[2] > viewport[0] + viewport[2], "fixture must overflow sideways: {last:?} vs {viewport:?}");
    // Target the real scroll viewport by key, rather than a pointer that might hit overlapping viewer chrome.
    rt.update(|_, tx| tx.scroll_to_instant("sheet/grid", 120.0, 0.0));
    rt.frame(0.016);
    let moved = item(&rt, "sheet/col/A");
    assert!(moved.rect[0] < col[0] - 2.0, "letters move sideways with cells: {:?} vs {col:?}", moved.rect);
    near(item(&rt, "sheet/corner").rect[0], corner[0], "corner stays on the left");
    near(item(&rt, "sheet/row/5").rect[0], row[0], "numbers stay on the left");
    rt.update(|_, tx| tx.scroll_to_instant("sheet/grid", 120.0, 155.0));
    rt.frame(0.016);
    assert!(item(&rt, "sheet/row/5").rect[1] < row[1] - 2.0, "row numbers move vertically with cells");
    near(item(&rt, "sheet/col/A").rect[1], col[1], "letters stay on top");
    near(item(&rt, "sheet/corner").rect[1], corner[1], "corner stays on top");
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
