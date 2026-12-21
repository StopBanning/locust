//! A code file in the viewer, drawn better than Electron's on purpose (Colin, 21 Dec 2026: "absolutely code in the
//! file viewer", the look decided by the orchestrator; docs/KNOWN-DIFFERENCES.md "File viewer code"). Electron's
//! FileViewer (FileViewer.tsx:273,369) draws `<pre className="lc-viewer__code"><ColouredCode/></pre>`: the Shiki
//! colours (shell.css:1545–1561), mono 11.5 on a 1.6 line in the secondary ink (shell.css:21484–21492), and a long
//! line scrolls sideways. This keeps those colours, face and size and adds what a code reader has:
//! - each line's number, dim and right-aligned in a narrow gutter (`--lc-diff-gutter`, as the diff's numbers are);
//! - a long line wraps under itself, its wrapped part with no number, so nothing hides off the right edge;
//! - the file's language in the reply code block's corner chip (`.lc-code__lang`, shell.css:16284–16303) and the
//!   reply's Copy button (CopyButton.tsx), copying the whole file.
use super::*;

/// The gutter's room past its widest number, and the gap before the code (`--lc-space-4`).
const GUTTER_PAD: f32 = 4.0;

/// The colour Electron's viewer gives a token kind (shell.css:1545–1561), as the diff paints it (diff_view.rs).
pub(super) fn token_ink(l: &crate::look::controls::Look, paint: &rune_kit::syntax::Paint, ink: Color) -> Color {
    use rune_kit::syntax::{Paint, Syntax};
    match paint {
        Paint::Color(c) => *c,
        Paint::Kind(Syntax::Comment | Syntax::Punctuation) => l.c("text-muted"),
        Paint::Kind(Syntax::String | Syntax::Inserted) => l.c("green-text"),
        Paint::Kind(Syntax::Number) => l.c("amber-text"),
        Paint::Kind(Syntax::Keyword | Syntax::Type) => l.c("violet-text"),
        Paint::Kind(Syntax::Function) => l.c("blue-text"),
        Paint::Kind(Syntax::Parameter) => l.c("text-primary"),
        Paint::Kind(Syntax::Deleted) => l.c("red-text"),
        _ => ink,
    }
}

/// The coloured spans of one line that starts `offset` bytes into the file, from the whole file's highlights.
pub(super) fn line_spans(
    l: &crate::look::controls::Look,
    line: &str,
    offset: usize,
    highlights: &[rune_kit::syntax::Highlight],
    ink: Color,
) -> Vec<rune::Span> {
    let end = offset + line.len();
    highlights
        .iter()
        .filter(|(range, _)| range.end > offset && range.start < end)
        .filter_map(|(range, paint)| {
            let a = range.start.max(offset) - offset;
            let b = range.end.min(end) - offset;
            (a < b && line.is_char_boundary(a) && line.is_char_boundary(b))
                .then(|| rune::Span::new(a, b).color(token_ink(l, paint, ink)))
        })
        .collect()
}

/// The words in the language chip: Electron's `.lc-code__lang` shows the fence's own word, upper-cased by CSS.
pub(super) fn language_chip_words(path: &str) -> Option<String> {
    crate::reply_actions::language_of_path(path).map(|lang| lang.to_uppercase())
}

/// The code view: the chip and Copy above the lines, then every line from `first` with its number.
pub(super) fn code_view(
    s: &State,
    l: &crate::look::controls::Look,
    p: &Palette,
    target: &crate::reply_actions::FileTarget,
    body: &str,
    pane_width: f32,
) -> El {
    let language = crate::reply_actions::language_of_path(&target.path);
    let highlights = crate::reply_actions::highlight_reply_code(false, language.as_deref(), body);
    let font = type_::REPLY_CODE;
    let ink = l.c("text-secondary");
    let first = target.start.saturating_sub(4);
    let last_number = body.strip_suffix('\n').unwrap_or(body).split('\n').count();
    let digits = last_number.to_string().len() as f32;
    // Mono digits are 0.6em wide; the numbers sit right-aligned in just the room the widest needs.
    let gutter = (digits * font.size * 0.6 + GUTTER_PAD).ceil();
    let gap = l.t.px("space-4");
    let inset = l.t.px("space-5");
    let code_width = (pane_width - 2.0 * inset - gutter - gap - 1.0).max(40.0);

    let mut bar = row().key("file-reader/code-bar").w_full().justify_end().center_y().gap(l.t.px("space-3"))
        .mb(l.t.px("space-3"));
    if let Some(words) = language_chip_words(&target.path) {
        // .lc-code__lang (shell.css:16284–16303): mono label, hairline, raised fill, muted ink.
        bar = bar.child(
            text(words.clone()).key("file-reader/language").label(format!("Language: {words}"))
                .font(type_::REPLY_CODE_BADGE).color(l.c("text-muted"))
                .py(1.0).px(l.t.px("space-3")).radius(crate::look::shape::CODE_LANGUAGE_CHIP_CORNER)
                .fill(l.c("bg-raised-2")).border(1.0, l.c("border-hairline")),
        );
    }
    bar = bar.child(
        crate::reply_actions::copy_button(s.copy_feedback.as_ref(), body.to_owned(), p).key("file-reader/copy"),
    );

    let mut lines = col().key("file-reader/lines").w_full();
    let mut offset = 0;
    // A file's closing line break ends its last line; it does not start one more.
    let body_lines = body.strip_suffix('\n').unwrap_or(body);
    for (i, line) in body_lines.split('\n').enumerate() {
        let start = offset;
        offset += line.len() + 1;
        if i < first {
            continue;
        }
        let line = line.strip_suffix('\r').unwrap_or(line);
        let number = i + 1;
        let picked = (target.start..=target.end).contains(&number);
        let spans = line_spans(l, line, start, &highlights, ink);
        lines = lines.child(
            row().key(format!("file-reader/line-{number}")).w_full().items_start().gap(gap)
                .fill(if picked { p.selected } else { Color::TRANSPARENT })
                .child(
                    row().key(format!("file-reader/number-{number}")).w(gutter).justify_end().a11y_hidden()
                        .child(text(number.to_string()).font(font).color(l.c("diff-gutter"))),
                )
                .child(
                    rune::rich(line.to_owned(), spans).key(format!("file-reader/text-{number}"))
                        .font(font).color(ink).w(code_width).min_w(0.0).wrap_anywhere().selectable(true),
                ),
        );
    }
    col()
        .key("file-reader/code")
        .padding(inset)
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec { stick_bottom: false })
        .child(bar)
        .child(lines)
}

#[cfg(test)]
#[path = "file_code_view_tests.rs"]
mod file_code_view_tests;
