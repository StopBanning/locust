//! Start from a GitHub issue (Electron `IssueList.tsx` and App's `openIssueList` / `chooseIssue`): `/issues` in the
//! message box lists the folder's open issues, searchable, with arrows and Enter; choosing one fills the box with its
//! brief. Nothing here sends. The words and the `gh` calls are `locust_core::github_issues`.

use super::*;
use locust_core::github_issues::{self, GhIn, ListedIssue, StartedIssue};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    folder: PathBuf,
    draft_key: String,
}

struct StagedIssue {
    target: Target,
    brief: String,
}

#[derive(Default)]
pub(super) struct Picker {
    pub open: bool,
    pub issues: Vec<ListedIssue>,
    pub query: TextEdit,
    pub at: usize,
    /// The search `at` was chosen under: a new search starts again at the first row (IssueList.tsx
    /// `useEffect(() => { setAt(0) }, [needle])`).
    at_needle: String,
    /// Said when the folder has no open issues, or the list or an issue could not be read.
    pub empty: Option<String>,
    /// The issue the next send starts from.
    pub pending: Option<StartedIssue>,
    picker_target: Option<Target>,
    staged: Option<StagedIssue>,
    #[cfg(test)]
    gh: Option<Arc<GhIn>>,
    /// Whether the folder on screen is one `gh` can read, once asked.
    pub ready: Option<(PathBuf, bool)>,
}

pub(super) enum Answer {
    Ready(PathBuf, bool),
    Listed(Target, Vec<ListedIssue>),
    Opened(Target, String, Option<(String, StartedIssue)>),
}

static GH: Mutex<Option<Arc<GhIn>>> = Mutex::new(None);

fn gh(s: &State) -> Option<Arc<GhIn>> {
    #[cfg(test)]
    if let Some(gh) = &s.issues.gh {
        return Some(gh.clone());
    }
    #[cfg(not(test))]
    let _ = s;
    let mut held = GH.lock().unwrap_or_else(|e| e.into_inner());
    // Tests never run the real gh: without a fake of their own there is no list.
    if cfg!(test) {
        return held.clone();
    }
    Some(held.get_or_insert_with(|| Arc::new(github_issues::real_gh)).clone())
}

#[cfg(test)]
pub(super) fn use_gh(gh: Arc<GhIn>) {
    *GH.lock().unwrap_or_else(|e| e.into_inner()) = Some(gh);
}

fn folder(s: &State) -> Option<PathBuf> {
    selected_conversation(s).and_then(|(t, _)| t.folder.as_ref()).or_else(|| s.teammates.get(s.selected).and_then(|t| t.folder.as_ref())).map(PathBuf::from)
}

fn target(s: &State) -> Option<Target> {
    Some(Target { folder: folder(s)?, draft_key: conversation_draft_key(s)? })
}

fn picker_is_current(s: &State, expected: &Target) -> bool {
    s.issues.open && s.issues.picker_target.as_ref() == Some(expected) && target(s).as_ref() == Some(expected)
}

/// `/issues` is offered only for a folder `gh` can read as a GitHub repository.
pub(super) fn offered(s: &State) -> bool {
    matches!((&s.issues.ready, folder(s)), (Some((at, true)), Some(now)) if *at == now)
}

/// Ask once whether the folder on screen is a GitHub one, off the window's thread.
pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    if s.issues.open && s.issues.picker_target.as_ref() != target(s).as_ref() {
        s.issues.open = false;
        changed = true;
    }
    if let Some(answer) = s.issues_job.take() {
        changed = true;
        match answer {
            Answer::Ready(at, ready) if folder(s).as_ref() == Some(&at) => s.issues.ready = Some((at, ready)),
            Answer::Listed(at, issues) if picker_is_current(s, &at) => {
                s.issues.issues = issues;
                s.issues.at = 0;
            }
            Answer::Opened(at, was, opened) if picker_is_current(s, &at) && s.draft.text == was => {
                if let Some((brief, issue)) = opened {
                    s.draft.replace_text(&brief);
                    s.draft.focused = true;
                    s.issues.pending = Some(issue);
                    s.issues.staged = Some(StagedIssue { target: at, brief });
                    s.issues.open = false;
                } else {
                    s.issues.empty = Some("That issue could not be read. The box is unchanged.".into());
                }
            }
            _ => {} // A stale answer cannot write into the current box.
        }
    }
    if let Some(now) = folder(s)
        && s.issues.ready.as_ref().is_none_or(|(at, _)| *at != now)
        && !s.issues_job.is_pending()
        && let Some(gh) = gh(s)
    {
        s.issues.ready = Some((now.clone(), false));
        s.issues_job.request((gh, now), |(gh, now)| {
            let ready = github_issues::ready(gh.as_ref(), &now);
            Answer::Ready(now, ready)
        });
    }
    changed
}

/// The list, as `/issues` opens it.
pub(super) fn open_list(s: &mut State) {
    if !offered(s) {
        return;
    }
    let (Some(at), Some(gh)) = (target(s), gh(s)) else { return };
    s.issues.open = true;
    s.issues.picker_target = Some(at.clone());
    s.issues.empty = None;
    s.issues.query = TextEdit::default();
    s.issues.query.focused = true;
    s.issues.issues.clear();
    s.issues_job.request((gh, at), |(gh, at)| {
        let issues = github_issues::list(gh.as_ref(), &at.folder);
        Answer::Listed(at, issues)
    });
}

fn choose(s: &mut State, number: u64) {
    let (Some(at), Some(gh)) = (target(s), gh(s)) else { return };
    if !picker_is_current(s, &at) || !s.issues.issues.iter().any(|issue| issue.number == number) {
        return;
    }
    s.issues_job.request((gh, at, s.draft.text.clone(), number), |(gh, at, was, number)| {
        let opened = github_issues::open_with_images(gh.as_ref(), &at.folder, number, |url| {
            if cfg!(test) { None } else { github_issues::real_image_get(url) }
        })
        .map(|(brief, issue, _images)| (brief, issue));
        Answer::Opened(at, was, opened)
    });
}

fn needle(s: &State) -> String {
    s.issues.query.text.trim().to_lowercase()
}

/// The chosen row, as the search now stands.
fn active_at(s: &State) -> usize {
    if s.issues.at_needle == needle(s) { s.issues.at } else { 0 }
}

fn set_at(s: &mut State, at: usize) {
    s.issues.at = at;
    s.issues.at_needle = needle(s);
}

fn choose_active(s: &mut State) {
    let list = shown(s);
    if let Some(number) = list.get(active_at(s).min(list.len().saturating_sub(1))).map(|i| i.number) {
        choose(s, number);
    }
}

fn shown(s: &State) -> Vec<&ListedIssue> {
    let needle = needle(s);
    s.issues
        .issues
        .iter()
        .filter(|i| needle.is_empty() || format!("{} {} {} {}", i.number, i.title, i.author.as_deref().unwrap_or(""), i.labels.join(" ")).to_lowercase().contains(&needle))
        .collect()
}

/// Arrows, Enter and Escape, while the list is open.
pub(super) fn key(s: &mut State, event: &KeyEvent) -> bool {
    if !s.issues.open {
        return false;
    }
    let count = shown(s).len();
    match event.key {
        Key::Escape => s.issues.open = false,
        Key::Down if count > 0 => set_at(s, (active_at(s) + 1) % count),
        Key::Up if count > 0 => set_at(s, (active_at(s) + count - 1) % count),
        Key::Enter => choose_active(s),
        _ => return false,
    }
    true
}

pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    view_at(s, p, chrono::Utc::now().timestamp_millis())
}

fn view_at(s: &State, p: &Palette, now: i64) -> Option<El> {
    if !s.issues.open {
        let staged = s.issues.staged.as_ref()?;
        let issue = s.issues.pending.as_ref()?;
        if target(s).as_ref() != Some(&staged.target) || s.draft.text != staged.brief {
            return None;
        }
        return Some(row().key(format!("issue-draft-{}", issue.number)).role("status")
            .child(text(format!("#{} · {}", issue.number, issue.title)).font(type_::LABEL).color(p.secondary)));
    }
    let list = shown(s);
    let l = crate::look::controls::Look::new(p.dark);
    let t = l.t;
    // Text that sets no size of its own: the list's search (`font: inherit`), its rows and its notes are the body's
    // 13.5 at its 1.55 leading (shell.css:24-38 at 3f8b2e0b2).
    let face = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
    // `.lc-issuelist` (shell.css:24923-24933 at 3f8b2e0b2): a column 4 apart, padded 6, on `--lc-bg-raised-2` inside a
    // card edge with the card's radius, 4 in from either side and 6 above the box, at most 280 high (its rows scroll).
    let mut body = col()
        .w_full()
        .gap(t.px("space-2"))
        .padding(t.px("space-3"))
        .radius(t.px("radius-card"))
        .fill(l.c("bg-raised-2"))
        .border(1.0, l.c("border-card"))
        .border_layout()
        .max_h(ISSUE_LIST_MAX_H)
        .key("issue-list")
        .label("Start from an issue")
        .child(
            // `.lc-issuelist__search` (:24934-24948): padded 4/6 in the control edge with its radius, on the field fill,
            // primary words; focused, the focus edge with a 3 glow.
            text_input(&s.issues.query, face)
                .key("issue-search")
                .placeholder("Search issues", p.muted)
                .label("Search issues")
                .w_full()
                .py(t.px("space-2"))
                .px(t.px("space-3"))
                .radius(t.px("radius-control"))
                .border(1.0, l.c("border-control"))
                .border_layout()
                .focus_within_ring(1.0, -1.0, l.c("focus-edge"))
                .focus_within_glow(3.0, l.c("focus-glow"))
                .fill(l.c("bg-field"))
                .color(l.c("text-primary"))
                .on_edit(|s: &mut State| &mut s.issues.query)
                // Enter in the search field chooses the highlighted issue (the field holds the keyboard).
                .on_submit(|s: &mut State, _tx: &mut Tx| choose_active(s)),
        );
    // `.lc-issuelist__empty` (:24978-24982): muted, at the body's size.
    let note = |words: String, key: &str| text(words).key(key.to_owned()).font(face).color(l.c("text-muted")).w_full().wrap();
    if let Some(empty) = &s.issues.empty
        && !s.issues.issues.is_empty()
    {
        body = body.child(note(empty.clone(), "issue-empty-note"));
    }
    if list.is_empty() {
        let words = if s.issues.issues.is_empty() { s.issues.empty.clone().unwrap_or_else(|| "No open issues.".into()) } else { "No issue matches that.".into() };
        return Some(col().key("issue-list-place").w_full().px(t.px("space-2")).pb(t.px("space-3")).child(body.child(note(words, "issue-empty"))));
    }
    let active = active_at(s).min(list.len() - 1);
    // `.lc-issuelist__rows` (:24949-24953): the rows scroll once the list reaches its 280, the room the card leaves under
    // its edge, padding, search and any note (an `overflow: auto` item shrinks to what is left).
    let field_h = face.line_height + 2.0 * (t.px("space-2") + 1.0);
    let note_h = if s.issues.empty.is_some() { face.line_height + t.px("space-2") } else { 0.0 };
    let room = ISSUE_LIST_MAX_H - 2.0 * (1.0 + t.px("space-3")) - field_h - t.px("space-2") - note_h;
    let mut rows = col()
        .key("issue-rows")
        .w_full()
        .max_h(room)
        .role("listbox")
        .label("Open issues")
        .scroll(ScrollSpec { stick_bottom: false });
    for (index, issue) in list.iter().enumerate() {
        let meta: Vec<String> = issue.author.iter().cloned().chain(std::iter::once(github_issues::issue_age(&issue.created_at, now))).chain(issue.labels.iter().cloned()).filter(|p| !p.is_empty()).collect();
        let number = issue.number;
        // `.lc-issuelist__title` (:24970-24972): `#N` in the code face (`.lc-mono`, :54-56) and the title, one primary
        // line that wraps.
        let mark = format!("#{number}");
        let title = format!("{mark} {}", issue.title);
        // `.lc-issuelist__row` (:24954-24969): padded 4/6, 4 between title and meta, the control radius, primary; the
        // chosen row on the hover wash. The pointer over a row makes it the chosen one (IssueList.tsx `onMouseEnter`).
        let mut line = col()
            .w_full()
            .gap(t.px("space-2"))
            .py(t.px("space-2"))
            .px(t.px("space-3"))
            .radius(t.px("radius-control"))
            .key(format!("issue-{number}"))
            .role("option")
            .label(title.clone())
            .focus_selected(index == active)
            .cursor(rune::Cursor::Pointer)
            .child(text(title).key(format!("issue-{number}-title")).font(face).color(l.c("text-primary")).spans(vec![rune::Span::new(0, mark.len()).mono()]).w_full().wrap())
            .on_hover_change(move |s: &mut State, on, _| {
                // Read the list as it is now: a row drawn before the search changed points at its own issue only.
                if on && let Some(at) = shown(s).iter().position(|i| i.number == number) {
                    set_at(s, at);
                }
            })
            .on_press(move |s: &mut State| choose(s, number));
        if !meta.is_empty() {
            // `.lc-issuelist__meta` (:24973-24976): muted, at the body's size.
            line = line.child(text(meta.join(" · ")).key(format!("issue-{number}-meta")).font(face).color(l.c("text-muted")).w_full().wrap());
        }
        if index == active {
            line = line.fill(l.c("hover-surface"));
        }
        rows = rows.child(line);
    }
    Some(col().key("issue-list-place").w_full().px(t.px("space-2")).pb(t.px("space-3")).child(body.child(rows)))
}

/// `.lc-issuelist { max-height: 280px }` (shell.css:24932 at 3f8b2e0b2).
pub(super) const ISSUE_LIST_MAX_H: f32 = 280.0;

#[cfg(test)]
#[path = "next_steps_issue_handoff_tests.rs"]
mod issue_handoff_tests;

#[cfg(test)]
#[path = "issue_picker_target_change_tests.rs"]
mod issue_picker_target_change_tests;

#[cfg(test)]
#[path = "issue_choose_guard_tests.rs"]
mod issue_choose_guard_tests;

#[cfg(test)]
#[path = "issue_list_port_tests.rs"]
mod issue_list_port_tests;
