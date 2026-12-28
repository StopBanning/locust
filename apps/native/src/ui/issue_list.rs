//! Start from a GitHub issue (Electron `IssueList.tsx` and App's `openIssueList` / `chooseIssue`): `/issues` in the
//! message box lists the folder's open issues, searchable, with arrows and Enter; choosing one fills the box with its
//! brief. Nothing here sends. The words and the `gh` calls are `locust_core::github_issues`.

use super::*;
use locust_core::github_issues::{self, GhIn, IssueImage, ListedIssue, StartedIssue};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Target {
    folder: PathBuf,
    draft_key: String,
}

struct StagedIssue {
    target: Target,
    brief: String,
}

#[cfg(test)]
type ImageGet = dyn Fn(&str) -> Option<github_issues::ImageResponse> + Send + Sync;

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
    parked: std::collections::HashMap<Target, (StagedIssue, StartedIssue)>,
    remembered_job: Latest<(String, Option<StartedIssue>)>,
    requested_issue: Option<String>,
    remembered_issue: Option<(String, StartedIssue)>,
    #[cfg(test)]
    gh: Option<Arc<GhIn>>,
    #[cfg(test)]
    image_get: Option<Arc<ImageGet>>,
    /// Whether the folder on screen is one `gh` can read, once asked.
    pub ready: Option<(PathBuf, bool)>,
}

pub(super) enum Answer {
    Ready(PathBuf, bool),
    Listed(Target, Vec<ListedIssue>),
    Opened(Target, composer::DraftTarget, Option<(String, StartedIssue, Vec<IssueImage>)>),
    Placed(Target, composer::DraftTarget, String, StartedIssue, Vec<String>),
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

/// index.ts:3633–3647: the browser's request worker takes the exact
/// current workspace, not the covered desktop's selected teammate or a
/// folder supplied with the request. Use our existing gh and image ports.
pub(super) fn register_desk_reads(s:&State,handlers:&mut std::collections::HashMap<String,locust_core::desk_host::DeskHandler>,
    store:locust_core::store::Store,desk:crate::desk_reads::Shared){
    use locust_core::desk_host::DeskValue;
    let gh=gh(s);
    #[cfg(test)]
    let image_get=s.issues.image_get.clone();
    for channel in ["github-issues:list","github-issues:open"] {
        let store=store.clone();let desk=desk.clone();let gh=gh.clone();
        #[cfg(test)]
        let image_get=image_get.clone();
        handlers.insert(channel.to_owned(),Arc::new(move|_,args|{
            let number=match (channel,args){
                ("github-issues:list",[]|[DeskValue::Undefined])=>None,
                ("github-issues:open",[DeskValue::Json(input)]) if input.as_object().is_some_and(|obj|obj.len()==1&&obj.contains_key("number"))=>
                    Some(input["number"].as_u64().filter(|n|(1..1_000_000_000).contains(n))
                        .ok_or("That issue request was rejected.")?),
                _=>return Err("That issue request was rejected.".into()),
            };
            crate::desk_reads::in_scope(&desk,&store,|workspace,made,_,_|{
                let folder=workspace.filter(|p|!made&&p.is_dir()).ok_or("Choose a folder first.")?;
                let gh=gh.as_ref().ok_or("The folder's GitHub issues could not be read.")?;
                github_issues::desk_issues(gh.as_ref(),folder,number,|url|{
                    #[cfg(test)]
                    return image_get.as_ref().and_then(|get|get(url));
                    #[cfg(not(test))]
                    github_issues::real_image_get(url)
                })
            },channel)
        }));
    }
}

#[cfg(test)]
pub(super) fn desk_test_ports(s:&mut State,gh:Arc<GhIn>,images:Arc<ImageGet>){
    s.issues.gh=Some(gh);s.issues.image_get=Some(images);
}

fn folder(s: &State) -> Option<PathBuf> {
    s.home.folder_path.as_ref()
        .or_else(|| selected_conversation(s).and_then(|(t, _)| t.folder.as_ref()))
        .or_else(|| s.teammates.get(s.selected).and_then(|t| t.folder.as_ref()))
        .map(PathBuf::from)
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

fn staged_here(s: &State) -> Option<(&StagedIssue, &StartedIssue)> {
    let here = target(s)?;
    if let Some(staged) = s.issues.staged.as_ref().filter(|stage| stage.target == here) {
        return Some((staged, s.issues.pending.as_ref()?));
    }
    s.issues.parked.get(&here).map(|(staged, issue)| (staged, issue))
}

/// Captured at the send or queue boundary, not inferred from the prepared prompt.
pub(super) fn staged_for(s: &State, typed: &str) -> Option<StartedIssue> {
    let (_, issue) = staged_here(s)?;
    // App.tsx:5740,11098 accepts the explicit marker. github-issue.ts:170–172
    // generates "Fix #N:" and its URL, so that actual brief also keeps its
    // attribution after the person adds to it. Neither can create metadata.
    let marked = typed.contains(&format!("GitHub issue #{}", issue.number));
    let original_marker = typed.lines().any(|line| line.trim() == issue.url)
        && typed.lines().any(|line| line.trim_start().starts_with(&format!("Fix #{}:", issue.number)));
    (marked || original_marker).then(|| issue.clone())
}

/// The confirmed first send renames the pending draft in its own
/// project. Do not move any same-spelled draft from another project.
pub(super) fn promote_staged(s: &mut State, previous: &str, next: &str) {
    let Some(folder) = folder(s) else { return; };
    let from = Target { folder: folder.clone(), draft_key: previous.into() };
    let to = Target { folder, draft_key: next.into() };
    if let Some(staged) = s.issues.staged.as_mut().filter(|stage| stage.target == from) {
        staged.target = to.clone();
    }
    if let Some((mut staged, issue)) = s.issues.parked.remove(&from) {
        staged.target = to.clone();
        s.issues.parked.insert(to, (staged, issue));
    }
}

pub(super) fn set_waker(s: &mut State, waker: Waker) {
    s.issues.remembered_job.set_waker(waker);
}

/// A start that was announced through the feed before its receipt may have been
/// read while the issue file was still being written by the engine.
pub(super) fn reload_on_receipt(s: &mut State) {
    s.issues.requested_issue = None;
}

fn shown_mission(s: &State) -> Option<&str> {
    if !crate::pages::is(s, crate::pages::Page::Conversation) { return None; }
    s.ledger.as_ref().filter(|pane| !pane.loading)
        .map(|pane| pane.snapshot.tip.as_str()).filter(|id| ledger::safe_id(id))
}

fn poll_remembered(s: &mut State) -> bool {
    let shown = shown_mission(s).map(str::to_owned);
    let mut changed = false;
    if shown != s.issues.requested_issue {
        s.issues.remembered_job.cancel();
        s.issues.requested_issue.clone_from(&shown);
        if let (Some(store), Some(id)) = (s.data.clone(), shown.as_ref()) {
            s.issues.remembered_job.request((store, id.clone()), |(store, id)| {
                let issue = github_issues::remembered(&store, &id);
                (id, issue)
            });
        }
    }
    if let Some((id, issue)) = s.issues.remembered_job.take()
        && shown.as_ref() == Some(&id)
    {
        s.issues.remembered_issue = issue.map(|issue| (id, issue));
        changed = true;
    }
    changed
}

/// App.tsx:10342–10345 and shell.css:24983–25001: a compact link to this
/// admitted run's GitHub issue. Never show the draft issue in the header.
pub(super) fn header_chip(s: &State, p: &Palette) -> Option<El> {
    let (id, issue) = s.issues.remembered_issue.as_ref()?;
    if shown_mission(s) != Some(id.as_str()) { return None; }
    let l = crate::look::controls::Look::of(p);
    let words = format!("#{}", issue.number);
    let url = issue.url.clone();
    let face = rune::TextStyle { weight: 400.0, ..crate::look::locust_type().label };
    Some(row().key("thread-issue-chip").h(crate::look::controls::HEAD_ICON_BOX).center_y()
        .px(l.t.px("space-3")).radius(l.t.px("radius-control")).hover(l.c("hover-surface"))
        .hover_group().focusable(true).role("button").label(words.clone())
        .help(issue.title.clone()).cursor(rune::Cursor::Pointer)
        .child(text(words).key("thread-issue-chip-text").font(face).color(l.c("text-muted")).group_color(l.c("text-primary")))
        .on_press_tx(move |s: &mut State, tx| {
            if s.issues.remembered_issue.as_ref().is_some_and(|(id, issue)|
                shown_mission(s) == Some(id.as_str()) && issue.url == url)
            { let _ = tx.open_url(&url); }
        }))
}

/// Ask once whether the folder on screen is a GitHub one, off the window's thread.
pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = poll_remembered(s);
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
            Answer::Opened(at, draft, opened) => {
                match opened {
                    Some((brief, issue, images)) if images.is_empty() => land_issue(s, at, &draft, brief, issue, Vec::new()),
                    Some((brief, issue, images)) => {
                        s.issues_job.request((at, draft, brief, issue, images), |(at, draft, brief, issue, images)| {
                            let paths = place_issue_images(&at.folder, images);
                            Answer::Placed(at, draft, brief, issue, paths)
                        });
                    }
                    None if picker_is_current(s, &at) => s.issues.empty = Some("That issue could not be read. The box is unchanged.".into()),
                    None => {},
                }
            }
            Answer::Placed(at, draft, brief, issue, paths) => {
                land_issue(s, at, &draft, brief, issue, paths);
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

/// App.tsx:3069–3086, Composer.tsx:1386–1395: replace the whole draft with the
/// brief and only the pasted paths accepted for this issue. Nothing here sends.
fn land_issue(s: &mut State, mut at: Target, draft: &composer::DraftTarget, brief: String, issue: StartedIssue, paths: Vec<String>) {
    // A Home/pending draft key can be reused across projects. No old
    // project's brief or relative attachment paths belong in that box.
    if folder(s).as_ref() != Some(&at.folder) { return; }
    let (paths, _) = composer::attach_paths(&[], &paths);
    let shown = composer_wiring::fill_draft(s, draft, brief.clone(), paths);
    at.draft_key = composer_wiring::resolve_draft_key(s, draft);
    if shown {
        s.draft.focused = true;
        s.issues.open = false;
    }
    if let (Some(old), Some(issue)) = (s.issues.staged.take(), s.issues.pending.take())
        && old.target != at
    {
        s.issues.parked.insert(old.target.clone(), (old, issue));
    }
    s.issues.parked.remove(&at);
    s.issues.pending = Some(issue);
    s.issues.staged = Some(StagedIssue { target: at, brief });
}

struct IssueImageScratch(PathBuf);

impl Drop for IssueImageScratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

/// App.tsx:3078–3083 pastes each fetched image through the ordinary attachment
/// boundary. The native paste intake takes a file, so give it a private temporary
/// file and reuse its no-overwrite workspace copy and exclusion rules.
fn place_issue_images(folder: &Path, images: Vec<IssueImage>) -> Vec<String> {
    let temp = std::env::temp_dir().join(format!("locust-issue-images-{}-{}",
        std::process::id(), locust_core::invariants::unique_nanos()));
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if builder.create(&temp).is_err() { return Vec::new(); }
    let temp = IssueImageScratch(temp);
    images.into_iter().filter_map(|IssueImage { name, bytes }| {
        let basename = Path::new(&name).file_name()?;
        if basename != std::ffi::OsStr::new(&name) { return None; }
        let source = temp.0.join(&name);
        std::fs::write(&source, bytes).ok()?;
        locust_core::attachments_for_run::take_text_attachment(folder, &source, true).ok()
    }).collect()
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
    let Some(draft) = composer_wiring::capture_draft_key(s) else { return };
    #[cfg(test)]
    let image_get = s.issues.image_get.clone();
    s.issues_job.request((gh, at, draft, number), move |(gh, at, draft, number)| {
        let opened = github_issues::open_with_images(gh.as_ref(), &at.folder, number, |url| {
            #[cfg(test)]
            return image_get.as_ref().and_then(|get| get(url));
            #[cfg(not(test))]
            github_issues::real_image_get(url)
        });
        Answer::Opened(at, draft, opened)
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
        let (staged, issue) = staged_here(s)?;
        if s.draft.text != staged.brief {
            return None;
        }
        return Some(row().key(format!("issue-draft-{}", issue.number)).role("status")
            .child(text(format!("#{} · {}", issue.number, issue.title)).font(type_::LABEL).color(p.secondary)));
    }
    let list = shown(s);
    let l = crate::look::controls::Look::of(p);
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
                .single_line()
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
                // The browser handles these keys on the input itself (IssueList.tsx:29–42, 59).
                // A focused Rune field would otherwise take the arrows as edits before the app sees them.
                .on_input_key(|s: &mut State, event, _| match event.key {
                    Key::Escape => key(s, event),
                    Key::Up | Key::Down if s.issues.open => { key(s, event); true }
                    _ => false,
                })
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
            // IssueList.tsx:70–77 uses native buttons, with the regular keyboard ring (tokens.css:1007–1022).
            .focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .cursor(rune::Cursor::Pointer)
            .child(text(title).key(format!("issue-{number}-title")).font(face).color(l.c("text-primary")).spans(vec![rune::Span::new(0, mark.len()).mono()]).w_full().wrap())
            .on_hover_change(move |s: &mut State, on, _| {
                // Read the list as it is now: a row drawn before the search changed points at its own issue only.
                if on && let Some(at) = shown(s).iter().position(|i| i.number == number) {
                    set_at(s, at);
                }
            })
            .on_key(move |s: &mut State, event, tx| {
                // A focused browser button's Return clicks that button, not the search's active option.
                if event.key != Key::Enter { return false; }
                if !tx.key_repeat() { choose(s, number); }
                true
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

#[cfg(test)]
mod focused_search_tests {
    use super::*;

    fn fixture(dark: bool, smoothing: rune::FontSmoothing) -> rune::Runtime<State> {
        let _scope = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(smoothing);
        let mut s = State::default();
        crate::scenes::ledger_scene(&mut s, false, false);
        s.ledger.as_mut().unwrap().header.folder = Some("/tmp/hearth".into());
        s.ledger.as_mut().unwrap().conversation.conversation_id = Some("conv-issue-keys".into());
        s.issues.picker_target = target(&s);
        assert!(s.issues.picker_target.is_some(), "the fixture has a real conversation target");
        s.issues.open = true;
        s.issues.query.focused = true;
        s.issues.ready = Some((PathBuf::from("/tmp/hearth"), true));
        s.issues.issues = [("First", 5), ("Second", 7)].map(|(title, number)| ListedIssue {
            title: title.into(),
            number,
            url: format!("https://github.com/acme/hearth/issues/{number}"),
            author: None,
            created_at: "2026-10-12T09:00:00Z".into(),
            labels: vec!["walkthrough".into()],
        }).to_vec();
        let mut rt = rune::Runtime::with_text(
            s,
            |s, cx| col().w(320.0).children(view_at(s, &Palette::new(cx.system_dark()), 1_792_402_200_000)),
            (640.0, 480.0), rune::Env::new(dark, 1.0), fonts,
        );
        rt.frame(0.0);
        rt
    }

    fn el(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("missing {key}"))
    }

    fn matrix(check: impl Fn(&mut rune::Runtime<State>)) {
        for dark in [true, false] {
            for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
                check(&mut fixture(dark, smoothing));
            }
        }
    }

    #[test]
    fn the_issue_search_is_one_line_after_a_multiline_paste() {
        // case: IssueList.tsx:51–60 uses a regular <input>, not a textarea.
        matrix(|rt| {
            let field = el(rt, "issue-search");
            assert!(field.focused, "the mounted search gets focus first");
            rt.paste(format!("{}\none more line", "a long query ".repeat(20)));
            rt.frame(0.0);
            assert!(!rt.state.issues.query.text.is_empty(), "the actual input received the paste");
            assert!(!rt.state.issues.query.text.contains('\n'), "the browser input cannot keep a line break");
            assert_eq!(el(rt, "issue-search").rect[3], field.rect[3], "the input remains one line");
            assert_eq!(el(rt, "issue-empty").text.as_deref(), Some("No issue matches that."));
        });
    }

    #[test]
    fn the_focused_issue_search_cycles_the_rows_and_escape_closes_it() {
        // case: IssueList.tsx:29–42,59 handles arrows and Escape on the focused search input.
        matrix(|rt| {
            assert!(el(rt, "issue-search").focused);
            assert_eq!(active_at(&rt.state), 0);
            for (key, index) in [(Key::Up, 1), (Key::Down, 0), (Key::Down, 1)] {
                rt.key(key.into());
                rt.frame(0.0);
                assert_eq!(active_at(&rt.state), index, "an arrow moves the active row, not the caret");
                assert!(el(rt, "issue-search").focused);
            }
            rt.key(Key::Escape.into());
            rt.frame(0.0);
            assert!(!rt.state.issues.open && rt.find("issue-list").is_none(), "Escape closes the list");
        });
    }

    #[test]
    fn tab_reaches_each_issue_button_in_source_order() {
        // case: IssueList.tsx:65–77 draws each option as a button with the default tab order.
        matrix(|rt| {
            assert!(el(rt, "issue-search").focused);
            for key in ["issue-5", "issue-7"] {
                rt.key(Key::Tab.into());
                rt.frame(0.0);
                assert!(el(rt, key).focused, "Tab reaches {key} from its predecessor");
            }
        });
    }

    #[test]
    fn return_on_a_focused_issue_button_reads_that_issue_not_the_search_highlight() {
        // case: IssueList.tsx:70–77 is a real button; Return names that button's issue.
        matrix(|rt| {
            let (issue_read, result) = std::sync::mpsc::channel();
            let (wake, answered) = std::sync::mpsc::channel();
            rt.update(move |s, _| {
                s.draft.replace_text("Keep my draft.");
                s.issues.gh = Some(Arc::new(move |args, _| {
                    assert_eq!(&args[..2], ["issue", "view"]);
                    issue_read.send(args[2].to_owned()).unwrap();
                    Err("fixture refusal".into())
                }));
                s.issues_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
            });
            rt.frame(0.0);
            for _ in 0..2 {
                rt.key(Key::Tab.into());
                rt.frame(0.0);
            }
            assert!(el(rt, "issue-7").focused);
            assert_eq!(active_at(&rt.state), 0, "the search still highlights its first option");
            rt.key(Key::Enter.into());
            rt.frame(0.0);
            let read = result.recv_timeout(std::time::Duration::from_secs(4)).expect("Return did not read the focused issue");
            assert_eq!(read, "7");
            answered.recv_timeout(std::time::Duration::from_secs(4)).expect("the refused read did not finish");
            rt.update(|s, _| { poll(s); });
            rt.frame(0.0);
            assert_eq!(rt.state.draft.text, "Keep my draft.");
            assert_eq!(el(rt, "issue-empty-note").text.as_deref(),
                Some("That issue could not be read. The box is unchanged.")); // App.tsx:3067–3071
        });
    }

}

#[cfg(test)]
#[path = "starter_issue_image_tests.rs"]
mod starter_issue_image_tests;

#[cfg(test)]
mod issue_chip_receipt_tests {
    use super::*;

    // case: App.tsx:3051–3057,10342–10345; main/index.ts:10289. A cached issue,
    // or one already in the draft of the next thread, is not its admitted run's issue.
    #[test]
    fn a_persisted_issue_chip_follows_only_the_admitted_visible_mission() {
        struct Temp(PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
        }
        let temp = Temp(std::env::temp_dir().join(format!("locust-issue-chip-{}-{}",
            std::process::id(), locust_core::invariants::unique_nanos())));
        std::fs::create_dir(&temp.0).unwrap();
        let store = locust_core::store::Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
        store.save_json("issue-origins.json", &serde_json::json!({
            "issued_tip": {"number": 23, "title": "Confirm the narrow header", "url": "https://github.com/acme/locust/issues/23"}
        })).unwrap();
        let mut s = State::default();
        crate::scenes::thread_rich_scene(&mut s);
        s.data = Some(store);
        s.ledger.as_mut().unwrap().snapshot.tip = "issued_tip".into();
        let mut rt = rune::Runtime::new(s, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0));
        let text = |rt: &rune::Runtime<State>| rt.elements().into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("thread-issue-chip-text")).and_then(|e| e.text);
        for _ in 0..500 {
            rt.update_if(|s, _| poll(s));
            rt.frame(0.016);
            if text(&rt).is_some() { break; }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(text(&rt).as_deref(), Some("#23"), "the actual saved issue mounts");
        let css = include_str!("../../../desktop/src/renderer/src/shell.css")
            .split_once(".lc-issuechip {").unwrap().1.split_once('}').unwrap().0;
        let height: f32 = css.split_once("height: ").unwrap().1.split_once("px;").unwrap().0.parse().unwrap();
        let all = rt.elements();
        let node = |key: &str| all.iter().find(|el| !el.exiting && el.key.as_deref() == Some(key)).unwrap();
        let chip = node("thread-issue-chip");
        let ink = node("thread-issue-chip-text");
        let tokens = crate::look::tokens(true);
        assert!(css.contains("padding: 0 var(--lc-space-3)") && css.contains("color: var(--lc-text-muted)"));
        assert_eq!(chip.rect[3], height);
        assert_eq!(chip.help.as_deref(), Some("Confirm the narrow header"));
        assert_eq!(ink.text_color, Some(tokens.color("text-muted")));
        assert!((ink.rect[0] - chip.rect[0] - tokens.px("space-3")).abs() < 0.1);
        rt.update(|s, _| {
            s.issues.pending = Some(StartedIssue { number: 91, title: "Unsent".into(), url: "https://github.com/acme/locust/issues/91".into() });
            // Same pane and selected teammate, but a new mission has replaced
            // the first. It has no issue, and its draft is not evidence of one.
            s.ledger.as_mut().unwrap().snapshot.tip = "ordinary_tip".into();
        });
        rt.frame(0.016);
        assert_eq!(text(&rt), None, "no previous or unsent issue on the first frame of this mission");
        rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.tip = "issued_tip".into());
        rt.frame(0.016);
        assert_eq!(text(&rt).as_deref(), Some("#23"));
        // Then actually choose a different conversation through the mounted
        // sidebar (Sidebar.tsx:549–552,901–912), not just a synthetic tip change.
        let (x, y) = rt.find("conversation-open-sample-4").expect("another conversation's sidebar button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert_eq!(selected_conversation(&rt.state)
            .and_then(|(_, c)| c.conversation_id.as_deref()), Some("sample-4"));
        assert_eq!(text(&rt), None, "the issue did not follow a real sidebar selection");
    }

    // case: App.tsx:5738–5740,11098–11102, github-issue.ts:166–177.
    #[test]
    fn editing_a_picked_brief_keeps_its_issue_only_in_the_origin_draft() {
        let mut s = State::default();
        crate::scenes::thread_rich_scene(&mut s);
        s.home.folder_path = Some("/tmp/issue-first".into());
        let here = target(&s).expect("a real thread and folder own the picked issue");
        let issue = StartedIssue { number: 23, title: "Confirm the narrow header".into(),
            url: "https://github.com/acme/locust/issues/23".into() };
        let brief = format!("Fix #23: {}\n{}", issue.title, issue.url);
        s.issues.staged = Some(StagedIssue { target: here, brief: brief.clone() });
        let edited = format!("{brief}\n\nWrite tests too.");
        assert_eq!(staged_for(&s, &edited), None, "a typed phrase cannot manufacture issue metadata");
        s.issues.pending = Some(issue.clone());
        assert_eq!(staged_for(&s, &edited), Some(issue.clone()));
        assert_eq!(staged_for(&s, "Use GitHub issue #23 to check the header"), Some(issue));
        assert_eq!(staged_for(&s, "Read the header notes, not the issue"), None);
        s.home.folder_path = Some("/tmp/issue-other".into());
        assert_eq!(staged_for(&s, &edited), None, "that marker belongs to its original draft and folder");
    }


    #[test]
    #[ignore = "opt-in paired issue chip pictures"]
    fn render_job174_issue_chip() {
        fn scene(dark: bool) -> State {
            let mut s = State::default();
            if dark { crate::scenes::thread_rich_scene(&mut s); }
            else { crate::scenes::thread_rich_light_scene(&mut s); }
            let tip = s.ledger.as_ref().unwrap().snapshot.tip.clone();
            // As a mounted scene fixture, start with the loaded receipt rather
            // than making picture capture race a background read.
            s.issues.remembered_issue = Some((tip, StartedIssue {
                number: 23, title: "Confirm the narrow header".into(),
                url: "https://github.com/acme/locust/issues/23".into(),
            }));
            s
        }
        let dir = PathBuf::from(std::env::var_os("JOB174_ISSUE_RENDER_DIR").expect("issue capture folder"));
        for dark in [true, false] {
            let init: fn() -> State = if dark { || scene(true) } else { || scene(false) };
            let spec = rune::tooling::AppSpec {
                fonts: crate::look::FONTS, families: crate::look::FAMILIES,
                ..rune::tooling::AppSpec::new("Issue receipt", (1219.0, 800.0), init, crate::view)
            };
            let png = dir.join(if dark { "issue-chip.png" } else { "issue-chip-light.png" });
            rune::tooling::headless(
                rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING),
                rune::tooling::Args::parse_from(vec![
                    "--snap".into(), png.to_string_lossy().into_owned(),
                    "--scale".into(), "1".into(), "--at".into(), "1".into(),
                ]),
            );
        }
    }

}

#[cfg(test)]
#[path = "issue_send_receipt_tests.rs"]
mod issue_send_receipt_tests;
