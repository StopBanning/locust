//! COMMIT: the folder's changes, committed from the conversation that made them (Electron's
//! renderer/src/components/CommitChanges.tsx). In the conversation's header only while the folder has something
//! uncommitted and nothing is running: the files a commit would take, a message drafted from what was asked, and
//! Commit, or Commit and push, or Open a pull request when the folder can. folder_commit.rs does the git, as the person.
use super::*;
use crate::folder_commit::{self, ChangedFile, CommitResult, FolderChanges, FolderCommits, Nothing, Then};
use std::{path::PathBuf, sync::OnceLock};

/// Files listed before "and N more" (SHOWN_FILES).
const SHOWN_FILES: usize = 6;

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    opening: u64,
    pub folder: PathBuf,
    /// The last read of the folder, for the folder it was read from.
    pub changes: Option<(PathBuf, FolderChanges)>,
    pub message: TextEdit,
    /// Every file listed, not the first six.
    pub all_shown: bool,
    pub working: Option<Then>,
    pub result: Option<CommitResult>,
    /// A refusal belongs to this outcome, never to the unrelated reply links.
    link_refusal: Option<String>,
    #[cfg(test)]
    test_link_open: Option<fn(&mut State, &str) -> Result<(), String>>,
    pub was_running: bool,
    /// The teammate is writing the message from the changes.
    pub drafting: bool,
    /// Why the teammate's message is not in the box, when it is not.
    pub draft_said: Option<String>,
    #[cfg(test)]
    test_commit: Option<std::sync::Arc<dyn Fn(Then) -> CommitResult + Send + Sync>>,
    #[cfg(test)]
    test_draft: Option<std::sync::Arc<dyn Fn() -> Result<String, String> + Send + Sync>>,
}

pub(super) type ReadAnswer = (PathBuf, FolderChanges);
pub(super) type CommitAnswer = (PathBuf, CommitResult);
#[derive(Clone,PartialEq,Eq)]
pub(super) struct DraftScope {
    opening: u64,
    folder: PathBuf,
    teammate: String,
    conversation: Option<String>,
    mission: Option<String>,
}
pub(super) type DraftAnswer = (DraftScope, Result<String, String>);

fn draft_scope(s: &State) -> Option<DraftScope> {
    if !s.commit.open || !crate::pages::is(s,crate::pages::Page::Conversation) { return None; }
    let (teammate,conversation) = selected_conversation(s)?;
    let folder = root(s)?;
    if folder != s.commit.folder { return None; }
    let mission = s.ledger.as_ref().map(|pane| pane.snapshot.tip.clone()).filter(|id| !id.is_empty())
        .or_else(|| conversation.conversation_id.clone());
    Some(DraftScope {opening:s.commit.opening,folder,teammate:teammate.id.clone(),
        conversation:conversation.conversation_id.clone(),mission})
}

/// One for the app: it keeps `gh auth status` for five minutes, as Electron's does.
fn commits() -> &'static FolderCommits {
    static ONE: OnceLock<FolderCommits> = OnceLock::new();
    ONE.get_or_init(FolderCommits::default)
}

fn root(s: &State) -> Option<PathBuf> {
    selected_conversation(s).and_then(|(t, _)| t.folder.as_ref()).map(PathBuf::from)
}

/// What the person asked in this conversation, oldest first: the draft is made from it.
/// Electron App.tsx takes the last five prompts and strips attachment preambles (`splitAttachments`).
fn asks(s: &State) -> Vec<String> {
    draft_asks_from(
        s.ledger.as_ref().map(|pane| pane.items.as_slice()).unwrap_or(&[]),
    )
}

/// Pure: last five user asks, attachment preambles stripped — same shape Electron passes CommitChanges.
pub(super) fn draft_asks_from(items: &[ledger::Item]) -> Vec<String> {
    let all: Vec<String> = items
        .iter()
        .filter_map(|item| match item {
            ledger::Item::User(text) => {
                let (body, _) = crate::composer::attachments::split_attachments(text);
                Some(body)
            }
            _ => None,
        })
        .collect();
    let skip = all.len().saturating_sub(5);
    all.into_iter().skip(skip).collect()
}

/// Whether the header Commit control is shown (Electron `shown`).
pub(super) fn control_shown(open: bool, running: bool, changes: Option<&FolderChanges>) -> bool {
    open || (!running && changes.is_some_and(|c| !matches!(c, FolderChanges::None(_))))
}

/// Whether poll should start a fresh folder read (stale folder, or a run just ended).
pub(super) fn should_reread(stale: bool, pending: bool, was_running: bool, running: bool) -> bool {
    (stale && !pending) || (was_running && !running)
}

fn read(s: &mut State, folder: PathBuf) {
    s.commit_read_job.request(folder, |folder| {
        let changes = commits().changes(&folder);
        (folder, changes)
    });
}

/// CommitChanges.tsx:71–78: a quiet window coming back re-reads the
/// current folder even if the last read said it was clean.
pub(super) fn window_focused(s: &mut State) {
    if crate::pages::is(s, crate::pages::Page::Conversation) && !turn_running(s)
        && let Some(folder) = root(s)
    {
        read(s, folder);
    }
}

/// Read when the conversation is shown and when a run ends: never on a timer.
pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    let folder = root(s);
    let running = turn_running(s);
    // CommitChanges.tsx:59–78 consumes the folder answer before another
    // read. Latest becomes not-pending as the answer lands; asking again
    // before taking it discards that answer, so a cold folder never draws.
    // Sample pending first: a result landing between take and the pending
    // sample would otherwise be discarded by the next request.
    let pending = s.commit_read_job.is_pending();
    let landed = s.commit_read_job.take();
    // A completed read for an old folder also frees this lane: if it
    // arrived during this pass, immediately ask for the new folder.
    let pending = pending && landed.is_none();
    if let Some((read_from, changes)) = landed
        && folder.as_ref() == Some(&read_from)
    {
        s.commit.changes = Some((read_from, changes));
        changed = true;
    }
    let stale = s.commit.changes.as_ref().map(|(f, _)| Some(f.clone())) != Some(folder.clone());
    if let Some(folder) = folder.clone()
        && should_reread(stale, pending, s.commit.was_running, running)
    {
        read(s, folder);
    }
    s.commit.was_running = running;
    if let Some((drafted_in, answer)) = s.commit_draft_job.take() {
        s.commit.drafting = false;
        if draft_scope(s).as_ref() == Some(&drafted_in) {
            match answer {
                Ok(message) => s.commit.message = TextEdit::new(&message),
                Err(why) => s.commit.draft_said = Some(why),
            }
        }
        changed = true;
    }
    if let Some((done_in, result)) = s.commit_job.take() {
        s.commit.working = None;
        if done_in == s.commit.folder {
            if matches!(result, CommitResult::Done { .. }) {
                crate::changes_panel::committed(s, &done_in);
            }
            s.commit.result = Some(result);
            s.commit.link_refusal = None;
            read(s, done_in);
        }
        changed = true;
    }
    if s.commit.open && folder.as_ref() != Some(&s.commit.folder) {
        s.commit.open = false;
        changed = true;
    }
    changed
}

// CommitChanges.tsx:155–185; shell.css:23521–23636.
const FILE_CAPTION: rune::TextStyle = type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING);
const MESSAGE_FACE: rune::TextStyle = type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * 1.5);
const MESSAGE_LABEL: rune::TextStyle = type_::SIDEBAR_CAPTION.lh(type_::SIDEBAR_CAPTION.size * type_::LEADING);

fn link(l: &crate::look::controls::Look, word: String, disabled: bool) -> El {
    let ink = l.c(if disabled { "text-muted" } else { "lime-text" });
    let spans = if disabled { Vec::new() } else { vec![rune::Span::new(0, word.len()).underline(ink)] };
    rune::rich(word.clone(), spans)
        .font(type_::BODY)
        .color(ink)
        .focusable(!disabled)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .disabled(disabled)
        .role("button")
        .label(word)
}

fn file_tone(status: folder_commit::ChangeStatus) -> &'static str {
    match status {
        folder_commit::ChangeStatus::Added => "green-text",
        folder_commit::ChangeStatus::Deleted => "red-text",
        _ => "amber-text",
    }
}

/// The key of the panel's button for `then`.
fn action_key(then: Then) -> &'static str {
    match then {
        Then::Commit => "commit-action-commit",
        Then::Push => "commit-action-push",
        Then::PullRequest => "commit-action-pull-request",
    }
}

/// The header's Commit button: only while there is something to commit and nothing is running.
/// In a `narrow` header (thread_view.rs `header_is_narrow`) it is its icon alone: `.lc-commitwrap__word { display: none }`,
/// shell.css:681, the word's span at CommitChanges.tsx:136. Its name (`aria-label`, CommitChanges.tsx:121) stays.
pub(super) fn control(s: &State, p: &Palette, narrow: bool) -> El {
    let count = match s.commit.changes.as_ref().map(|(_, c)| c) {
        Some(FolderChanges::Changes { files, .. }) => files.len(),
        _ => 0,
    };
    let shown = control_shown(
        s.commit.open,
        turn_running(s),
        s.commit.changes.as_ref().map(|(_, c)| c),
    );
    if !shown {
        return row();
    }
    let title = if count > 0 {
        format!("{count} {} changed in this folder and not committed", if count == 1 { "file" } else { "files" })
    } else {
        "Commit this folder's changes".to_owned()
    };
    let l = crate::look::controls::Look::of(p);
    let ink = l.c(if s.commit.open { "lime-text" } else { "text-secondary" });
    // CommitChanges.tsx:116–136; the 30px .lc-button includes its border (shell.css:686–698).
    row().h(30.0).px(l.t.px("space-5")).gap(7.0).center_y().radius(l.t.px("radius-control"))
        .fill(l.c(if s.commit.open { "lime-tint" } else { "bg-control" }))
        .border(1.0, l.c(if s.commit.open { "lime-border" } else { "border-control" }))
        .border_layout()
        .hover(l.c("hover-surface"))
        .hover_border(l.c("hover-border"))
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .role("button")
        .label("Commit")
        .description(title.clone())
        .help(title)
        .expanded(s.commit.open)
        .key("commit-header")
        .child(crate::look::controls::glyph(&l, &crate::look::icons::COMMIT, 13.0, Some(ink)))
        .children((!narrow).then(|| text("Commit").font(type_::BODY).color(ink)))
        .on_press(|s: &mut State| {
            if s.commit.open {
                if s.commit.working.is_none() {
                    s.commit.open = false;
                }
                return;
            }
            if turn_running(s) {
                return;
            }
            let Some(folder) = root(s) else { return };
            let teammate = selected_conversation(s).map(|(t, _)| t.name.clone());
            let draft = folder_commit::commit_draft(&asks(s), teammate.as_deref());
            s.commit.opening = s.commit.opening.wrapping_add(1);
            s.commit.open = true;
            s.commit.folder = folder.clone();
            s.commit.result = None;
            s.commit.link_refusal = None;
            s.commit.all_shown = false;
            s.commit.draft_said = None;
            s.commit.message = TextEdit::new(&draft);
            read(s, folder);
        })
}

/// "Write it from the changes": the conversation's teammate writes the message from the diff, read-only.
fn draft(s: &mut State) {
    if !s.commit.open || s.commit.drafting || s.commit.working.is_some()
        || root(s).as_ref() != Some(&s.commit.folder)
    {
        return;
    }
    let Some(scope) = draft_scope(s) else { return };
    let Some((teammate, _)) = selected_conversation(s) else { return };
    let teammate = teammate.clone();
    let asks = asks(s);
    s.commit.drafting = true;
    s.commit.draft_said = None;
    #[cfg(test)]
    let test_draft = s.commit.test_draft.clone();
    s.commit_draft_job.request((scope, asks, teammate), move |(scope, asks, teammate)| {
        #[cfg(test)]
        if let Some(test_draft) = test_draft {
            return (scope, test_draft());
        }
        let answer = scope.mission.as_deref().ok_or_else(|| "That conversation is not in the record. The message you had is still in the box.".to_owned())
            .and_then(|id| crate::commit_draft::write_recorded(locust_core::engine_api::api(), id, &scope.folder, &asks))
            .map(|message| format!("{message}\n\nLocust-Teammate: {}", teammate.name));
        (scope, answer)
    });
}

fn go(s: &mut State, then: Then, shown_files: &[ChangedFile], shown_branch: &str) {
    // CommitChanges.tsx:189–202 disables each action while work is live or the draft is empty. Recheck at dispatch:
    // a hit target from the last frame can outlive its folder, draft or offered actions. An already open panel remains
    // usable during a turn (CommitChanges.tsx:99,190–201); the commit host still verifies the shown files.
    if !s.commit.open || s.commit.result.is_some() || s.commit.working.is_some() || s.commit.drafting
        || s.commit.message.text.trim().is_empty()
    {
        return;
    }
    let Some((read_from, FolderChanges::Changes { files, remote, .. })) = s.commit.changes.as_ref() else { return };
    if read_from != &s.commit.folder || root(s).as_ref() != Some(read_from) {
        return;
    }
    let offered = match then {
        Then::Commit => true,
        Then::Push => remote.is_some(),
        Then::PullRequest => remote.as_ref().is_some_and(|r| r.pull_requests),
    };
    if !offered {
        return;
    }
    // The files the person was shown: the commit takes those, or is refused if the folder changed since.
    if !files.iter().map(|f| &f.path).eq(shown_files.iter().map(|f| &f.path)) {
        return;
    }
    // With the letters it showed beside them: a file deleted during the press is not what was agreed to.
    let shown = shown_files.to_vec();
    let shown_branch = shown_branch.to_owned();
    let message = s.commit.message.text.clone();
    let folder = s.commit.folder.clone();
    s.commit.working = Some(then);
    #[cfg(test)]
    let test_commit = s.commit.test_commit.clone();
    s.commit_job.request((folder, message, then, shown), move |(folder, message, then, shown)| {
        #[cfg(test)]
        if let Some(test_commit) = test_commit {
            return (folder, test_commit(then));
        }
        let result = commits().commit_shown_on_branch(&folder, &message, then, &shown, &shown_branch, None);
        (folder, result)
    });
}

// CommitChanges.tsx:238–253; main/index.ts:6437–6459. Use the same
// checked browser road as a reply, but leave its receipt where it was.
fn open_pull_request_link(s: &mut State, folder: &PathBuf, result: &CommitResult, url: &str) {
    if !s.commit.open || &s.commit.folder != folder || s.commit.result.as_ref() != Some(result) {
        return;
    }
    #[cfg(test)]
    if let Some(open) = s.commit.test_link_open {
        s.commit.link_refusal = open(s, url).err();
        return;
    }
    if !locust_core::published_links::is_web_link(url) {
        s.commit.link_refusal = Some(locust_core::published_links::NOT_OPENED.into());
        return;
    }
    s.commit.link_refusal = None;
    #[cfg(test)]
    if !crate::desktop_open_ui::has_test_external() {
        s.opened_links.push(url.to_owned());
        return;
    }
    {
        let folder = folder.clone();
        let result = result.clone();
        crate::desktop_open_ui::external(s, url.to_owned(), move |s, answer| {
            if s.commit.open && s.commit.folder == folder && s.commit.result.as_ref() == Some(&result) {
                s.commit.link_refusal = answer.err().map(|_| "That link could not be opened. Nothing on this machine changed.".into());
            }
        });
    }
}

/// The panel under the header (the dialog Electron opens below its Commit button).
pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    if !s.commit.open {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    // The conversation host places this card below its header; do not change the protected thread host here.
    let place = |card| row().w_full().justify_end().child(crate::window_glass::frosted_surface(s, p.dark, card));
    let gap = l.t.px("space-3"); // shell.css:23488,23501,23535,23573,23619
    let mut card = col().w_full().max_w(380.0).gap(gap).padding(l.t.px("space-4"))
        .fill(l.c("bg-raised-2")).radius(crate::look::shape::COMMIT_PANEL_CARD).border(1.0, l.c("border-strong")).border_layout()
        .key("commit-form").role("dialog").label("Commit")
        // CommitChanges.tsx:81–87: the header and the form are one press
        // boundary. Outside pointer down dismisses without taking the press.
        .on_press_outside(|s: &mut State, target, _| {
            if s.commit.working.is_some() || s.commit.drafting { return; }
            if target.is_some_and(|path| path.split('/').any(|part| part == "commit-header")) { return; }
            s.commit.open = false;
        });
    // shell.css:23507, tokens.css:589,912.
    for shadow in l.t.shadows("shadow-menu") {
        card = card.box_shadow(shadow);
    }
    let said = |words: &str, tone: Color| {
        text(words.to_owned()).font(type_::BODY.lh(type_::BODY.size * 1.5)).color(tone).w_full().wrap_anywhere()
    };
    if let Some(result) = &s.commit.result {
        let refused = matches!(result, CommitResult::Refused(_));
        let lines = folder_commit::outcome_words(result);
        let last = lines.len().saturating_sub(1);
        for (i, line) in lines.into_iter().enumerate() {
            // CommitChanges.tsx:260 colours the after receipt from its state, regardless of its words.
            let failed_after = i == last && matches!(result, CommitResult::Done { after: Some(_), .. });
            let tone = l.c(if refused || failed_after { "amber-text" } else { "text-secondary" });
            if i == 1 && let CommitResult::Done { pull_request_url: Some(url), .. } = result {
                // shell.css:23624–23642: an inline, underlined lime button in
                // the outcome paragraph. The label omits the GitHub prefix.
                let word = url.strip_prefix("https://github.com/").unwrap_or(url).to_owned();
                let (folder, shown, url) = (s.commit.folder.clone(), result.clone(), url.clone());
                card = card.child(row().w_full().items_baseline()
                    .child(text("Pull request opened: ").font(type_::BODY.lh(type_::BODY.size * 1.5)).color(tone))
                    .child(link(&l, word, false).font(type_::BODY.lh(type_::BODY.size * 1.5))
                        .min_w(0.0).shrink().wrap_anywhere().key("commit-pr-link").cursor(rune::Cursor::Pointer)
                        .on_press(move |s: &mut State| open_pull_request_link(s, &folder, &shown, &url))));
                if let Some(why) = &s.commit.link_refusal {
                    card = card.child(said(why, l.c("amber-text")));
                }
            } else {
                card = card.child(said(&line, tone));
            }
        }
        // CommitChanges.tsx `CommitOutcome`: a refusal's one button is Back, a commit's is Done, each an `.lc-button`.
        let (word, key, back): (&str, &str, fn(&mut State)) = if refused {
            ("Back", "commit-back", |s: &mut State| s.commit.result = None)
        } else {
            ("Done", "commit-done", |s: &mut State| s.commit.open = false)
        };
        let l = crate::look::controls::Look::of(p);
        let button = crate::look::controls::button(&l, word, crate::look::controls::Tone::Neutral, false).key(key).on_press(back);
        return Some(place(card.child(row().gap(gap).child(button.border_layout()))));
    }
    match s.commit.changes.as_ref().filter(|(f, _)| f == &s.commit.folder).map(|(_, c)| c) {
        None | Some(FolderChanges::None(Nothing::NotARepository)) => {
            card = card.child(said("This folder is not a git repository.", l.c("text-secondary")));
        }
        Some(FolderChanges::None(Nothing::Clean)) => {
            card = card.child(said("Nothing in this folder is waiting to be committed.", l.c("text-secondary")));
        }
        Some(FolderChanges::Blocked { why, .. }) => {
            card = card.child(said(folder_commit::blocked_sentence(*why), l.c("text-secondary")));
        }
        Some(FolderChanges::Changes { branch, files, remote }) => {
            let n = files.len();
            card = card.child(
                row()
                    .items_baseline()
                    .gap(gap)
                    .child(text(format!("Commit {n} {}", if n == 1 { "file" } else { "files" }))
                        .font(rune::TextStyle { size: crate::look::type_::COMMIT_TARGET_LABEL_PX, weight: 500.0, line_height: crate::look::type_::COMMIT_TARGET_LABEL_PX * type_::LEADING, ..type_::BODY }).color(l.c("text-primary")))
                    .child(text(format!("on {branch}")).font(type_::BODY).color(l.c("text-muted"))),
            );
            let listed = if s.commit.all_shown { n } else { n.min(SHOWN_FILES) };
            let shown_files: std::sync::Arc<[ChangedFile]> = std::sync::Arc::from(&files[..]);
            let mut list = col().w_full().gap(2.0).max_h(220.0).key("commit-files")
                .scroll(ScrollSpec { stick_bottom: false });
            for (i, file) in files[..listed].iter().enumerate() {
                list = list.child(
                    row().w_full().items_baseline().gap(gap)
                        // One intrinsic monospaced character, shell.css:23542–23545.
                        .child(text(file.status.letter()).font(FILE_CAPTION).color(l.c(file_tone(file.status)))
                            .label(file.status.word()).help(file.status.word()).key(format!("commit-status-{i}")))
                        .child(text(file.path.clone()).font(FILE_CAPTION).color(l.c("text-secondary"))
                            .description(file.path.clone()).help(file.path.clone()).key(format!("commit-path-{i}"))
                            .min_w(0.0).shrink().truncate()),
                );
            }
            if !s.commit.all_shown && n > SHOWN_FILES {
                list = list.child(
                    row().w_full().child(link(&l, format!("and {} more", n - SHOWN_FILES), false)
                        .key("commit-more").on_press_tx(|s: &mut State, tx| {
                            s.commit.all_shown = true;
                            tx.instant(); // React expands the list without a layout transition (shell.css:23521–23530).
                        })),
                );
            }
            card = card.child(list);
            let busy = s.commit.working.is_some() || s.commit.drafting;
            let mut label_row = row().w_full().gap(gap).items_baseline()
                .child(text("Message").font(MESSAGE_LABEL).color(l.c("text-muted")))
                .child(rune::spacer());
            if let Some((teammate, _)) = selected_conversation(s) {
                let word = if s.commit.drafting {
                    format!("{} is writing it…", teammate.name)
                } else {
                    "Write it from the changes".to_owned()
                };
                let link = link(&l, word, busy).key("commit-write-it");
                label_row = label_row.child(if busy { link } else { link.on_press(draft) });
            }
            card = card.child(label_row);
            card = card.child(
                text_input(&s.commit.message, MESSAGE_FACE)
                    .key("commit-message")
                    .disabled(busy)
                    .label("Message")
                    .w_full()
                    .min_h(4.0 * MESSAGE_FACE.line_height + 18.0)
                    .max_h(18.0 * MESSAGE_FACE.line_height + 18.0)
                    .px(10.0)
                    .py(8.0)
                    .radius(l.t.px("radius-button"))
                    .border(1.0, l.c("border-card"))
                    .border_layout()
                    .focus_within_ring(1.0, -1.0, l.c("focus-edge-box"))
                    .focus_within_glow(3.0, l.c("focus-glow"))
                    .fill(l.c("bg-chrome"))
                    .color(l.c("text-primary"))
                    .on_edit(|s: &mut State| &mut s.commit.message),
            );
            if let Some(why) = &s.commit.draft_said {
                card = card.child(said(why, l.c("amber-text")));
            }
            let empty = s.commit.message.text.trim().is_empty();
            // CommitChanges.tsx `lc-commit__actions`: Commit is the `.lc-primarybutton`, Commit and push and Open a
            // pull request are `.lc-button`s after it, each disabled while one is working, a message is being
            // written, or the message is empty, and saying what it is doing while it does it.
            let l = crate::look::controls::Look::of(p);
            let action = |word: &str, working: &str, then: Then, primary: bool| -> El {
                let shown_word = if s.commit.working == Some(then) { working } else { word };
                let disabled = busy || empty;
                let b = if primary {
                    let b = crate::look::controls::primary_button(&l, shown_word, disabled)
                        .border(1.0, Color::TRANSPARENT);
                    // .lc-primarybutton:disabled (shell.css:11338–11340), distinct from .lc-button.
                    if disabled { b.opacity(0.38) } else { b }
                } else {
                    crate::look::controls::button(&l, shown_word, crate::look::controls::Tone::Neutral, disabled)
                }
                .border_layout().key(action_key(then));
                let shown_folder = s.commit.folder.clone();
                let shown_files = shown_files.clone();
                let shown_branch = branch.clone();
                if disabled {
                    b
                } else {
                    b.on_press(move |s: &mut State| {
                        if s.commit.folder == shown_folder {
                            go(s, then, &shown_files, &shown_branch);
                        }
                    })
                }
            };
            // The rightmost action wraps to the next line rather than bleeding through the card.
            let mut actions = row().w_full().gap(gap).center_y().flex_wrap()
                .child(action("Commit", "Committing…", Then::Commit, true));
            if remote.is_some() {
                actions = actions.child(action("Commit and push", "Pushing…", Then::Push, false));
            }
            if remote.as_ref().is_some_and(|r| r.pull_requests) {
                actions = actions.child(action("Open a pull request", "Opening…", Then::PullRequest, false));
            }
            card = card.child(actions);
            let mut note = "Made as you, with your own git name and hooks.".to_owned();
            if let Some(r) = remote.as_ref().filter(|r| r.pull_requests && &r.default_branch == branch) {
                note.push_str(&format!(" A pull request goes from a new branch; {} stays where it is.", r.default_branch));
            }
            card = card.child(said(&note, l.c("text-muted")));
        }
    }
    Some(place(card))
}

#[cfg(any(test, feature = "tooling"))]
/// Synthetic: four changed files on main of a GitHub repository with gh signed in, so every button shows.
pub(super) fn scene(s: &mut State) {
    use crate::folder_commit::{ChangeStatus, ChangedFile, Remote};
    team_scene(s);
    let folder = PathBuf::from("/tmp/locust-scene/pebble");
    let file = |path: &str, status| ChangedFile { path: path.into(), status };
    s.commit = Panel {
        open: true,
        folder: folder.clone(),
        changes: Some((
            folder,
            FolderChanges::Changes {
                branch: "main".into(),
                files: vec![
                    file("src/cart.ts", ChangeStatus::Modified),
                    file("src/cart.test.ts", ChangeStatus::Added),
                    file("README.md", ChangeStatus::Modified),
                    file("old/notes.md", ChangeStatus::Deleted),
                ],
                remote: Some(Remote { name: "origin".into(), upstream: true, default_branch: "main".into(), pull_requests: true }),
            },
        )),
        message: TextEdit::new("Fix the cart total\n\n- Fix the cart total\n- and add a test\n\nLocust-Teammate: Codec"),
        ..Panel::default()
    };
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}
#[cfg(any(test, feature = "tooling"))]
/// After a commit and pull request: what the panel says.
pub(super) fn done_scene(s: &mut State) {
    scene(s);
    s.commit.result = Some(CommitResult::Done {
        sha: "4f2c9a1b7e0d3c5a8f6e2d1c0b9a8f7e6d5c4b3a".into(),
        branch: "locust/fix-the-cart-total".into(),
        files: 4,
        left_out: Vec::new(),
        new_branch: Some("locust/fix-the-cart-total".into()),
        pushed: Some(true),
        pull_request_url: Some("https://github.com/someone/pebble/pull/7".into()),
        after: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder_commit::{ChangeStatus, ChangedFile, Nothing};

    #[test]
    fn commit_control_only_while_not_running_and_folder_has_changes() {
        let changes = FolderChanges::Changes {
            branch: "main".into(),
            files: vec![ChangedFile { path: "a".into(), status: ChangeStatus::Modified }],
            remote: None,
        };
        assert!(control_shown(false, false, Some(&changes)));
        assert!(!control_shown(false, true, Some(&changes)));
        assert!(control_shown(true, true, Some(&changes)));
        assert!(!control_shown(false, false, Some(&FolderChanges::None(Nothing::Clean))));
        assert!(!control_shown(false, false, None));
        assert!(control_shown(
            false,
            false,
            Some(&FolderChanges::Blocked { why: folder_commit::Blocked::Merging, files: vec![] }),
        ));
    }

    use rune::{Env, Runtime};

    /// The panel as `scene` opens it (four files on main, a GitHub remote with gh signed in), in a folder that does
    /// not exist, so a pressed button's git finds nothing to commit.
    fn panel(dark: bool) -> Runtime<State> {
        let mut s = State::default();
        scene(&mut s);
        let nowhere = std::env::temp_dir().join("locust-commit-panel-buttons-no-such-folder");
        if let Some((folder, _)) = s.commit.changes.as_mut() {
            *folder = nowhere.clone();
        }
        s.teammates[s.selected].folder = Some(nowhere.to_string_lossy().into_owned());
        s.commit.folder = nowhere;
        let mut rt = if dark {
            Runtime::new(s, |s, _| view(s, &Palette::new(true)).unwrap_or_else(el), (640.0, 700.0), Env::new(true, 1.0))
        } else {
            Runtime::new(s, |s, _| view(s, &Palette::new(false)).unwrap_or_else(el), (640.0, 700.0), Env::new(false, 1.0))
        };
        rt.frame(0.0);
        rt
    }

    #[test]
    fn light_commit_panel_paints_electrons_outer_shadow_ring() {
        let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
        let light = tokens.split_once(":root[data-theme='light'] {").unwrap().1;
        let shadow = light.split_once("--lc-shadow-menu: ").unwrap().1.split(';').next().unwrap();
        let ring = shadow.rsplit_once("rgba(").unwrap().1;
        let expected = crate::look::parse_color(&format!("rgba({ring}")).unwrap().premul(1.0);
        let rt = panel(false);
        let (rect, _) = rt.presented("commit-form").unwrap();
        assert!(rt.instances.iter().any(|i| i.border == expected && i.rect[2] > rect[2]));
    }

    fn press(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    }

    fn commit_dismissal_window() -> Runtime<State> {
        let mut s = State::default();
        scene(&mut s);
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
        s.browser.initialized = true;
        let mut rt = Runtime::new(s, |s, _| {
            col().w_full().h_full().child(view(s, &Palette::new(true)).unwrap_or_else(el))
                .child(row().key("outside-commit-fixture").role("button").focusable(true)
                    .child(text("Other control").font(type_::BODY))
                    .on_press(|s: &mut State| s.status = "Other control was pressed".into()))
                .child(text(s.status.clone()).key("outside-commit-receipt").font(type_::BODY))
        }, (740.0, 720.0), Env::new(true, 1.0));
        rt.on_key = Some(crate::on_key);
        rt.frame(0.0);
        rt
    }

    // CommitChanges.tsx:81–92 — a mousedown outside the form dismisses it
    // without swallowing that control's own press, except while busy/drafting.
    #[test]
    fn job207_commit_away_dismisses_on_down_but_the_other_control_still_acts() {
        for (working, drafting, closes) in [(None, false, true), (None, true, false), (Some(Then::Commit), false, false)] {
            let mut rt = commit_dismissal_window();
            rt.update(|s, _| { s.commit.working = working; s.commit.drafting = drafting; });
            rt.frame(0.016);
            assert!(rt.find("commit-form").is_some());
            let (x,y) = rt.find("outside-commit-fixture").unwrap();
            rt.pointer_down(x,y);
            rt.frame(0.016);
            assert_eq!(rt.find("commit-form").is_none(), closes, "the real outside down dismisses only idle Commit");
            rt.pointer_up(x,y);
            rt.frame(0.016);
            assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("outside-commit-receipt")
                && e.text.as_deref() == Some("Other control was pressed")));
        }
    }

    // CommitChanges.tsx:88–90 — Escape closes even while drafting but not
    // while a commit action is outstanding.
    #[test]
    fn job207_commit_escape_closes_unless_a_commit_action_is_working() {
        for (working, drafting, closes) in [(None,false,true), (None,true,true), (Some(Then::Commit),false,false)] {
            let mut rt = commit_dismissal_window();
            rt.update(|s, _| {
                s.commit.working = working;
                s.commit.drafting = drafting;
                s.draft.replace_text("My separate draft");
            });
            rt.frame(0.016);
            rt.key(Key::Escape.into());
            rt.frame(0.016);
            assert_eq!(rt.find("commit-form").is_none(), closes);
            if closes { assert_eq!(rt.state.draft.text, "My separate draft", "Escape dismisses Commit, not the unrelated draft"); }
        }
    }

    #[inline(never)]
    fn late_commit_message(reopen: bool, same_teammate: bool) {
        use std::sync::{mpsc,Arc,Mutex};
        use std::time::Duration;
        let (_temp,store) = crate::org::tests::temp_store();
        let folder = store.root().join("late-commit-message");
        std::fs::create_dir_all(&folder).unwrap();
        let mut s = State::default();
        scene(&mut s);
        crate::pages::show(&mut s,crate::pages::Page::Conversation);
        s.browser.initialized = true;
        for mate in &mut s.teammates { mate.folder = Some(folder.to_string_lossy().into_owned()); mate.busy = false; }
        s.commit.folder = folder.clone();
        s.commit.changes.as_mut().unwrap().0 = folder;
        // No remote may be contacted, even by the incidental folder read on reopening.
        if let Some((_,FolderChanges::Changes {remote,..})) = &mut s.commit.changes { *remote = None; }
        s.conversations.get_mut("codec").unwrap().conversation_id = Some("commit_message_a".into());
        s.conversations.get_mut("argon").unwrap().conversation_id = Some("commit_message_b".into());
        let (entered,enter) = mpsc::channel();
        let (release,held) = mpsc::channel();
        let held = Mutex::new(held);
        let (wake,landed) = mpsc::channel();
        s.commit.test_draft = Some(Arc::new(move || {
            entered.send(()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            Ok("Late message from A\n\nLocust-Teammate: Codec".into())
        }));
        s.commit_draft_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        let mut rt = Box::new(Runtime::new(s,|s,_| {
            col().w_full().h_full().child(control(s,&Palette::new(true),false)).children(view(s,&Palette::new(true)))
        },(740.0,720.0),Env::new(true,1.0)));
        rt.on_key = Some(crate::on_key);
        rt.frame(0.0);
        press(&mut rt,"commit-write-it");
        enter.recv_timeout(Duration::from_secs(30)).expect("actual draft button reached the held worker");
        if reopen {
            rt.key(Key::Escape.into()); rt.frame(0.016);
            assert!(rt.find("commit-form").is_none());
            // Reopen the SAME conversation: this is a different panel opening,
            // even though the folder, teammate and turn all remain the same.
            press(&mut rt,"commit-header");
        } else if same_teammate {
            // A new record with the same teammate and project changes
            // the addressed turn even when the panel itself stays open.
            rt.update(|s,_| {
                s.conversations.get_mut("codec").unwrap().conversation_id = Some("commit_message_same_teammate".into());
                crate::composer_wiring::sync_draft_key(s);
            });
            rt.frame(0.016);
            let (mate, conversation) = selected_conversation(&rt.state).unwrap();
            assert_eq!(mate.id, "codec");
            assert_eq!(conversation.conversation_id.as_deref(),Some("commit_message_same_teammate"));
        } else {
            // The panel can stay open across two conversations of the same folder.
            rt.update(|s,tx| crate::select_teammate(s,"argon",tx));
            rt.frame(0.016);
            assert_eq!(selected_conversation(&rt.state).unwrap().0.id,"argon");
        }
        assert!(rt.find("commit-form").is_some());
        let before = rt.state.commit.message.text.clone();
        assert!(!before.contains("Late message from A"));
        release.send(()).unwrap();
        landed.recv_timeout(Duration::from_secs(30)).expect("worker answer landed");
        rt.update(|s,_| {poll(s);});
        rt.frame(0.016);
        assert!(!rt.state.commit.drafting);
        assert_eq!(rt.state.commit.message.text,before,"the old draft must not overwrite the panel now on screen");
    }

    #[test]
    fn job254_c605_late_message_is_not_for_reopened_commit_form_even_in_same_conversation() {
        late_commit_message(true, false);
    }
    #[test]
    fn job254_c605_late_message_is_not_for_other_conversation_in_same_folder() {
        late_commit_message(false, false);
    }

    #[test]
    fn job254_c605_late_message_is_not_for_another_record_of_the_same_teammate() {
        late_commit_message(false, true);
    }


    // CommitChanges.tsx:71–78: returning to a quiet window reads Git again.
    // A real local repository gains a change while the window is unfocused.
    #[test]
    fn job207_commit_control_reads_the_folder_on_actual_window_return() {
        let (_temp, store) = crate::org::tests::temp_store();
        let folder = store.root().join("commit-return");
        std::fs::create_dir_all(&folder).unwrap();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git").current_dir(&folder).args(args).output().unwrap();
            assert!(out.status.success(), "fixture git: {}", String::from_utf8_lossy(&out.stderr));
        };
        git(&["init", "-q"]);
        git(&["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "commit", "--allow-empty", "-qm", "fixture"]);
        let mut s = State::default();
        crate::scenes::thread_end_scene(&mut s);
        s.browser.initialized = true;
        s.teammates[s.selected].folder = Some(folder.to_string_lossy().into_owned());
        s.ledger.as_mut().unwrap().header.folder = Some(folder.to_string_lossy().into_owned());
        s.commit.changes = Some((folder.clone(), FolderChanges::None(Nothing::Clean)));
        s.commit.open = false;
        let mut rt = Runtime::new(s, crate::view, (1400.0, 850.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("commit-header").is_none(), "clean Git has no Commit control");
        rt.window_focus(false);
        rt.frame(0.016);
        std::fs::write(folder.join("new.txt"), "a local edit").unwrap();
        let (wake, heard) = std::sync::mpsc::channel();
        rt.update(|s, _| s.commit_read_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); })));
        rt.window_focus(true);
        rt.frame(0.016);
        heard.recv_timeout(std::time::Duration::from_secs(30)).expect("refocus asks the real folder reader");
        rt.update(|s, _| { assert!(poll(s)); });
        rt.frame(0.016);
        assert!(rt.find("commit-header").is_some(), "the actual header offers Commit for the newly dirty folder");
    }

    // CommitChanges.tsx:59–78: a read answers for the folder it was asked about. The person has opened a conversation in
    // another folder meanwhile: the first folder's files must not offer a Commit there.
    #[test]
    fn an_answer_for_the_folder_just_left_never_offers_its_files_in_the_next_one() {
        let (_temp, store) = crate::org::tests::temp_store();
        let [left, now] = ["left", "now"].map(|name| {
            let folder = store.root().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            let out = std::process::Command::new("git").current_dir(&folder).args(["init", "-q"]).output().unwrap();
            assert!(out.status.success(), "fixture git: {}", String::from_utf8_lossy(&out.stderr));
            folder
        });
        std::fs::write(left.join("new.txt"), "a local edit").unwrap();
        let mut s = State::default();
        crate::scenes::thread_end_scene(&mut s);
        s.browser.initialized = true;
        s.commit.changes = None;
        let (wake, heard) = std::sync::mpsc::channel();
        s.commit_read_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
        read(&mut s, left.clone());
        heard.recv_timeout(std::time::Duration::from_secs(30)).expect("the first folder's read finished");
        s.teammates[s.selected].folder = Some(now.to_string_lossy().into_owned());
        s.ledger.as_mut().unwrap().header.folder = Some(now.to_string_lossy().into_owned());
        assert_eq!(root(&s), Some(now), "the conversation on screen is in the other folder");
        poll(&mut s);
        assert!(s.commit.changes.is_none(), "the folder left behind answered for this one: {:?}", s.commit.changes);
        assert!(s.commit_read_job.is_pending() || heard.try_recv().is_ok(), "the folder on screen is asked at once");
    }

    // CommitChanges.tsx `lc-commit__actions`: Commit (`lc-primarybutton`), Commit and push, Open a pull request (`lc-button`).
    #[test]
    fn the_commit_actions_are_buttons_with_electrons_words_in_its_order() {
        let rt = panel(true);
        let mut buttons: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("commit-action-")))
            .collect();
        // Electron shell.css:23615–23620 wraps the actions. Read row centers first (the
        // primary is 32px and the others 30px), then left to right on each row.
        buttons.sort_by(|a, b| {
            let center = |e: &rune::ElementInfo| e.rect[1] + e.rect[3] * 0.5;
            center(a).total_cmp(&center(b)).then_with(|| a.rect[0].total_cmp(&b.rect[0]))
        });
        let words: Vec<_> = buttons.iter().map(|e| (e.role, e.label.clone().unwrap_or_default())).collect();
        assert_eq!(
            words,
            vec![
                ("button", "Commit".to_owned()),
                ("button", "Commit and push".to_owned()),
                ("button", "Open a pull request".to_owned()),
            ]
        );
        assert!(buttons.iter().all(|b| b.rect[3] >= 30.0), "each is a button's height, not a line of text: {buttons:?}");
        assert!(buttons.iter().all(|b| b.fill.a > 0.0), "each is drawn on a fill: {buttons:?}");
        // The primary is the filled one: its fill differs from the outlined buttons beside it.
        assert_ne!(buttons[0].fill, buttons[1].fill);
        assert_eq!(buttons[1].fill, buttons[2].fill);
    }

    fn a_pressed_commit_keeps_the_snapshot_printed_on_its_form(change_branch: bool) {
        use std::{fs, process::Command};
        let folder = std::env::temp_dir().join(format!("locust-commit-branch-{}", locust_core::invariants::unique_nanos()));
        fs::create_dir_all(&folder).unwrap();
        let folder=folder.canonicalize().unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(folder.clone());
        let git = |args: &[&str]| {
            let result = Command::new("git").args(args).current_dir(&folder).output().unwrap();
            assert!(result.status.success(), "local fixture git {args:?}");
            String::from_utf8_lossy(&result.stdout).trim().to_owned()
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "Fixture"]); git(&["config", "user.email", "fixture@example.test"]);
        git(&["config", "commit.gpgsign", "false"]); git(&["config", "core.autocrlf", "false"]);
        fs::write(folder.join("sample.txt"), "old\n").unwrap(); git(&["add", "."]); git(&["commit", "-qm", "first"]);
        git(&["branch", "other"]); let before=git(&["rev-parse", "HEAD"]);
        fs::write(folder.join("sample.txt"), "new\n").unwrap();
        #[inline(never)]
        fn drawn(folder: &std::path::Path) -> Box<Runtime<State>> {
            let mut s=State::default(); scene(&mut s);
            s.teammates[s.selected].folder=Some(folder.to_string_lossy().into_owned());
            s.commit.folder=folder.to_path_buf();
            s.commit.changes=Some((folder.to_path_buf(), commits().changes(folder)));
            s.commit.message=TextEdit::new("Fixture commit");
            Box::new(Runtime::new(s, |s,_| view(s,&Palette::new(true)).unwrap_or_else(el), (640.0,700.0),Env::new(true,1.0)))
        }
        let mut rt=drawn(&folder); rt.frame(0.0);
        let (x,y)=rt.find("commit-action-commit").unwrap(); rt.pointer_down(x,y);
        if change_branch {
            git(&["switch", "-q", "other"]);
        } else {
            fs::remove_file(folder.join("sample.txt")).unwrap();
        }
        // The newer folder read has answered during the press, before it is redrawn.
        rt.state.commit.changes=Some((folder.clone(), commits().changes(&folder)));
        rt.pointer_up(x,y); rt.frame(0.0);
        let until=std::time::Instant::now()+std::time::Duration::from_secs(10);
        loop {
            rt.update(|s,_|{poll(s);}); rt.invalidate(); rt.frame(0.0);
            if rt.state.commit.result.is_some(){break;}
            assert!(std::time::Instant::now()<until,"the actual commit worker answers");
            std::thread::yield_now();
        }
        let Some(CommitResult::Refused(words))=&rt.state.commit.result else {panic!("the changed commit snapshot was not refused");};
        if change_branch { assert!(words.contains("main")&&words.contains("other")); }
        assert_eq!(git(&["rev-parse","main"]),before); assert_eq!(git(&["rev-parse","other"]),before);
        if change_branch {
            assert_eq!(fs::read(folder.join("sample.txt")).unwrap(),b"new\n");
        } else {
            assert!(!folder.join("sample.txt").exists());
        }
    }

    #[test]
    fn job256_c602_a_pressed_commit_keeps_the_branch_printed_on_its_form() {
        a_pressed_commit_keeps_the_snapshot_printed_on_its_form(true);
    }

    #[test]
    fn a_pressed_commit_keeps_the_file_status_printed_on_its_form() {
        a_pressed_commit_keeps_the_snapshot_printed_on_its_form(false);
    }

    #[test]
    fn each_commit_button_presses_its_own_action() {
        for (key, then) in [
            ("commit-action-commit", Then::Commit),
            ("commit-action-push", Then::Push),
            ("commit-action-pull-request", Then::PullRequest),
        ] {
            let mut rt = panel(true);
            press(&mut rt, key);
            let mut working = None;
            rt.update(|s, _| working = s.commit.working);
            assert_eq!(working, Some(then), "{key}");
        }
    }

    fn a_turn_starts_under_the_open_panel(rt: &mut Runtime<State>) {
        rt.update(|s, _| {
            s.flight = Some(Flight {
                teammate_id: s.teammates[s.selected].id.clone(),
                conversation_id: None,
                header: None,
                after_tip: None,
                message: None,
            });
        });
        rt.frame(0.016);
        assert!(turn_running(&rt.state) && rt.state.commit.open);
    }

    // CommitChanges.tsx:99,174–201: a new run hides the unopened header,
    // not the controls of the panel which is already open. The host checks
    // the shown files (main/folder-commit.ts:174–183), not the running flag.
    #[test]
    fn job208_open_commit_controls_keep_working_when_a_turn_starts() {
        let enabled = |rt: &Runtime<State>, key: &str| {
            !rt.accessibility_tree().nodes.iter()
                .find(|(_, node)| node.author_id() == Some(key))
                .expect("the open control").1.is_disabled()
        };
        for (key, then) in [
            ("commit-action-commit", Then::Commit),
            ("commit-action-push", Then::Push),
            ("commit-action-pull-request", Then::PullRequest),
        ] {
            let mut rt = panel(true);
            let (sent, heard) = std::sync::mpsc::channel();
            rt.state.commit.test_commit = Some(std::sync::Arc::new(move |action| {
                sent.send(action).unwrap();
                CommitResult::Refused("Fixture refused the commit.".into())
            }));
            a_turn_starts_under_the_open_panel(&mut rt);
            assert!(enabled(&rt, key), "{key} is still available");
            press(&mut rt, key);
            assert_eq!(heard.recv_timeout(std::time::Duration::from_secs(30)).unwrap(), then);
        }
        let mut rt = panel(true);
        let (sent, heard) = std::sync::mpsc::channel();
        rt.state.commit.test_draft = Some(std::sync::Arc::new(move || {
            sent.send(()).unwrap();
            Ok("Fixture commit text".into())
        }));
        a_turn_starts_under_the_open_panel(&mut rt);
        assert!(enabled(&rt, "commit-message"));
        assert!(enabled(&rt, "commit-write-it"));
        press(&mut rt, "commit-message");
        rt.key(Key::End.into());
        rt.key(Key::Text(" Added.".into()).into());
        rt.frame(0.016);
        assert!(rt.state.commit.message.text.contains(" Added."));
        press(&mut rt, "commit-write-it");
        heard.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    }

    #[test]
    fn an_empty_message_leaves_the_commit_buttons_unpressable() {
        let mut rt = panel(false);
        rt.update(|s, _| s.commit.message = TextEdit::new("   "));
        rt.frame(0.016);
        press(&mut rt, "commit-action-commit");
        let mut working = Some(Then::Push);
        rt.update(|s, _| working = s.commit.working);
        assert_eq!(working, None);
    }

    // Lane check of small-2 row 3. CommitChanges.tsx:190-201: each button is `disabled={working !== undefined || drafting
    // || message.trim().length === 0}`, and only the one working says so (`working === 'push' ? 'Pushing…' : 'Commit and
    // push'`), the others keeping their own words.
    #[test]
    fn while_one_commit_action_works_or_a_message_is_drafted_none_can_be_pressed_and_only_it_says_so() {
        let mut rt = panel(true);
        rt.update(|s, _| s.commit.working = Some(Then::Push));
        rt.frame(0.016);
        let said = |rt: &Runtime<State>, key: &str| {
            rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label).unwrap_or_else(|| panic!("no {key}"))
        };
        assert_eq!(
            [said(&rt, "commit-action-commit"), said(&rt, "commit-action-push"), said(&rt, "commit-action-pull-request")],
            ["Commit".to_owned(), "Pushing…".to_owned(), "Open a pull request".to_owned()]
        );
        for key in ["commit-action-commit", "commit-action-pull-request"] {
            press(&mut rt, key);
            let mut working = None;
            rt.update(|s, _| working = s.commit.working);
            assert_eq!(working, Some(Then::Push), "{key} pressed while Commit and push works");
        }

        let mut rt = panel(true);
        rt.update(|s, _| s.commit.drafting = true);
        rt.frame(0.016);
        press(&mut rt, "commit-action-commit");
        let mut working = Some(Then::Push);
        rt.update(|s, _| working = s.commit.working);
        assert_eq!(working, None, "Commit pressed while the message is being written");
    }

    // CommitChanges.tsx `CommitOutcome`: Done after a commit, Back after a refusal, each an `lc-button`.
    #[test]
    fn the_outcome_has_a_done_button_and_a_refusal_a_back_button() {
        let mut rt = panel(true);
        rt.update(|s, _| {
            s.commit.result = Some(CommitResult::Done {
                sha: "4f2c9a1".into(),
                branch: "main".into(),
                files: 4,
                left_out: Vec::new(),
                new_branch: None,
                pushed: None,
                pull_request_url: None,
                after: None,
            })
        });
        rt.frame(0.016);
        let done = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("commit-done")).expect("Done");
        assert_eq!((done.role, done.label.as_deref()), ("button", Some("Done")));
        press(&mut rt, "commit-done");
        let mut open = true;
        rt.update(|s, _| open = s.commit.open);
        assert!(!open, "Done closes the panel");

        let mut rt = panel(true);
        rt.update(|s, _| s.commit.result = Some(CommitResult::Refused("The folder changed since.".into())));
        rt.frame(0.016);
        let back = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("commit-back")).expect("Back");
        assert_eq!((back.role, back.label.as_deref()), ("button", Some("Back")));
        press(&mut rt, "commit-back");
        let mut gone = false;
        rt.update(|s, _| gone = s.commit.result.is_none());
        assert!(gone, "Back returns to the form");
    }

    #[test]
    fn poll_rereads_when_a_run_ends_and_when_the_folder_is_stale() {
        assert!(should_reread(true, false, false, false));
        assert!(!should_reread(true, true, false, false));
        assert!(should_reread(false, false, true, false));
        assert!(!should_reread(false, false, true, true));
        assert!(!should_reread(false, false, false, false));
    }

    #[test]
    fn draft_asks_are_the_last_five_with_attachments_stripped() {
        let preamble = crate::composer::attachments::with_attachments("Fix it", &["NOTES.md".into()]);
        let items: Vec<ledger::Item> = (0..6)
            .map(|i| ledger::Item::User(if i == 5 { preamble.clone() } else { format!("ask {i}") }))
            .collect();
        assert_eq!(
            draft_asks_from(&items),
            vec![
                "ask 1".to_owned(),
                "ask 2".to_owned(),
                "ask 3".to_owned(),
                "ask 4".to_owned(),
                "Fix it".to_owned(),
            ]
        );
    }
    #[test]
    fn job249_commit_link_worker_refusal_belongs_only_to_the_shown_result() {
        use std::sync::{Arc, Mutex, mpsc, atomic::{AtomicUsize, Ordering}};
        let mut rt = Box::new(panel(true));
        rt.update(|s, _| done_scene(s));
        rt.frame(0.016);
        let (entered, entries) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Arc::new(Mutex::new(held));
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        crate::desktop_open_ui::TEST_EXTERNAL.with(|slot| {
            *slot.borrow_mut() = Some(Arc::new(move |url| {
                entered.send(url.to_owned()).unwrap();
                let n = count.fetch_add(1, Ordering::SeqCst);
                if n == 0 { held.lock().unwrap().recv().unwrap(); }
                if n < 2 { Err("made-up refusal".into()) } else { Ok(()) }
            }));
        });
        let (woke, wakes) = mpsc::channel();
        crate::desktop_open_ui::setup(&rt.state, Arc::new(move || { let _ = woke.send(()); }));
        press(&mut rt, "commit-pr-link");
        assert!(entries.recv_timeout(Duration::from_secs(8)).unwrap().starts_with("https://"));
        assert!(rt.state.commit.link_refusal.is_none());
        // This is no longer that result. A late browser refusal must not
        // appear on the newly shown outcome.
        rt.update(|s, _| s.commit.result = Some(CommitResult::Refused("A different outcome.".into())));
        rt.frame(0.016);
        release.send(()).unwrap();
        let land = |rt: &mut Runtime<State>| {
            loop {
                if rt.update_if(|s, _| crate::desktop_open_ui::poll(s)) { break; }
                wakes.recv_timeout(Duration::from_secs(8)).unwrap();
            }
            rt.frame(0.016);
        };
        land(&mut rt);
        assert!(rt.state.commit.link_refusal.is_none());
        rt.update(|s, _| done_scene(s));
        rt.frame(0.016);
        press(&mut rt, "commit-pr-link");
        entries.recv_timeout(Duration::from_secs(8)).unwrap();
        land(&mut rt);
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("That link could not be opened. Nothing on this machine changed.")));
        press(&mut rt, "commit-pr-link");
        entries.recv_timeout(Duration::from_secs(8)).unwrap();
        land(&mut rt);
        assert!(rt.state.commit.link_refusal.is_none());
        crate::desktop_open_ui::TEST_EXTERNAL.with(|slot| { slot.borrow_mut().take(); });
    }

}

#[cfg(test)]
#[path = "commit_panel_port_tests.rs"]
mod port_tests;
