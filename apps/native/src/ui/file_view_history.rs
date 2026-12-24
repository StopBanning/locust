//! The file viewer's history (FileViewer.tsx:227–310). Only the open file and
//! this conversation's accepted ledger populate it; drawing never reads the disk.
use super::*;
use crate::look::controls::Look;
use locust_core::file_versions::{FileTurn, Reversed, file_as_it_was, file_turns_from_items};
use locust_core::text_files::{ViewerMode, viewer_mode};

#[derive(Clone, PartialEq, Eq)]
struct Scope {
    path: String,
    anchor: String,
    folder: String,
}

#[derive(Default)]
pub(crate) struct History {
    scope: Option<Scope>,
    turns: Vec<FileTurn>,
    showing: Option<usize>,
    as_change: bool,
    as_lines: bool,
    rebuilt: Option<Reversed>,
}

impl Scope {
    fn current(s: &State, path: &str, folder: &str) -> Option<Self> {
        let pane = s.ledger.as_ref()?;
        if pane.loading || pane.header.folder.as_deref() != Some(folder) { return None; }
        Some(Self { path: path.to_owned(), anchor: pane.conversation.conversation_id.clone()?, folder: folder.to_owned() })
    }
}

impl History {
    fn current(&self, s: &State) -> Option<&Scope> {
        let held = self.scope.as_ref()?;
        let (target, body) = s.file_view.as_ref()?;
        if body.is_err() || target.path != held.path { return None; }
        let pane = s.ledger.as_ref()?;
        (!pane.loading && pane.header.folder.as_deref() == Some(held.folder.as_str())
            && pane.conversation.conversation_id.as_deref() == Some(held.anchor.as_str())).then_some(held)
    }
}

/// A selected historical snapshot is source, not the running current file.
pub(crate) fn showing(s: &State) -> bool {
    s.file_view_history.showing.is_some() && s.file_view_history.current(s).is_some()
}

pub(crate) fn opened(s: &mut State, folder: Option<&Path>) {
    let scope = s.file_view.as_ref().and_then(|(target, body)| {
        // A represented image/office body can be synthetic or extracted. Only
        // the current allowlisted, workspace-checked text can witness a
        // historical text read (FileViewer.tsx:140–143).
        if body.is_err() || !locust_core::text_files::is_viewable_text(&target.path) { return None; }
        Scope::current(s, &target.path, folder?.to_str()?)
    });
    s.file_view_history = History { scope, ..Default::default() };
    s.diff_folds.forget(TURN_DIFFS);
    refresh(s);
}

/// App.tsx:4439–4454 recomputes turns on accepted ledger data, not animation frames.
pub(crate) fn refresh(s: &mut State) {
    let Some(held) = s.file_view_history.current(s) else { return; };
    let pane = s.ledger.as_ref().expect("the shown file's ledger");
    let turns = file_turns_from_items(&pane.items, &held.path, Some(&held.folder));
    if turns != s.file_view_history.turns {
        s.file_view_history.turns = turns;
        rebuild(s);
    }
}

fn rebuild(s: &mut State) {
    let h = &mut s.file_view_history;
    h.rebuilt = h.showing.filter(|i| *i < h.turns.len()).and_then(|i| {
        let (file, body) = s.file_view.as_ref()?;
        let text = body.as_ref().ok()?;
        locust_core::text_files::is_viewable_text(&file.path)
            .then(|| file_as_it_was(text, &h.turns, i))
    });
}

/// Whose diffs these are. FileViewer.tsx keys its diff by the version: its folds start closed each time it is shown.
const TURN_DIFFS: &str = "file-history-turn-";

fn choose(s: &mut State, held: &Scope, index: Option<usize>) {
    if s.file_view_history.current(s) != Some(held) { return; }
    s.diff_folds.forget(TURN_DIFFS);
    let h = &mut s.file_view_history;
    if index.is_some() { h.as_change = false; }
    h.showing = index.filter(|i| *i < h.turns.len()).filter(|_| index != h.showing);
    rebuild(s);
}

fn flags(s: &mut State, held: &Scope, change: Option<bool>, lines: Option<bool>) {
    if s.file_view_history.current(s) != Some(held) { return; }
    s.diff_folds.forget(TURN_DIFFS);
    if let Some(change) = change { s.file_view_history.as_change = change; }
    if let Some(lines) = lines { s.file_view_history.as_lines = lines; }
}

fn chip(l: &Look, key: String, words: String, help: String, active: bool) -> El {
    // shell.css:21512–21541 (22px, 6px inline, and the CSS states).
    let (edge, ink) = if active { ("border-card", "text-primary") } else { ("border-hairline", "text-muted") };
    let mut button = row().key(key).min_w(22.0).h(22.0).px(l.t.px("space-3")).center()
        .border(1.0, l.c(edge)).border_layout().radius(l.t.px("radius-control"))
        .role("button").label(words.clone()).help(help).checked(active).focusable(true)
        .focus_ring(2.0, -2.0, l.c("focus-ring")).cursor(rune::Cursor::Pointer);
    let mut label = text(words).font(type_::SIDEBAR_MONO_CAPTION).color(l.c(ink));
    if active {
        button = button.fill(l.c("bg-bubble-user"));
    } else {
        button = button.hover(l.c("hover-surface")).hover_group();
        label = label.group_color(l.c("text-secondary"));
    }
    button.child(label)
}

pub(super) fn strip(s: &State, p: &Palette) -> Option<El> {
    let history = &s.file_view_history;
    let held = history.current(s)?;
    let n = history.turns.len();
    if n == 0 { return None; }
    let l = Look::of(p);
    // shell.css:21497–21511 and tokens.css:566; the label tracks 0.06em.
    let size = l.t.px("text-mono-label");
    let label = type_::LABEL.mono();
    let label = rune::TextStyle { size, weight: 400.0, line_height: size * type_::LEADING, ..label }.tracking(0.06 * size);
    let mut strip = row().key("file-history-strip").w_full().center_y().gap(l.t.px("space-2")).fill(l.c("bg-chrome"))
        .px(l.t.px("space-5")).py(l.t.px("space-3"))
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(text(format!("CHANGED IN {n} {}", if n == 1 { "TURN" } else { "TURNS" })).font(label).color(l.c("text-muted")))
        .child(rune::spacer());
    for (idx, turn) in history.turns.iter().enumerate() {
        let held = held.clone();
        strip = strip.child(chip(&l, format!("file-history-turn-{idx}"), (idx + 1).to_string(),
            turn.prompt.clone(), history.showing == Some(idx))
            .on_press_tx(move |s: &mut State, tx| { choose(s, &held, Some(idx)); tx.settle(); }));
    }
    let held = held.clone();
    Some(strip.child(chip(&l, "file-history-now".into(), "Now".into(), "The file as it is on disk now".into(),
        history.showing.is_none_or(|i| i >= n))
        .on_press_tx(move |s: &mut State, tx| { choose(s, &held, None); tx.settle(); })))
}

fn link(l: &Look, key: &'static str, words: &str, press: impl Fn(&mut State) + 'static) -> El {
    // The note's ordinary underlined link action (.lc-linkbutton, shell.css:4029–4037).
    text(words.to_owned()).key(key).font(type_::BODY).color(l.c("lime"))
        .spans(vec![rune::Span::new(0, words.len()).underline(l.c("lime"))])
        .role("button").label(words.to_owned()).focusable(true).cursor(rune::Cursor::Pointer)
        .on_press_tx(move |s: &mut State, tx| { press(s); tx.settle(); })
}

pub(super) fn selected(s: &State, p: &Palette) -> Option<El> {
    let history = &s.file_view_history;
    let held = history.current(s)?;
    let idx = history.showing?;
    let version = history.turns.get(idx)?;
    let l = Look::of(p);
    let turn = format!("turn {}", idx + 1);
    let size = l.t.px("space-5");
    let note = || row().w_full().flex_wrap().items_baseline().px(size).py(l.t.px("space-4"));
    let words = |words: String| text(words).font(type_::BODY).color(l.c("text-muted")).wrap();
    let scroll = col().key("file-history-scroll").w_full().min_h(0.0).grow(1.0).fill(l.c("bg-chrome"))
        .scroll(ScrollSpec { stick_bottom: false }).padding(size);
    if let Some(Reversed::Ok(body)) = &history.rebuilt
        && !history.as_change
    {
        let label = if body.is_some() { format!("The file as it was after {turn}. ") }
            else { format!("The file was not there after {turn}. ") };
        let held_for_press = held.clone();
        let mut scroll = scroll.child(note().child(words(label))
            .child(link(&l, "file-history-as-change", &format!("What {turn} changed"), move |s| {
                flags(s, &held_for_press, Some(true), None);
            })));
        if let Some(body) = body {
            let shown = if viewer_mode(&held.path) == ViewerMode::Markdown {
                reply_markdown(s, body, false, false, false, false, p)
            } else {
                // shell.css:21484–21493: its own horizontal scroll and a 1.6 mono line.
                let font = type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * 1.6);
                col().w_full().scroll_x().child(text(body.clone()).font(font).color(l.c("text-secondary")).no_wrap())
            };
            scroll = scroll.child(shown.key("file-history-as-was"));
        }
        return Some(scroll);
    }

    let mut note_row = note().child(words(format!("What {turn} changed. ")));
    match &history.rebuilt {
        Some(Reversed::Ok(_)) => {
            let held = held.clone();
            note_row = note_row.child(link(&l, "file-history-back-to-file", &format!("The file as it was after {turn}"),
                move |s| flags(s, &held, Some(false), None)));
        }
        other => {
            let lead = match other {
                Some(Reversed::Err(why)) => format!("It cannot be shown as it was, because {why}. "),
                _ => String::new(),
            };
            let full = format!("{lead}The file itself is under Now.");
            let now = full.len() - "Now.".len();
            note_row = note_row.child(words(full).spans(vec![rune::Span::new(now, now + 3).weight(700.0)]));
        }
    }
    let mut scroll = scroll.child(note_row);
    let is_md = viewer_mode(&held.path) == ViewerMode::Markdown;
    if is_md && !history.as_lines {
        let held = held.clone();
        let mut after = note();
        if version.truncated {
            after = after.child(words("Part of this change was recorded cut short. ".into()));
        }
        return Some(scroll.child(crate::changes_panel::document_change_view(0, &version.file, &s.settings_panel.settings.reply_size, p))
            .child(after.child(link(&l, "file-history-as-lines", "Show the lines that changed",
                move |s| flags(s, &held, None, Some(true))))));
    }
    if is_md {
        let held = held.clone();
        scroll = scroll.child(note().child(link(&l, "file-history-as-words", "Show it as words",
            move |s| flags(s, &held, None, Some(false)))));
    }
    Some(scroll.child(crate::diff_view::diff_view(s,
        crate::diff_view::Place::of(&format!("{TURN_DIFFS}{idx}"), &version.file),
        &version.file, version.truncated, version.reported, (None, false), None, p)))
}

#[cfg(test)]
pub(super) fn capture_selected_change(s: &mut State) {
    let held = s.file_view_history.current(s).expect("captured file has its conversation").clone();
    choose(s, &held, Some(0));
    flags(s, &held, Some(true), None);
}
