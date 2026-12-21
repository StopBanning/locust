//! A spreadsheet in the viewer, drawn as one (Electron `SheetView.tsx`, 0.364): column letters across the top, row
//! numbers down the side, and a tab per sheet below the grid where Excel and Sheets keep theirs. Numbers sit right; a
//! formula the file holds no result for is shown as the formula, muted, with one line saying why (nothing here works a
//! formula out). Every bound the reader applied (`office::read_xlsx`, `office::read_csv`) is said under the grid. Cell
//! text is drawn as text: nothing in a cell is markup.
use super::*;
use crate::office::{SheetCellKind, SheetTable, Workbook};
use rune::TextStyle;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// Said once under a grid holding a formula with no stored result.
pub(super) const FORMULA_SAID: &str = "A formula the file holds no result for is shown as written; Excel or Sheets works it out.";

// shell.css:21304–21365; measured corner width includes the inner rule.
// .lc-sheet__scroll max-height: calc(100vh - 220px) (shell.css:21284–21292).
const VIEWPORT_CLEARANCE: f32 = 220.0;
/// SheetView.tsx:20,28: preview the first eight rows inside a document fold.
const COMPACT_ROWS: usize = 8;
const ROW_NUMBER_MIN: f32 = 34.0;
const CELL_WIDTH_MAX: f32 = 280.0;
const HEAD_V_PAD: f32 = 2.0;
const CELL_V_PAD: f32 = 4.0;
const HEAD_H_PAD: f32 = 8.0;
const CELL_H_PAD: f32 = 10.0;
const HEADER_FACE: TextStyle = type_::AWAY_LINE.lh(type_::AWAY_LINE.size * type_::LEADING);
const FORMULA_FACE: TextStyle = type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING);
const CELL_FACE: TextStyle = type_::BODY.features("'tnum' 1");

type WorkbookKey = (std::path::PathBuf, String);

/// What `read_document` read of each workbook it opened, by folder and path, for the viewer to draw as a grid.
static READ: LazyLock<Mutex<HashMap<WorkbookKey, Workbook>>> = LazyLock::new(Default::default);

/// The sheet each open workbook shows, by folder and path: its tabs choose it.
static SHOWN: LazyLock<Mutex<HashMap<WorkbookKey, usize>>> = LazyLock::new(Default::default);

/// Keep the workbook read at `path` in `folder`, for [`grid`]; it opens on its first sheet.
pub(super) fn keep(folder: &std::path::Path, path: &str, book: Workbook) {
    let key = (folder.to_path_buf(), path.to_owned());
    READ.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone(), book);
    SHOWN.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
}

/// What lay past the bounds and why a formula shows as written, in one line, or nothing when there is neither.
fn note(sheet: &SheetTable, more_sheets: usize, compact: bool) -> Option<String> {
    let count = |n: usize, one: &str, many: &str| (n > 0).then(|| format!("{n} more {}", if n == 1 { one } else { many }));
    let parts: Vec<String> = [
        count(sheet.more_rows + if compact { sheet.rows.len().saturating_sub(COMPACT_ROWS) } else { 0 }, "row", "rows"),
        count(sheet.more_columns, "column", "columns"),
        count(more_sheets, "sheet", "sheets"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let formulas = !compact && sheet.rows.iter().flatten().any(|c| c.kind == SheetCellKind::Formula);
    let mut said = String::new();
    if !parts.is_empty() {
        said = format!("{} {}", parts.join(" · "), if compact { "in the file." } else { "not shown here." });
    }
    if formulas {
        if !said.is_empty() {
            said.push(' ');
        }
        said.push_str(FORMULA_SAID);
    }
    (!said.is_empty()).then_some(said)
}

/// The workbook at `path` in the viewer, as its grid (`SheetView`), when the viewer read one; `None` leaves its text.
pub(super) fn grid(s: &State, path: &str, p: &Palette, viewport_height: Option<f32>) -> Option<El> {
    let folder = crate::reply_actions::viewer_folder(s)?;
    let key = (folder, path.to_owned());
    let book = READ.lock().unwrap_or_else(|e| e.into_inner()).get(&key).cloned()?;
    let shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).get(&key).copied().unwrap_or(0);
    Some(sheet_view(&book, shown, Some(key), p, viewport_height))
}

/// DocPreview.tsx:125–128 uses the same grid as FileViewer, in compact mode.
pub(super) fn compact(book: &Workbook, p: &Palette) -> El {
    col().w_full().child(sheet_view(book, 0, None, p, None))
}

#[derive(Clone, Copy)]
enum Mode { Viewer { viewport_height: Option<f32> }, Compact }

impl Mode {
    fn compact(self) -> bool { matches!(self, Self::Compact) }

    fn key(self, kind: &str) -> String {
        let prefix = if self.compact() { "activity-sheet-preview" } else { "sheet" };
        if kind.is_empty() { prefix.to_owned() } else { format!("{prefix}/{kind}") }
    }
}

fn sheet_view(book: &Workbook, shown: usize, key: Option<WorkbookKey>, p: &Palette, viewport_height: Option<f32>) -> El {
    let mode = if key.is_some() { Mode::Viewer { viewport_height } } else { Mode::Compact };
    let Some(last) = book.sheets.len().checked_sub(1) else {
        return sheet_note("This workbook has no sheets.".into(), p, mode);
    };
    let shown = shown.min(last);
    let sheet = &book.sheets[shown];
    let theme = crate::look::controls::Look::of(p).t;
    // .lc-sheet is a 6px stack; a short workbook needn't fill the viewer's available height.
    let mut view = col().key(mode.key("")).w_full().gap(theme.px("space-3")).min_h(0.0);
    if matches!(mode, Mode::Viewer { viewport_height: None }) {
        view = view.shrink();
    }
    if sheet.rows.is_empty() {
        view = view.child(sheet_note(format!("{} is empty.", sheet.name), p, mode));
    } else {
        view = view.child(sheet_grid(sheet, p, mode));
    }
    // Below the grid, as Excel keeps them; a workbook of one sheet has none.
    if let Some(key) = key.filter(|_| book.sheets.len() > 1) {
        let mut tabs = row().key("sheet/tabs").role("tablist").label("Sheets").gap(4.0).w_full().flex_wrap();
        // The hover declaration replaces bg-control with a transparent CSS surface. Composite the
        // surface in CSS sRGB on the actual Native viewer's bg-sidebar before setting Rune's hover fill.
        let hover = theme.color("hover-surface");
        // In Liquid glass there is no solid ground to composite it on, and the hover is the wash itself.
        let hover_fill = if p.glass { hover } else { css_surface_on(hover, p.sidebar) };
        for (i, one) in book.sheets.iter().enumerate() {
            let key = key.clone();
            // .lc-sheet__tab (shell.css:21374–21399): same ground even when selected.
            let picked = i == shown;
            let c = |name| theme.color(name);
            tabs = tabs.child(
                text(one.name.clone()).font(type_::BODY).color(c(if picked { "text-primary" } else { "text-secondary" }))
                    .key(format!("sheet/tab/{i}"))
                    .role("tab")
                    .label(one.name.clone())
                    .focusable(true)
                    .focus_selected(picked)
                    .focus_ring(2.0, 2.0, c("focus-ring"))
                    .cursor(rune::Cursor::Pointer)
                    .h(26.0)
                    .w(rune::text::advance(&one.name, type_::BODY) + 2.0 * (theme.px("space-4") + 1.0))
                    .px(theme.px("space-4"))
                    .py((26.0 - 2.0 - type_::BODY.size * type_::LEADING) / 2.0)
                    .radius(crate::look::shape::SHEET_VIEW_SHEET_PILL)
                    .border(1.0, c(if picked { "border-strong" } else { "border-control" }))
                    .border_layout()
                    .fill(c("bg-control"))
                    .hover(hover_fill)
                    .hover_border(c(if picked { "border-strong" } else { "border-hover" }))
                    .on_press(move |s: &mut State| choose_sheet(s, &key, i)),
            );
        }
        view = view.child(tabs);
    }
    if let Some(said) = note(sheet, book.more_sheets, mode.compact()) {
        view = view.child(sheet_note(said, p, mode));
    }
    view
}

fn choose_sheet(s: &State, key: &WorkbookKey, index: usize) {
    // A retained click from a viewer that was closed or replaced can't change this workbook.
    let current = s.file_view.as_ref().filter(|(_, body)| body.is_ok()).map(|(target, _)| target.path.as_str());
    let folder = selected_conversation(s).and_then(|(teammate, _)| teammate.folder.as_deref());
    if current != Some(key.1.as_str()) || folder.map(std::path::Path::new) != Some(key.0.as_path()) {
        return;
    }
    SHOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone(), index);
}

/// CSS blends the sRGB hover surface with the pane underneath (shell.css:21386–21389).
fn css_surface_on(surface: rune::Color, ground: rune::Color) -> rune::Color {
    use rune::color::{srgb_decode, srgb_encode};
    let blend = |under, over| srgb_decode(srgb_encode(under) * (1.0 - surface.a) + srgb_encode(over) * surface.a);
    rune::Color { r: blend(ground.r, surface.r), g: blend(ground.g, surface.g), b: blend(ground.b, surface.b), a: 1.0 }
}

fn sheet_note(said: String, p: &Palette, mode: Mode) -> El {
    text(said).key(mode.key("note")).font(type_::BODY).color(p.muted).pretty_lines()
}

fn cell_face(kind: SheetCellKind) -> TextStyle {
    if kind == SheetCellKind::Formula { FORMULA_FACE } else { CELL_FACE }
}

// CSS white-space: nowrap collapses the CSS space characters, but not a non-breaking space.
fn one_line(value: &str) -> std::borrow::Cow<'_, str> {
    let bytes = value.as_bytes();
    if bytes.first() != Some(&b' ') && bytes.last() != Some(&b' ')
        && !bytes.windows(2).any(|p| p == b"  ")
        && !bytes.iter().any(|b| matches!(b, b'\t' | b'\n' | b'\r' | 0x0c))
    {
        return std::borrow::Cow::Borrowed(value);
    }
    let mut line = String::with_capacity(value.len());
    for part in value.split([' ', '\t', '\n', '\r', '\u{000C}']).filter(|part| !part.is_empty()) {
        if !line.is_empty() { line.push(' '); }
        line.push_str(part);
    }
    std::borrow::Cow::Owned(line)
}

fn sheet_grid(sheet: &SheetTable, p: &Palette, mode: Mode) -> El {
    let rows = if mode.compact() { &sheet.rows[..sheet.rows.len().min(COMPACT_ROWS)] } else { &sheet.rows };

    let theme = crate::look::controls::Look::of(p).t;
    let hairline = theme.color("border-hairline");
    let ruled = |e: El| e.border_sides([0.0, 1.0, 1.0, 0.0], hairline).border_layout();

    // Letter headers and each cell's one-line content determine the shared column widths.
    let letters: Vec<_> = (0..sheet.rows[0].len()).map(crate::office::column_name).collect();
    let mut widths: Vec<_> = letters.iter()
        .map(|name| rune::text::advance(name, HEADER_FACE) + 2.0 * HEAD_H_PAD + 1.0)
        .collect();
    let number_w = ROW_NUMBER_MIN;
    let mut grid_h = 2.0 * HEAD_V_PAD + HEADER_FACE.size * type_::LEADING + 1.0;
    let heights: Vec<_> = rows.iter().map(|cells| {
        let mut h = HEADER_FACE.size * type_::LEADING + 2.0 * HEAD_V_PAD;
        for (cell, width) in cells.iter().zip(&mut widths) {
            let face = cell_face(cell.kind);
            // CSS whitespace collapses inside a nowrap cell, while its title keeps the full value.
            let line = one_line(&cell.text);
            *width = width.max((rune::text::advance(&line, face) + 2.0 * CELL_H_PAD + 1.0).min(CELL_WIDTH_MAX));
            h = h.max(face.size * type_::LEADING + 2.0 * CELL_V_PAD);
        }
        grid_h += h + 1.0;
        h + 1.0
    }).collect();

    let head = |words: String, key: String, w: f32, h: f32, align, role| {
        ruled(text(words).key(key).role(role).font(HEADER_FACE).color(p.muted)
            .w(w).h(h).align(align).px(HEAD_H_PAD)
            .py((h - 1.0 - HEADER_FACE.size * type_::LEADING) / 2.0).fill(p.raised))
    };
    let header_h = 2.0 * HEAD_V_PAD + HEADER_FACE.size * type_::LEADING + 1.0;
    // The sticky top row carries the corner vertically. Its child sticks left independently.
    let mut columns = row().key(mode.key("columns")).role("row").sticky_top(0.0).child(
        ruled(el().w(number_w).h(header_h).fill(p.raised)).key(mode.key("corner")).sticky_left(0.0).a11y_hidden(),
    );
    for (name, w) in letters.iter().zip(&widths) {
        columns = columns.child(head(name.clone(), mode.key(&format!("col/{name}")), *w, header_h, Align::Center, "columnheader"));
    }
    let grid_w = number_w + widths.iter().sum::<f32>();
    let mut table = col().role("table").label(sheet.name.clone()).min_w(grid_w).w(grid_w).child(columns);
    for (r, (cells, h)) in rows.iter().zip(heights).enumerate() {
        let number = r + 1;
        let mut line = row().role("row").child(
            head(number.to_string(), mode.key(&format!("row/{number}")), number_w, h, Align::End, "rowheader").sticky_left(0.0),
        );
        for (column, ((cell, letter), w)) in cells.iter().zip(&letters).zip(&widths).enumerate() {
            let (kind, align, ink) = match cell.kind {
                SheetCellKind::Text => ("text", Align::Start, p.text),
                SheetCellKind::Number => ("number", Align::End, p.text),
                SheetCellKind::Formula => ("formula", Align::Start, p.muted),
                SheetCellKind::Boolean => ("boolean", Align::Center, p.text),
                SheetCellKind::Error => ("error", Align::Start, theme.color("red-text")),
            };
            let key = if mode.compact() { format!("sheet-{kind}/{column}") }
                else { mode.key(&format!("{letter}{number}/{kind}")) };
            // nowrap still collapses HTML whitespace; retain the unmodified value in the title.
            let mut e = text(one_line(&cell.text).into_owned()).key(key).role("cell")
                .font(cell_face(cell.kind)).color(ink).w(*w).h(h).align(align)
                .px(CELL_H_PAD).py((h - 1.0 - cell_face(cell.kind).size * type_::LEADING) / 2.0).truncate();
            if cell.text.encode_utf16().count() > 24 {
                e = e.help(cell.text.clone());
            }
            line = line.child(ruled(e));
        }
        table = table.child(line);
    }
    // Shell.css:21284–21292. Width is this pane's, not the table's. Compact has no height cap.
    let radius = theme.px("radius-control");
    let frame = col().min_h(0.0).w_full()
        .radius(radius).border(1.0, hairline).border_layout().clip_rounded(radius);
    // CSS clips scroll content to the inside of the border. If these share an element,
    // Rune clips at the outer box and scrolled words leak over the one-point rule.
    let viewport = col().key(mode.key("viewport")).grow(1.0).w_full().min_h(0.0).child(table);
    match mode {
        Mode::Compact => frame.h(grid_h + 2.0).key(mode.key("scroll")).child(viewport.scroll_x()),
        Mode::Viewer { viewport_height } => {
            let frame = frame.key(mode.key("grid")).child(viewport.scroll_xy());
            match viewport_height {
                // An explicit bounded basis keeps flex from shrinking the oversized content a second time.
                Some(height) => frame.h((grid_h + 2.0).min((height - VIEWPORT_CLEARANCE).max(0.0))),
                None => frame.h(grid_h + 2.0).shrink(),
            }
        }
    }
}

#[cfg(test)]
#[path = "sheet_view_tests.rs"]
mod sheet_view_tests;
