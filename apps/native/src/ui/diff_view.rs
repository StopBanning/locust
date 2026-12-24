//! One file's change, drawn as Electron's `DiffView.tsx` draws it for every place that shows a change: the Changes
//! panel, the review of a teammate's branch, the activity drawer, the approval card. The hunks come first two at a
//! time with the rest behind a button that names what remains, unchanged lines fold to a count, what changed within a
//! line is marked, and the last thing in the box is always a statement of completeness (`changes::completeness`),
//! ending, when the record is shorter than the change, with what the runtime counted in all. Silence after the last
//! row would read as "that was everything".
use super::*;
use crate::look::controls::Look;
use std::collections::HashSet;

/// What is open in the diffs that are not the Changes panel's: the files expanded past two hunks and the folds of
/// unchanged lines pressed open, each under the diff's own id.
#[derive(Default)]
pub(super) struct Folds {
    expanded: HashSet<String>,
    contexts: HashSet<(String, usize, usize)>,
}

/// Where a diff keeps what is open in it: the Changes panel keeps its own, by file; any other diff, by id.
#[derive(Clone)]
pub(super) enum Place {
    Panel(usize),
    Beside { file: usize, diff_width: f32 },
    Free(String),
}

impl Place {
    /// A diff in a drawer, a review or a card, identified by where it is and what it says, so two changes to one
    /// path do not share their folds.
    pub(super) fn of(whose: &str, f: &changes::File) -> Place {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        format!("{:?}", f.hunks).hash(&mut hasher);
        Place::Free(format!("{whose}/{}/{:x}", f.path, hasher.finish()))
    }
    fn expanded(&self, s: &State) -> bool {
        match self {
            Place::Panel(i) | Place::Beside { file: i, .. } => s.changes.expanded.contains(i),
            Place::Free(id) => s.diff_folds.expanded.contains(id),
        }
    }
    fn expand(&self, s: &mut State) {
        match self {
            Place::Panel(i) | Place::Beside { file: i, .. } => {
                s.changes.expanded.insert(*i);
            }
            Place::Free(id) => {
                s.diff_folds.expanded.insert(id.clone());
            }
        }
    }
    fn fold_open(&self, s: &State, hunk: usize, start: usize) -> bool {
        match self {
            Place::Panel(i) | Place::Beside { file: i, .. } => s.changes.contexts.contains(&(*i, hunk, start)),
            Place::Free(id) => s.diff_folds.contexts.contains(&(id.clone(), hunk, start)),
        }
    }
    fn open_fold(&self, s: &mut State, hunk: usize, start: usize) {
        match self {
            Place::Panel(i) | Place::Beside { file: i, .. } => {
                s.changes.contexts.insert((*i, hunk, start));
            }
            Place::Free(id) => {
                s.diff_folds.contexts.insert((id.clone(), hunk, start));
            }
        }
    }
}

// .lc-diff, shell.css:2480-2487. The token supplies the size for both appearances.
fn diff_font(l: &Look) -> rune::TextStyle {
    let size = l.t.px("text-mono-caption");
    rune::TextStyle { size, line_height: size * 1.85, ..type_::SIDEBAR_MONO_CAPTION }
}

fn control(l: &Look, key: &str, words: &str) -> El {
    row().w_full().center_y().key(key).label(words.to_owned()).role("button")
        .focusable(true).focus_ring(1.0, -1.0, l.c("focus-ring"))
        .hover_group().hover(l.c("hover-surface"))
        // Unlike the note affordance, the diff's fold/expand has no CSS hover transition (shell.css:2658–2677).
        .hover_motion(rune::Curve::Instant, rune::Curve::Instant).px(l.t.px("space-5"))
}

fn control_ink(l: &Look, words: impl Into<String>) -> El {
    text(words.into()).font(diff_font(l)).color(l.c("text-muted")).group_color(l.c("text-secondary"))
}

fn fold_button(l: &Look, key: &str, hidden: usize) -> El {
    let words = unchanged(hidden);
    // One 82px mark with 0.1em tracking (shell.css:2679–2684).
    let style = diff_font(l);
    let mark = control_ink(l, "⋯").font(style.tracking(style.size * 0.1));
    control(l, key, &words).py(l.t.px("space-1")).gap(l.t.px("space-4"))
        .child(row().w(82.0).justify_center().child(mark))
        .child(control_ink(l, words))
}

fn hunk_header(l: &Look, hunk: &changes::Hunk) -> El {
    let mut band = row().w_full().px(l.t.px("space-5"))
        .py(l.t.px("space-1") + 1.0).gap(l.t.px("space-5")).center_y()
        .border_sides([1.0, 0.0, 1.0, 0.0], l.c("border-hairline")).fill(l.c("diff-hunk-bg"))
        .child(text(hunk.range()).font(diff_font(l)).color(l.c("text-muted")));
    if !hunk.heading.is_empty() {
        band = band.child(text(hunk.heading.clone()).font(diff_font(l)).color(l.c("text-muted")).wrap_anywhere().shrink());
    }
    band
}

fn unchanged(hidden: usize) -> String {
    if hidden == 1 { "1 unchanged line".into() } else { format!("{hidden} unchanged lines") }
}

// DiffView.tsx:93–107 paints both sides together; codeColors.ts:101,158–160 declines an oversized
// source. JavaScript counts UTF-16 units, so a surrogate pair counts twice.
fn colour_hunk(lang: Option<&str>, before: &str, after: &str) -> [std::rc::Rc<[rune_kit::syntax::Highlight]>; 2] {
    const MAX_COLOURED_CHARACTERS: usize = 60_000;
    let within_limit = |code: &str| code.encode_utf16().take(MAX_COLOURED_CHARACTERS + 1).count()
        <= MAX_COLOURED_CHARACTERS;
    if !within_limit(before) || !within_limit(after) {
        return std::array::from_fn(|_| std::rc::Rc::from([]));
    }
    let paint = |code: &str| {
        use rune_kit::syntax::{Paint, Syntax};
        let highlighted = rune_kit::syntax::highlight(lang, code);
        // The pinned TypeScript/TSX grammar scopes the built-in types as constants.
        // codeColors.ts:26–27,59–63,140–143; shell.css:1552. Leave the scanner's
        // other Type tokens alone rather than treating all names as constants.
        if !matches!(lang, Some("ts" | "tsx" | "mts" | "cts" | "typescript")) {
            return highlighted;
        }
        highlighted.iter().map(|(range, paint)| {
            let paint = if *paint == Paint::Kind(Syntax::Type)
                && matches!(&code[range.clone()],
                    "any" | "bigint" | "boolean" | "never" | "number" | "object" | "string" | "symbol" | "unknown")
            {
                Paint::Kind(Syntax::Number)
            } else {
                *paint
            };
            (range.clone(), paint)
        }).collect()
    };
    [paint(before), paint(after)]
}

/// The file's hunks and its foot. `notes` is the folder and whether a note can be written on a row (review notes);
/// `copy` is the Copy control the caller draws for the code as it reads after the change, if it offers one.
/// `reported` is what the runtime counted across the whole change, before the record bounded it.
pub(super) fn diff_view(
    s: &State,
    place: Place,
    f: &changes::File,
    truncated: bool,
    reported: Option<(usize, usize)>,
    notes: (Option<&str>, bool),
    copy: Option<El>,
    p: &Palette,
) -> El {
    let l = Look::of(p);
    let mut out = col().w_full().key("diff-view")
        .py(1.0).fill(l.c("diff-surface")).border_sides([1.0, 0.0, 1.0, 0.0], l.c("border-hairline"));
    // DiffView.tsx:53 labels each file's region. The Activity fold reserves the
    // region role for document previews (activity_drawers.rs:1463,1482).
    if matches!(place, Place::Panel(_) | Place::Beside { .. }) {
        out = out.role("region").label(format!("Changes to {}", f.path));
    }
    let shown = if place.expanded(s) { f.hunks.len() } else { 2.min(f.hunks.len()) };
    let lang = crate::reply_actions::language_of_path(&f.path);
    for (j, h) in f.hunks.iter().take(shown).enumerate() {
        out = out.child(hunk_header(&l, h).key(format!("diff-hunk-{j}")));
        let (before, after) = h.sides();
        let [bh, ah] = colour_hunk(lang.as_deref(), &before, &after);
        let mut offsets = (0, 0);
        let mut hidden = 0;
        let keep_mask = changes::kept_context(&h.rows);
        let marks = changes::paired_spans(&h.rows);
        for (k, r) in h.rows.iter().enumerate() {
            let offset = if r.kind == '-' { offsets.0 } else { offsets.1 };
            if r.kind != '+' {
                offsets.0 += r.text.len() + 1
            }
            if r.kind != '-' {
                offsets.1 += r.text.len() + 1
            }
            let run_start = {
                let mut start = k;
                while start > 0 && !keep_mask[start - 1] {
                    start -= 1;
                }
                start
            };
            let keep = keep_mask[k] || place.fold_open(s, j, run_start);
            if !keep {
                hidden += 1;
                continue;
            }
            if hidden > 0 {
                let start = k - hidden;
                let at = place.clone();
                out = out.child(fold_button(&l, &format!("diff-fold-{j}-{start}"), hidden).on_press(move |s: &mut State| at.open_fold(s, j, start)));
                hidden = 0;
            }
            let line = painted_code_row(r, &r.text, offset, if r.kind == '-' { &bh } else { &ah },
                marks[k].as_deref(), p, match &place {
                    Place::Beside { diff_width, .. } => Some(*diff_width),
                    _ => None,
                })
                .key(format!("diff-row-{j}-{k}"));
            out = crate::diff_notes_ui::append_noted_row(out, s, notes.0, notes.1, &f.path, r, line, p);
        }
        if hidden > 0 {
            let start = h.rows.len() - hidden;
            let at = place.clone();
            out = out.child(fold_button(&l, &format!("diff-fold-{j}-{start}"), hidden).on_press(move |s: &mut State| at.open_fold(s, j, start)));
        }
    }
    let more = shown < f.hunks.len();
    let statement = changes::completeness(f, shown, truncated && !more);
    let mut foot = row().w_full().key("diff-foot").pt(1.0).center_y().justify_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"));
    let pad = l.t.px("space-5");
    if more {
        let at = place.clone();
        foot = foot.child(control(&l, "diff-expand", &statement).px(pad)
            .py(l.t.px("space-4")).justify_center().child(control_ink(&l, statement).wrap().shrink())
            .on_press(move |s: &mut State| at.expand(s)));
    } else {
        let (said, marks) = reported_counts(p, statement, reported.filter(|_| truncated));
        foot = foot.child(row().w_full().px(pad).py(l.t.px("space-4")).justify_center()
            .child(rune::rich(said, marks).font(diff_font(&l)).color(l.c("text-muted")).shrink()));
    }
    if let Some(copy) = copy {
        foot = foot.child(row().key("diff-copy-slot").pin(None, Some(0.0), Some(l.t.px("space-3")), Some(0.0))
            .center_y().child(copy.h(26.0).min_w(26.0).px(5.0).gap(4.0).center()
                .focusable(true).label(format!("Copy the new code in {}", f.path))));
    }
    out.child(foot)
}

// DiffView.tsx:74–82 keeps the muted sentence together for wrapping, with LineCounts' own
// inks inside it (shell.css:2650–2656), not one muted string for the entire receipt.
fn reported_counts(p: &Palette, mut statement: String, reported: Option<(usize, usize)>) -> (String, Vec<rune::Span>) {
    let mut marks = Vec::new();
    if let Some((added, removed)) = reported {
        statement.push_str(" · the runtime counted ");
        for (count, sign, added) in [(added, '+', true), (removed, '−', false)] {
            if count == 0 {
                continue;
            }
            if !marks.is_empty() {
                statement.push(' ');
            }
            let start = statement.len();
            statement.push(sign);
            statement.push_str(&count.to_string());
            marks.push(rune::Span::new(start, statement.len()).color(crate::changes_panel::line_count_ink(p, added)));
        }
        statement.push_str(" in all");
    }
    (statement, marks)
}

/// The dark theme's grounds under a changed line and under its changed words, stronger than Electron's, whose changed
/// lines sit about 12 steps off the panel (KNOWN-DIFFERENCES, 23 Dec: Claude Code's stand out at a glance). Each is
/// Electron's own ground moved an eighth of the way to its mark. The light theme keeps Electron's: any stronger and
/// the code's inks fall under 4.5 to 1.
const DARK_ADDED: &str = "#1f3524";
const DARK_ADDED_WORDS: &str = "#2b5033";
const DARK_REMOVED: &str = "#402121";
const DARK_REMOVED_WORDS: &str = "#5c2c2f";
/// Line numbers, comments and punctuation on those grounds, 5.3 to 1 or better on a changed line.
const DARK_QUIET: &str = "#a3a5a2";
/// The bar down a changed line's left edge: whole for an added line, hatched for a removed one, so the two are told
/// apart without their colours.
const EDGE: f32 = 4.0;
const HATCHES_A_LINE: usize = 4;

/// The ground of a changed line, or of the words in it that changed.
pub(super) fn changed_ground(l: &Look, dark: bool, added: bool, words: bool) -> Color {
    match (dark, added, words) {
        (true, true, false) => color(DARK_ADDED),
        (true, true, true) => color(DARK_ADDED_WORDS),
        (true, false, false) => color(DARK_REMOVED),
        (true, false, true) => color(DARK_REMOVED_WORDS),
        (false, true, false) => l.c("diff-add-bg"),
        (false, true, true) => l.c("diff-add-word"),
        (false, false, false) => l.c("diff-del-bg"),
        (false, false, true) => l.c("diff-del-word"),
    }
}

fn edge(l: &Look, added: bool, line: &str) -> El {
    let bar = row().key("diff-edge").pin(Some(0.0), Some(0.0), None, Some(0.0)).w(EDGE).a11y_hidden();
    if added {
        return bar.fill(l.c("diff-add-mark"));
    }
    // A wrapped line is a whole number of lines tall, so the hatch meets the next removed line's without a step. It is
    // drawn for the most lines this text can wrap onto and cut at the row's own foot.
    const NARROWEST_WRAP: usize = 24;
    const MOST_LINES: usize = 200;
    let step = diff_font(l).line_height / HATCHES_A_LINE as f32;
    let lines = (line.len() / NARROWEST_WRAP + 1).min(MOST_LINES);
    let mut hatch = rune::Shape::new();
    for k in 0..=(lines * HATCHES_A_LINE) {
        let top = k as f32 * step - EDGE;
        hatch = hatch.fill([[0.0, top + EDGE], [EDGE, top], [EDGE, top + step / 2.0], [0.0, top + EDGE + step / 2.0]],
            l.c("diff-del-mark"));
    }
    bar.clip_rounded(0.0).shape(hatch)
}

pub(super) fn code_row(
    r: &changes::Row,
    line: &str,
    offset: usize,
    highlights: &[rune_kit::syntax::Highlight],
    marks: Option<&[changes::Span]>,
    p: &Palette,
) -> El {
    painted_code_row(r, line, offset, highlights, marks, p, None)
}

fn painted_code_row(
    r: &changes::Row,
    line: &str,
    offset: usize,
    highlights: &[rune_kit::syntax::Highlight],
    marks: Option<&[changes::Span]>,
    p: &Palette,
    diff_width: Option<f32>,
) -> El {
    use rune_kit::syntax::{Paint, Syntax};
    let l = Look::of(p);
    let style = diff_font(&l);
    let ink = l.c(if r.kind == ' ' { "text-secondary" } else { "diff-code" });
    // diff.ts `pairedSpans`: the bytes of `line` that changed from the line it replaced, drawn on Electron's word
    // background (`--lc-diff-add-word`, `--lc-diff-del-word`).
    let marked = marks.map_or((0, 0), |spans| {
        let mut at = 0;
        let mut range = (0, 0);
        for span in spans {
            if span.changed {
                range = (at, at + span.text.len())
            }
            at += span.text.len();
        }
        range
    });
    let changed = r.kind != ' ';
    let word = changed_ground(&l, p.dark, r.kind == '+', true);
    let quiet = if changed && p.dark { color(DARK_QUIET) } else { l.c("text-muted") };
    let mut ink_spans = Vec::new();
    let mut piece = |spans: El, a: usize, b: usize, c: Color| -> El {
        let mut spans = spans;
        let cuts = [a, marked.0.clamp(a, b), marked.1.clamp(a, b), b];
        for w in 0..3 {
            let (x, y) = (cuts[w], cuts[w + 1]);
            if x >= y || !line.is_char_boundary(x) || !line.is_char_boundary(y) {
                continue;
            }
            if diff_width.is_some() {
                let span = rune::Span::new(x, y).color(c);
                ink_spans.push(if w == 1 { span.bg(word, 0.0) } else { span });
            } else {
                let t = text(line[x..y].to_owned()).font(style).color(c).wrap_anywhere().shrink().selectable(true);
                spans = spans.child(if w == 1 { t.fill(word).radius(crate::look::shape::DIFF_VIEW_CODE_ROW_CORNER) } else { t });
            }
        }
        spans
    };
    let (fill, sign, sign_tone) = match r.kind {
        '+' => (changed_ground(&l, p.dark, true, false), "+", l.c("diff-add-mark")),
        '-' => (changed_ground(&l, p.dark, false, false), "−", l.c("diff-del-mark")),
        _ => (l.c("diff-surface"), "", Color::TRANSPARENT),
    };
    let mut spans = row().key("diff-code").grow(1.0).min_w(0.0).gap(0.0)
        .items_start().flex_wrap().pr(l.t.px("space-6"));
    let mut cursor = 0;
    for (range, paint) in highlights {
        let a = range
            .start
            .max(offset)
            .saturating_sub(offset)
            .min(line.len());
        let b = range.end.saturating_sub(offset).min(line.len());
        if a >= b || a < cursor || !line.is_char_boundary(a) || !line.is_char_boundary(b) {
            continue;
        }
        if cursor < a {
            spans = piece(spans, cursor, a, ink)
        }
        let c = match paint {
            Paint::Color(c) => *c,
            // The Electron grammar is Shiki and ours is Rune's scanner; use the same CSS ink
            // for the kinds both recognise (shell.css:1544–1561).
            Paint::Kind(Syntax::Comment | Syntax::Punctuation) => quiet,
            Paint::Kind(Syntax::String | Syntax::Inserted) => l.c("green-text"),
            Paint::Kind(Syntax::Number) => l.c("amber-text"),
            Paint::Kind(Syntax::Keyword | Syntax::Type) => l.c("violet-text"),
            Paint::Kind(Syntax::Function) => l.c("blue-text"),
            Paint::Kind(Syntax::Parameter) => l.c("text-primary"),
            Paint::Kind(Syntax::Deleted) => l.c("red-text"),
            _ => ink,
        };
        spans = piece(spans, a, b, c);
        cursor = b;
    }
    if cursor < line.len() {
        spans = piece(spans, cursor, line.len(), ink)
    }
    // The two numbers and the sign occupy the fixed tracks of the grid.
    // shell.css:2500–2505.
    const NUMBER_GUTTER: f32 = 44.0;
    const SIGN_GUTTER: f32 = 18.0;
    if let Some(width) = diff_width {
        // DiffView.tsx's code cell is a single text flow. Use the grid's whole
        // remaining column before wrapping it (shell.css:2500–2505,2623–2629),
        // not the intrinsic width of an individual token.
        let code_width = (width - 2.0 * NUMBER_GUTTER - SIGN_GUTTER - l.t.px("space-6")).max(0.0);
        spans = spans.child(rune::rich(line.to_owned(), ink_spans).font(style).color(ink)
            .w(code_width).min_w(0.0).wrap_anywhere().selectable(true));
    }
    let number_ink = if changed && p.dark { color(DARK_QUIET) } else { l.c("diff-gutter") };
    let gutter = |key, n: Option<usize>| {
        row().w(NUMBER_GUTTER).key(key).justify_end().pr(9.0)
            .child(text(n.map(|n| n.to_string()).unwrap_or_default()).font(style).color(number_ink))
    };
    row().w_full().items_start().fill(fill)
        .children(changed.then(|| edge(&l, r.kind == '+', line)))
        .child(gutter("diff-old", r.old))
        .child(gutter("diff-new", r.new))
        .child(row().w(SIGN_GUTTER).key("diff-sign").justify_center().child(text(sign).font(style).color(sign_tone)))
        .child(spans)
}

#[cfg(test)]
#[path = "diff_view_ported_tests.rs"]
mod diff_view_ported_tests;

#[cfg(test)]
#[path = "diff_coloured_code_tests.rs"]
mod diff_coloured_code_tests;
