//! REVIEW CHANGES (Electron `ReviewChanges.tsx`, 0.439/0.440): a teammate's own branch, seen as a whole or turn by
//! turn, against where it left the person's branch, and Land it: the branch onto the person's as one commit of
//! theirs. Every reason it cannot land is read before the button is offered, so the card says the reason in place of
//! the button. A conflict is handed to the teammate as a turn in its own conversation.
//!
//! The git work (`worktrees::Manager`) runs off the window's thread, one request at a time.

use super::*;
use crate::look::{controls::{self, Look, Tone}, icons};
use locust_core::worktrees::{BranchReview, LandBlock, LandPreview, LandResult, Manager};
use std::path::PathBuf;
use std::time::Duration;

pub(super) struct Review {
    pub teammate_id: String,
    pub name: String,
    pub folder: PathBuf,
    pub review: Option<BranchReview>,
    pub preview: Option<LandPreview>,
    pub problem: Option<String>,
    /// The whole change (None), or one turn by its sha.
    pub showing: Option<String>,
    pub turn_text: Option<(String, String)>,
    /// What the last landing, or the last ask to resolve, did.
    pub note: Option<String>,
    pub editing: bool,
    pub message: TextEdit,
    pub working: bool,
    pub was_running: bool,
}

pub(super) enum Ask {
    Read,
    Turn(String),
    /// The message, and what the person read before pressing.
    Land(String, Box<LandPreview>),
    Resolve,
}

#[cfg(test)]
pub(super) struct TestHost {
    pub read: std::sync::Arc<dyn Fn() -> Answer + Send + Sync>,
    pub busy: std::sync::Arc<dyn Fn() -> bool + Send + Sync>,
}

pub(super) enum Answer {
    Read(Result<BranchReview, String>, Result<LandPreview, String>),
    Turn(String, Result<String, String>),
    Land(Result<LandResult, String>),
    Resolve(Result<Vec<String>, String>),
}

/// The teammate on screen, when it works on its own branch (the roster's `worktree`), with its project folder.
fn own_branch_teammate(s: &State) -> Option<(String, String, PathBuf)> {
    // The picked teammate, with or without a conversation yet (Electron's pickedTeammate).
    let teammate = selected_conversation(s).map(|(t, _)| t).or_else(|| s.teammates.get(s.selected))?;
    let folder = teammate.folder.as_ref()?;
    if teammate.runtime.as_deref() == Some("antigravity") {
        return None;
    }
    let team = crate::view_memo::team(s)?;
    let wants = team["teammates"]
        .as_array()?
        .iter()
        .any(|t| t["teammateId"] == teammate.id.as_str() && t["worktree"] == true);
    wants.then(|| (teammate.id.clone(), teammate.name.clone(), PathBuf::from(folder)))
}

/// Whether the teammate on screen has a branch to review: the Changes icon gives way to this one (Electron's header).
pub(super) fn applies(s: &State) -> bool {
    own_branch_teammate(s).is_some()
}

/// The header icon: only a teammate on its own branch has one to review.
pub(super) fn control(s: &State, p: &Palette) -> Option<El> {
    let target = own_branch_teammate(s)?;
    let (id, name, folder) = &target;
    let l = crate::look::controls::Look::of(p);
    let open = s.review.as_ref().is_some_and(|r| r.teammate_id == *id && r.folder == *folder);
    // App.tsx:10388–10394 and shell.css:15856–15879: this is the same
    // header glyph as Changes, Terminal and Activity, including its open wash.
    Some(crate::look::controls::head_glyph(
        &l, &crate::look::icons::DIFF,
        format!("Review {name}'s changes"),
        format!("Review changes: what {name} has saved on its own branch, whole or turn by turn"),
        open, false,
    ).checked(open).key("review-changes-open").on_press(move |s: &mut State| toggle(s, &target)))
}

fn toggle(s: &mut State, target: &(String, String, PathBuf)) {
    let Some((id, name, folder)) = own_branch_teammate(s).filter(|now| now == target) else { return };
    if s.review.as_ref().is_some_and(|r| r.teammate_id == id && r.folder == folder) {
        leave(s);
        return;
    }
    if s.review.as_ref().is_some_and(|r| r.working) { return; }
    // Its landing is still being made: the same panel again, never a second job beside it.
    if let Some(finishing) = s.review_finishing.take() {
        if finishing.teammate_id == id && finishing.folder == folder {
            s.review = Some(finishing);
        } else {
            s.review_finishing = Some(finishing);
        }
        return;
    }
    s.review_settling = None;
    s.review = Some(Review {
        teammate_id: id,
        name,
        folder,
        review: None,
        preview: None,
        problem: None,
        showing: None,
        turn_text: None,
        note: None,
        editing: false,
        message: TextEdit::default(),
        working: false,
        was_running: turn_running(s),
    });
    ask(s, Ask::Read);
}

/// The panel goes. A landing or a resolve that is being made goes on, and what came of it is still said (`poll`).
pub(super) fn leave(s: &mut State) {
    if let Some(r) = s.review.take_if(|r| r.working) {
        s.review_finishing = Some(r);
    }
    s.review = None;
    s.review_settling = None;
}

/// What came of a landing or a resolve whose panel was closed, in the window's line.
fn finished_out_of_sight(s: &mut State, r: Review, answer: Answer) {
    let (said, tone) = match answer {
        Answer::Land(Ok(LandResult::Landed { sha, onto, files, branch_reset })) =>
            (landed_sentence(&r.name, &onto, &sha, files.len(), branch_reset), StatusTone::Muted),
        Answer::Land(Ok(LandResult::Refused(why))) => (format!("{why} Your checkout is as it was."), StatusTone::Red),
        Answer::Land(_) => ("The landing could not be made. Your checkout is as it was.".into(), StatusTone::Red),
        Answer::Resolve(Ok(_)) => (format!("{0}'s branch is ready to resolve. Open Review changes to ask {0}.", r.name), StatusTone::Amber),
        Answer::Resolve(Err(why)) => (why, StatusTone::Red),
        Answer::Read(..) | Answer::Turn(..) => return,
    };
    s.status = said;
    s.status_tone = tone;
}

fn ask(s: &mut State, what: Ask) {
    if s.review_finishing.is_some() { return; }
    let Some(r) = &mut s.review else { return };
    let reading = matches!(what, Ask::Read | Ask::Turn(_));
    // The job keeps only the newest request: a read sent while a landing or a resolve is in flight would take its
    // answer's place, and the window would never say what the press did. That answer reads the branch again itself.
    if r.working {
        return;
    }
    if !reading {
        r.working = true;
    }
    #[cfg(test)]
    if matches!(what, Ask::Read) {
        if let Some(host) = &s.review_test_host {
            let read = host.read.clone();
            s.review_job.request((), move |_| read());
            return;
        }
    }
    let (folder, id, name) = (r.folder.clone(), r.teammate_id.clone(), r.name.clone());
    s.review_job.request((folder, id, name, what), |(folder, id, name, what)| {
        let manager = Manager::new(&folder);
        match what {
            Ask::Read => Answer::Read(manager.review(&id), manager.land_preview(&id, &name)),
            Ask::Turn(sha) => {
                let diff = manager.turn_diff(&id, &sha);
                Answer::Turn(sha, diff)
            }
            Ask::Land(message, seen) => Answer::Land(manager.land_as_read(&id, &name, &message, Some(&seen))),
            Ask::Resolve => Answer::Resolve(manager.resolve(&id, &name)),
        }
    });
}

/// A run of this teammate's is live: its turn is saved when it ends, so land waits for it.
fn busy(s: &State, teammate_id: &str) -> bool {
    // The checkpoint gap is deliberately still busy while the host's
    // answer is out. Do not offer a landing into an unfinished checkpoint
    // if the cached running list already let go of the turn.
    s.review_settling.is_some() && s.review.as_ref().is_some_and(|r| r.teammate_id == teammate_id)
        || crate::own_copies::busy(s, teammate_id)
}

/// The conversation's mode can edit files: a conflict can only be resolved in one that can.
fn can_edit(s: &State) -> bool {
    let shown = s
        .composer_mode
        .clone()
        .or_else(|| selected_conversation(s).map(|(t, _)| t.runs_in.clone()))
        .unwrap_or_default();
    shown != "ask" && shown != "plan"
}

/// Send a message in the teammate's conversation, as the person would, keeping what they were writing.
/// The words, the message being edited, the notes and commands waiting for it and the comparison being set up are the
/// person's, for their own next message. False when nothing was sent.
fn ask_teammate(s: &mut State, tx: &mut Tx, prompt: String) -> bool {
    if s.flight.is_some() {
        return false;
    }
    let draft = std::mem::take(&mut s.draft);
    let editing = s.edit.editing.take();
    let (notes_of, notes) = (s.diff_notes.owner.clone(), std::mem::take(&mut s.diff_notes.waiting));
    let commands = std::mem::take(&mut s.terminal.commands);
    let comparing = std::mem::replace(&mut s.compare.composer_mode, crate::compare_view::CompareComposerMode::Direct);
    let picks = s.picks.clone();
    s.draft.replace_text(prompt);
    send(s, tx);
    s.draft = draft;
    s.edit.editing = editing;
    // The send may have opened a conversation of its own, whose notes these are not.
    s.diff_notes.give_back(notes_of, notes);
    s.terminal.commands = commands;
    s.compare.composer_mode = comparing;
    s.picks = picks;
    s.flight.is_some()
}

pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    // The panel belongs to the teammate on screen.
    if let Some(r) = &s.review
        && !current_owner(s, &r.teammate_id, &r.folder)
    {
        leave(s);
        return true;
    }
    let mut landed = s.review_job.take();
    if landed.is_some() && let Some(r) = s.review_finishing.take() {
        finished_out_of_sight(s, r, landed.take().expect("checked above"));
        return true;
    }
    if let Some(answer) = landed
        && let Some(r) = &mut s.review
    {
        changed = true;
        match answer {
            Answer::Read(review, preview) => {
                match review {
                    Ok(review) => r.review = Some(review),
                    Err(why) => r.problem = Some(why),
                }
                match preview {
                    Ok(preview) => {
                        // A message the person has changed is theirs: the branch being read again does not replace it.
                        let theirs = r.editing && r.preview.as_ref().is_some_and(|p| r.message.text != p.draft);
                        if !theirs {
                            r.message = TextEdit::new(&preview.draft);
                        }
                        r.preview = Some(preview);
                    }
                    Err(why) => r.problem = Some(why),
                }
            }
            Answer::Turn(sha, diff) => match diff {
                Ok(diff) => r.turn_text = Some((sha, diff)),
                Err(why) => r.problem = Some(why),
            },
            Answer::Land(result) => {
                r.working = false;
                match result {
                    Ok(LandResult::Landed { sha, onto, files, branch_reset }) => {
                        r.note = Some(landed_sentence(&r.name, &onto, &sha, files.len(), branch_reset));
                        r.editing = false;
                        reread(s);
                    }
                    Ok(LandResult::Blocked(block)) => {
                        if let Some(preview) = &mut r.preview {
                            preview.block = Some(block);
                        }
                        r.editing = false;
                    }
                    Ok(LandResult::Refused(message)) => r.problem = Some(format!("{message} Your checkout is as it was.")),
                    Err(_) => r.problem = Some("The landing could not be made. Your checkout is as it was.".into()),
                }
            }
            Answer::Resolve(files) => {
                r.working = false;
                match files {
                    Ok(files) => {
                        let onto = r.preview.as_ref().and_then(|p| p.onto.clone()).unwrap_or_else(|| "your branch".into());
                        let name = r.name.clone();
                        let files = if files.is_empty() { "the files that conflict".to_owned() } else { files.join(", ") };
                        let asked = ask_teammate(s, tx, resolve_prompt(&onto, &files));
                        // Read again first: that takes away what the panel said before.
                        reread(s);
                        if let Some(r) = &mut s.review {
                            if asked {
                                r.note = Some(format!("Asked {name} to resolve {files}. Land it when that turn ends."));
                            } else {
                                r.problem = Some(format!("{name} could not be asked just now, so nothing was sent. Ask again to resolve {files}."));
                            }
                        }
                    }
                    Err(why) => r.problem = Some(why),
                }
            }
        }
    }
    changed | poll_settlement(s, now, tx)
}

// ReviewChanges.tsx:61–73: the on-screen turn may finish before the host
// writes its final checkpoint. Probe the host's land preview on a worker,
// then reread the branch once it is no longer blocked by that live turn.
const SETTLE_ATTEMPTS: u8 = 30;
const SETTLE_PAUSE: Duration = Duration::from_millis(500);

pub(super) struct Settlement {
    job: rune::Latest<bool>,
    remaining: u8,
    due: Option<f64>,
}

fn poll_settlement(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let running = turn_running(s);
    // App.tsx:11382–11395 mounts Review only on the workroom. A retained
    // native side panel's clock does not belong to another page (or to an
    // occluded/minimised window); a later visible poll resumes the wait.
    let visible = tx.shown() && crate::pages::is(s, crate::pages::Page::Conversation)
        && s.file_view.is_none() && !crate::beside::beside_shown(s);
    let Some(r) = &mut s.review else {
        s.review_settling = None;
        return false;
    };
    if running || !visible {
        // Cleanup on a new turn or when another side panel covers this one.
        // If the latter interrupted the wait, ask afresh upon returning.
        let interrupted = s.review_settling.take().is_some();
        r.was_running |= running || interrupted;
        return false;
    }
    let started = r.was_running;
    if started {
        r.was_running = false;
        s.review_settling = Some(Settlement {
            job: s.review_job.sibling(),
            remaining: SETTLE_ATTEMPTS,
            due: Some(now),
        });
    }
    let Some(wait) = &mut s.review_settling else { return false };
    if let Some(still_busy) = wait.job.take() {
        if still_busy {
            wait.due = Some(now + SETTLE_PAUSE.as_secs_f64());
            tx.wake_after(SETTLE_PAUSE);
        } else {
            s.review_settling = None;
            reread(s);
            return true;
        }
    }
    if wait.due.is_some_and(|due| now >= due) {
        wait.due = None;
        if wait.remaining == 0 {
            s.review_settling = None;
            reread(s);
            return true;
        }
        wait.remaining -= 1;
        #[cfg(test)]
        if let Some(host) = &s.review_test_host {
            let busy = host.busy.clone();
            wait.job.request((), move |_| busy());
            return started;
        }
        let (folder, id, name, store) = (r.folder.clone(), r.teammate_id.clone(), r.name.clone(), s.data.clone());
        wait.job.request((folder, id, name, store), |(folder, id, name, store)| {
            // main/index.ts:9795–9800: an unavailable preview stops the
            // wait; "nothing" isn't a busy block. A fresh engine answer,
            // not the window's draw-time cache, checks its recorded owner.
            let preview = Manager::new(&folder).land_preview(&id, &name);
            if !preview.is_ok_and(|p| p.block != Some(LandBlock::Nothing)) {
                return false;
            }
            store.is_some_and(|store| locust_core::engine_api::api().running_now().is_ok_and(|missions| {
                missions.iter().any(|mission| locust_core::people::owner_of(&store, mission).as_deref() == Some(id.as_str()))
            }))
        });
    }
    started
}

fn reread(s: &mut State) {
    // A landing or resolve in flight reads the branch again when it answers.
    if s.review.as_ref().is_some_and(|r| r.working) {
        return;
    }
    if let Some(r) = &mut s.review {
        r.showing = None;
        r.turn_text = None;
        r.problem = None;
        r.preview = None;
    }
    ask(s, Ask::Read);
}

pub(super) fn landed_sentence(name: &str, onto: &str, sha: &str, files: usize, branch_reset: bool) -> String {
    format!(
        "Landed on {onto} as {}: {files} {}, one commit of yours.{}",
        &sha[..sha.len().min(7)],
        if files == 1 { "file" } else { "files" },
        if branch_reset { format!(" {name}'s branch now starts from there.") } else { String::new() }
    )
}

pub(super) fn resolve_prompt(onto: &str, files: &str) -> String {
    format!(
        "Merging {onto} into your branch has begun, and {files} conflict. Resolve them: keep what both sides meant, remove every conflict marker, and change nothing else."
    )
}

fn listed(files: &[String]) -> String {
    if files.len() <= 3 { files.join(", ") } else { format!("{} and {} more", files[..2].join(", "), files.len() - 2) }
}

fn file_count(count: usize) -> String {
    format!("{count} {}", if count == 1 { "file" } else { "files" })
}

/// Electron's landBlockSentence: why it cannot land now, said with what would change it. `busy` is Electron's own
/// block for a teammate whose turn is running.
pub(super) fn block_sentence(block: Option<&LandBlock>, busy: bool, name: &str, onto: Option<&str>) -> Option<String> {
    let target = onto.unwrap_or("your branch");
    if busy {
        return Some(format!("{name} is working. Land it when the turn ends."));
    }
    Some(match block? {
        LandBlock::Nothing => format!("Nothing on {name}'s branch is new to {target}."),
        LandBlock::Detached => "Your checkout is not on a branch, so there is nowhere to land it. Check out a branch, then read it again.".into(),
        LandBlock::OldGit(version) => format!(
            "Landing needs git 2.38 or newer, to check for conflicts without touching your files; this machine has {}.",
            version.as_deref().unwrap_or("an older one")
        ),
        LandBlock::Unsaved(files) => format!("{name}'s folder has changes no turn saved yet ({}). Send {name} a message and that turn saves them.", listed(files)),
        LandBlock::Markers(files) => format!("Conflict markers are still in {} on {name}'s branch.", listed(files)),
        LandBlock::MarkersUnchecked => format!("Locust could not check {name}'s branch for conflict markers, so it will not land it yet. Read it again."),
        LandBlock::YourChanges(files) => format!(
            "You have unsaved changes in {}, which this landing would overwrite. Commit them or set them aside, then read it again.",
            listed(files)
        ),
        LandBlock::YourStaged(files) => format!(
            "You have staged changes in {}, and this landing would commit them with {name}'s. Commit or unstage them, then read it again.",
            listed(files)
        ),
        LandBlock::YourMerge => "You have a merge, cherry-pick or revert of your own that is not finished. Finish it or stop it, then read it again.".into(),
        LandBlock::Moved => format!("{name}'s branch or {target} has moved on since you read this, so nothing was landed. Read it again."),
        LandBlock::Conflicts(files) => format!("{} {} changed on {target} too, in the same places.", listed(files), if files.len() == 1 { "was" } else { "were" }),
        LandBlock::Merging => format!("{name}'s merge with {target} is not finished."),
    })
}

fn resolvable(block: Option<&LandBlock>) -> bool {
    matches!(block, Some(LandBlock::Conflicts(_) | LandBlock::Markers(_) | LandBlock::Merging))
}

#[derive(Clone, Copy)]
enum NoteTone { Muted, Warn, Done }

fn description(l: &Look) -> rune::TextStyle {
    l.ty.body.lh(l.ty.body.size * type_::LEADING)
}

fn caption(l: &Look) -> rune::TextStyle {
    l.ty.mono.lh(l.ty.mono.size * type_::LEADING)
}

// shell.css:20954–20971: only warning notes are boxed; the completion note stays in secondary ink.
fn note(words: String, tone: NoteTone, l: &Look) -> El {
    let ink = match tone {
        NoteTone::Muted => "text-muted",
        NoteTone::Warn => "amber-text",
        NoteTone::Done => "text-secondary",
    };
    let note = text(words).font(description(l)).color(l.c(ink)).wrap();
    match tone {
        NoteTone::Warn => note.px(l.t.px("space-4")).py(l.t.px("space-3")).radius(crate::look::shape::REVIEW_CHANGES_NOTE_SURFACE)
            .fill(l.c("amber-tint")).border(1.0, l.c("amber-border")).border_layout().role("status"),
        NoteTone::Done => note.role("status"),
        NoteTone::Muted => note,
    }
}

fn current_owner(s: &State, teammate_id: &str, folder: &std::path::Path) -> bool {
    own_branch_teammate(s).is_some_and(|(id, _, current)| id == teammate_id && current == folder)
}

#[derive(Clone)]
struct LandTarget {
    teammate: String,
    folder: PathBuf,
    preview: LandPreview,
    head: Option<String>,
}

impl LandTarget {
    fn new(r: &Review, preview: &LandPreview) -> Self {
        Self {
            teammate: r.teammate_id.clone(), folder: r.folder.clone(),
            preview: preview.clone(),
            head: r.review.as_ref().and_then(|b| b.turns.last()).map(|t| t.sha.clone()),
        }
    }

    fn current(&self, s: &State) -> bool {
        current_owner(s, &self.teammate, &self.folder)
            && s.review.as_ref().is_some_and(|r| {
                r.teammate_id == self.teammate && r.folder == self.folder
                    && !r.working
                    && r.preview.as_ref() == Some(&self.preview)
                    && r.review.as_ref().and_then(|b| b.turns.last()).map(|t| &t.sha) == self.head.as_ref()
            })
            && !busy(s, &self.teammate)
    }
}

fn confirm_land(s: &mut State, target: &LandTarget) {
    if !target.current(s) || target.preview.block.is_some() { return; }
    let Some(r) = s.review.as_ref().filter(|r| r.editing && !r.message.text.trim().is_empty()) else { return };
    let message = r.message.text.clone();
    ask(s, Ask::Land(message, Box::new(target.preview.clone())));
}

fn confirm_resolve(s: &mut State, target: &LandTarget) {
    if !target.current(s) || !resolvable(target.preview.block.as_ref()) || !can_edit(s) { return; }
    ask(s, Ask::Resolve);
}

/// LandCard: a refusal, Land on <branch>, or the commit message and Land it.
fn land_card(s: &State, r: &Review, l: &Look) -> Option<El> {
    let preview = r.preview.as_ref()?;
    let busy = busy(s, &r.teammate_id);
    if !busy && matches!(preview.block, Some(LandBlock::Nothing)) {
        return None;
    }
    let target = LandTarget::new(r, preview);
    let onto = preview.onto.clone().unwrap_or_else(|| "your branch".into());
    // shell.css:20978–20998; ReviewChanges.tsx:354–398 uses the two shared button styles.
    let actions = || row().gap(l.t.px("space-3")).center_y().flex_wrap();
    let mut card = col().w_full().gap(l.t.px("space-3")).padding(l.t.px("space-4")).radius(crate::look::shape::REVIEW_CHANGES_LAND_CARD_CARD)
        .fill(l.c("bg-raised")).border(1.0, l.c("border-card")).border_layout()
        .key("review-land").role("group").label("Land it");
    if let Some(sentence) = block_sentence(preview.block.as_ref(), busy, &r.name, preview.onto.as_deref()) {
        let tone = if busy { NoteTone::Muted } else { NoteTone::Warn };
        card = card.child(note(sentence, tone, l).key("review-land-block").role("status"));
        if !busy && resolvable(preview.block.as_ref()) {
            if can_edit(s) {
                let word = if matches!(preview.block, Some(LandBlock::Conflicts(_))) {
                    format!("Ask {} to resolve", r.name)
                } else {
                    format!("Ask {} to finish resolving", r.name)
                };
                let mut b = controls::primary_button(l, &word, r.working).key("review-resolve");
                if !r.working {
                    b = b.on_press(move |s: &mut State| confirm_resolve(s, &target));
                }
                card = card.child(actions().child(b));
            } else {
                card = card.child(note(
                    format!("{0} is in a mode that cannot edit files. Switch the mode to Edit, then ask {0} to resolve it.", r.name),
                    NoteTone::Muted, l,
                ));
            }
        }
        return Some(card);
    }
    let files = preview.files.len();
    if r.editing {
        let disabled = r.working || r.message.text.trim().is_empty();
        let mut land = controls::primary_button(l, if r.working { "Landing…" } else { "Land it" }, disabled)
            .key("review-land-it");
        if !disabled {
            let target = target.clone();
            land = land.on_press(move |s: &mut State| confirm_land(s, &target));
        }
        let resize_target = target.clone();
        let mut cancel = controls::button(l, "Cancel", Tone::Neutral, r.working).key("review-land-cancel");
        if !r.working {
            cancel = cancel.on_press(move |s: &mut State| {
                if target.current(s) && let Some(r) = &mut s.review {
                    r.editing = false;
                }
            });
        }
        // ReviewChanges.tsx:373–379 and shell.css:21000–21012. The native grip takes its height
        // from the used box, including the 8px pads and 1px borders on both sides.
        let mono = crate::look::type_::SIDEBAR_MONO_CAPTION;
        let style = mono.lh(mono.size * 1.5);
        let lines = (r.message.text.split('\n').count() + 1).clamp(4, 10) as f32;
        card = card
            .child(text(format!("The commit on {onto}")).font(caption(l)).color(l.c("text-muted")))
            .child(rune::resize_textarea_vertical(
                text_input(&r.message, style)
                    .key("review-land-message")
                    .label(format!("The commit on {onto}"))
                    .w_full().px(10.0).py(8.0)
                    .fill(l.c("bg-chrome")).border(1.0, l.c("border-card")).border_layout()
                    .radius(l.t.px("radius-button")).color(l.c("text-primary"))
                    // The panel can go in the frame of the press.
                    .on_edit(|s: &mut State| match &mut s.review {
                        Some(r) => &mut r.message,
                        None => &mut s.review_gone,
                    }),
                &r.message,
                rune::VerticalTextarea {
                    initial_height: lines * style.line_height + 18.0,
                    min_height: 18.0,
                    handle_key: "review-resize-message".into(),
                },
                move |s: &mut State| {
                    // Landing disables the buttons, not Electron's textarea (ReviewChanges.tsx:373–387).
                    let r = s.review.as_mut()?;
                    (r.editing && r.teammate_id == resize_target.teammate && r.folder == resize_target.folder
                        && r.preview.as_ref() == Some(&resize_target.preview)).then_some(&mut r.message)
                },
            ))
            .child(note(
                format!("{}, one commit made as you. Your commit hooks run; if one refuses, your checkout is left as it was.", file_count(files)),
                NoteTone::Muted, l,
            ))
            .child(actions().child(land).child(cancel));
    } else {
        card = card.child(actions()
            .child(controls::primary_button(l, &format!("Land on {onto}"), r.working).key("review-land-start")
                .on_press(move |s: &mut State| {
                    if target.current(s) && let Some(r) = &mut s.review {
                        r.message.begin_textarea_resize();
                        r.editing = true;
                    }
                }))
            .child(note(format!("{} as one commit", file_count(files)), NoteTone::Muted, l)),
        );
    }
    Some(card)
}

#[cfg(test)]
/// The diff of one file, drawn as DiffView.tsx draws it (diff_view.rs): the first two hunks with the rest behind a
/// button, unchanged lines folded, what changed within a line marked, review-note controls when `may_note` holds for
/// the teammate on screen, and Copy and the closing statement at the foot: all of it shown, or, when the recorded text
/// is shorter than the change (`truncated`), that the rest was not recorded: never in silence.
pub(super) fn file_diff(
    s: &State,
    folder: Option<&str>,
    may_note: bool,
    f: &changes::File,
    truncated: bool,
    p: &Palette,
) -> El {
    file_diff_reported(s, folder, may_note, f, truncated, None, p)
}

/// `file_diff` for a change whose runtime counted its lines before the record was bounded (`reported`): when the
/// record was cut, the foot says what the runtime counted in all.
pub(super) fn file_diff_reported(
    s: &State,
    folder: Option<&str>,
    may_note: bool,
    f: &changes::File,
    truncated: bool,
    reported: Option<(usize, usize)>,
    p: &Palette,
) -> El {
    diff_card(s, folder, may_note, f, truncated, reported, p, None, "drawer")
}

/// ActivityCard.tsx:648–657 mounts this result inside the specific column's ActivityCard,
/// so two matching file paths and hunks in different columns do not share fold state.
pub(super) fn file_diff_in_column(
    s: &State, scope: &str, folder: Option<&str>, f: &changes::File, truncated: bool,
    reported: Option<(usize, usize)>, p: &Palette,
) -> El {
    #[cfg(test)]
    COLUMN_DIFF_FOLDERS.with_borrow_mut(|capture| {
        if let Some(capture) = capture {
            capture.push((f.path.clone(), folder.map(std::path::PathBuf::from)));
        }
    });
    diff_card(s, folder, false, f, truncated, reported, p, None, scope)
}

fn diff_card(
    s: &State, folder: Option<&str>, may_note: bool, f: &changes::File, truncated: bool,
    reported: Option<(usize, usize)>, p: &Palette, review: Option<&Look>, scope: &str,
) -> El {
    let (a, d) = f.counts();
    // Match the file header's 10px side inset in Changes itself
    // (shell.css:8171–8184); the old shared Undo header touched the rail.
    let mut head = row().w_full().px(10.0).center_y();
    if let Some(l) = review {
        // ReviewChanges.tsx:199–209, shell.css:21065–21084. The audit's path colour misses the more specific name rule.
        head = head.gap(l.t.px("space-2")).key(format!("review-file-head-{}", f.path))
            .child(text(f.path.clone()).font(caption(l)).color(l.c("text-primary")).shrink().truncate());
        if f.status != "MODIFIED" {
            head = head.child(text(f.status.to_lowercase()).font(caption(l)).color(l.c("text-muted")));
        }
    } else {
        head = head.gap(8.0)
            .child(text(f.path.clone()).font(rune::TextStyle::new(crate::look::type_::REVIEW_FILE_PATH_PX, 500.0).mono()).color(p.text).shrink().truncate());
        if f.status != "MODIFIED" {
            head = head.child(text(f.status.to_lowercase()).font(type_::LABEL).color(p.muted));
        }
    }
    // DiffView.tsx's foot: Copy, as Claude Code offers it (0.649), the code as it reads after the change. A deleted
    // file has no code after it, and no Copy.
    let copy = f.after().map(|after| {
        text("Copy")
            .font(type_::LABEL)
            .color(p.secondary)
            .role("button")
            .label(format!("Copy the new code in {}", f.path))
            .key(format!("diff-copy/{}", f.path))
            .on_press_tx(move |_: &mut State, tx: &mut Tx| crate::reply_actions::request_copy(tx, after.clone()))
    });
    let section = if review.is_some() {
        col().role("region").label(f.path.clone()).key(format!("review-file-{}", f.path))
    } else { col() };
    section
        .w_full()
        .gap(review.map_or(2.0, |l| l.t.px("space-2")))
        .child(head.child(crate::changes_panel::line_count_marks(a, d, p)))
        .child(crate::diff_view::diff_view(s, crate::diff_view::Place::of(scope, f), f, truncated, reported, (folder, may_note), copy, p))
}

fn show_turn(s: &mut State, owner: &str, folder: &std::path::Path, sha: &str) {
    if !current_owner(s, owner, folder) { return; }
    let Some(r) = &mut s.review else { return; };
    if r.working || r.teammate_id != owner || r.folder != folder
        || !r.review.as_ref().is_some_and(|r| r.turns.iter().any(|turn| turn.sha == sha))
    {
        return;
    }
    r.showing = Some(sha.to_owned());
    if !r.turn_text.as_ref().is_some_and(|(at, _)| at == sha) {
        ask(s, Ask::Turn(sha.to_owned()));
    }
}

pub(super) fn panel(s: &State, p: &Palette) -> Option<El> {
    // The file panel holds one thing (App.tsx): an open file, then the conversation beside, come before Review changes.
    if s.file_view.is_some() || crate::beside::beside_shown(s) {
        return None;
    }
    let r = s.review.as_ref()?;
    let l = Look::of(p);
    let title = match &r.review {
        None => "Reading the branch…".to_owned(),
        Some(review) => match &review.against {
            Some(against) => format!("{} against {against}", review.branch),
            None => review.branch.clone(),
        },
    };
    let owner = r.teammate_id.clone();
    let folder = r.folder.clone();
    let close_owner = owner.clone();
    let close_folder = folder.clone();
    let glyph_button = |icon: &'static rune::Icon, label: &str, tip: &str| row()
        .size(19.0, 19.0).center().radius(l.t.px("radius-control"))
        .hover(l.c("bg-control")).focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .role("button").label(label.to_owned()).help(tip.to_owned())
        .child(controls::glyph(&l, icon, 13.0, Some(l.c("text-muted"))).group_color(l.c("text-primary")));
    let name_style = type_::BODY_INHERITED.lh(l.t.px("text-body") * type_::LEADING);
    // ReviewChanges.tsx:111–129, shell.css:20917–20930,21152–21189.
    let head = row()
        .w_full().key("review-head")
        .gap(l.t.px("space-3")).center_y().px(l.t.px("space-5")).py(l.t.px("space-4"))
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(controls::glyph(&l, &icons::DIFF, 14.0, Some(l.c("text-muted"))).key("review-icon"))
        .child(col().gap(1.0).shrink().min_w(0.0)
            .child(text(format!("Review {}'s changes", r.name)).font(name_style)
                .color(l.c("text-primary")).truncate().key("review-title"))
            .child(text(title).font(caption(&l)).color(l.c("text-muted")).truncate().key("review-branch")))
        .child(rune::spacer())
        .child(glyph_button(&icons::REFRESH, "Read it again", "Read the branch again")
            .on_press(move |s: &mut State| {
                if s.review.as_ref().is_some_and(|r| r.teammate_id == owner && r.folder == folder)
                    && current_owner(s, &owner, &folder)
                {
                    reread(s);
                }
            }).key("review-reread"))
        .child(glyph_button(&icons::CLOSE, "Close", "Close")
            .on_press(move |s: &mut State| {
                if s.review.as_ref().is_some_and(|r| {
                    r.teammate_id == close_owner && r.folder == close_folder
                }) {
                    leave(s);
                }
            }).key("review-close"));
    let mut body = col().w_full().gap(l.t.px("space-4")).padding(l.t.px("space-5")).key("review-body");
    if let Some(problem) = &r.problem {
        body = body.child(note(problem.clone(), NoteTone::Warn, &l).key("review-problem"));
    }
    if let Some(review) = &r.review {
        if let Some(done) = &r.note {
            body = body.child(note(done.clone(), NoteTone::Done, &l).key("review-note"));
        }
        let turns = &review.turns;
        body = body.child(note(
            if turns.is_empty() {
                format!("Nothing new on {}. Each turn {} finishes is saved there as it ends.", review.branch, r.name)
            } else {
                format!(
                    "{} {} saved on {} since it left {}. Nothing here is in your branch until you land it.",
                    turns.len(),
                    if turns.len() == 1 { "turn" } else { "turns" },
                    review.branch,
                    review.against.as_deref().unwrap_or("your checkout")
                )
            },
            NoteTone::Muted, &l,
        ).key("review-summary"));
        if !turns.is_empty()
            && let Some(card) = land_card(s, r, &l)
        {
            body = body.child(card);
        }
        if !review.uncommitted.is_empty() {
            let n = review.uncommitted.len();
            body = body.child(note(
                format!(
                    "Not saved on the branch yet ({n}): {}{}. A turn may still be running, or these were edited by hand.",
                    review.uncommitted.iter().take(5).cloned().collect::<Vec<_>>().join(", "),
                    if n > 5 { format!(" and {} more", n - 5) } else { String::new() }
                ),
                NoteTone::Warn, &l,
            ).key("review-uncommitted"));
        }
        let text_now = match &r.showing {
            None => review.diff.clone(),
            Some(sha) => r.turn_text.as_ref().filter(|(at, _)| at == sha).map(|(_, d)| d.clone()),
        };
        let files = text_now.as_deref().map(changes::parse).unwrap_or_default();
        if !turns.is_empty() {
            let whole_files = match &review.diff {
                Some(diff) => changes::parse(diff).len(),
                None => turns.iter().flat_map(|t| t.files.iter()).collect::<std::collections::HashSet<_>>().len(),
            };
            // ReviewChanges.tsx:161–190 and shell.css:21020–21057.
            let tab_ink = |active| l.c(if active { "text-primary" } else { "text-secondary" });
            let tab = |key: String, label: El, meta: String, active: bool| {
                let el = row().w_full().gap(l.t.px("space-3")).center_y().px(10.0).py(6.0)
                    .radius(crate::look::shape::REVIEW_CHANGES_EL)
                    .child(label.grow(1.0).min_w(0.0).shrink())
                    .child(text(meta).font(caption(&l)).color(l.c("text-muted")))
                    .key(key).role("tab").focus_selected(active).focusable(true)
                    .focus_ring(2.0, 2.0, l.c("focus-ring"));
                if active {
                    el.fill(l.c("hover-surface-strong"))
                } else {
                    el.hover(l.c("hover-surface"))
                }
            };
            let whole = r.showing.is_none();
            let owner = r.teammate_id.clone();
            let folder = r.folder.clone();
            let mut list = col().w_full().gap(2.0).role("tablist").label("What to show").focus_group().key("review-tabs").child(
                tab("review-whole".into(), text("The whole change").font(description(&l)).color(tab_ink(whole)),
                    file_count(whole_files), whole)
                    .on_press(move |s: &mut State| {
                        if let Some(r) = &mut s.review
                            && r.teammate_id == owner && r.folder == folder
                        {
                            r.showing = None;
                        }
                    }),
            );
            for (index, turn) in turns.iter().enumerate() {
                let ago = crate::people_panel::ago_label(&turn.at).map(|a| format!(" · {a}")).unwrap_or_default();
                let meta = if turn.merge {
                    format!("merge with {}{ago}", review.against.as_deref().unwrap_or("your branch"))
                } else {
                    format!("{}{ago}", file_count(turn.files.len()))
                };
                let sha = turn.sha.clone();
                let owner = r.teammate_id.clone();
                let folder = r.folder.clone();
                let active = r.showing.as_deref() == Some(turn.sha.as_str());
                let hint = format!("{}: {}", turn.sha.chars().take(12).collect::<String>(), turn.files.join(", "));
                list = list.child(
                    tab(
                        format!("review-turn-{}", index + 1),
                        row().gap(l.t.px("space-3"))
                            .child(text((index + 1).to_string()).font(caption(&l)).color(l.c("text-muted")))
                            .child(text(turn.subject.clone()).font(description(&l)).color(tab_ink(active)).shrink().truncate()),
                        meta, active,
                    ).help(hint)
                        .on_press(move |s: &mut State| show_turn(s, &owner, &folder, &sha)),
                );
            }
            body = body.child(list);
            if r.showing.is_none() && review.diff.is_none() {
                body = body.child(note("The whole change is too large to show at once. Pick a turn to see it turn by turn.".into(), NoteTone::Muted, &l));
            }
            if text_now.as_deref().is_some_and(|t| t.trim().is_empty()) {
                body = body.child(note("No difference in text: the change is only to file modes or binary files.".into(), NoteTone::Muted, &l));
            }
        }
        let may_note = crate::diff_notes_ui::may_note(s)
            && selected_conversation(s).is_some_and(|(t, _)| t.id == r.teammate_id);
        for f in &files {
            body = body.child(diff_card(s, r.folder.to_str(), may_note, f, false, None, p, Some(&l), "drawer"));
        }
    }
    Some(
        col()
            .key("review-changes")
            .role("complementary")
            .label("Review changes")
            // tokens.css --lc-viewer-width; a true viewport-relative width needs the shell's layout subscription.
            .w_frac(0.44).min_w(420.0).max_w(520.0)
            .h_full()
            .fill(l.c("bg-chrome"))
            .border_sides([0.0, 0.0, 0.0, 1.0], l.c("border-hairline")).border_layout()
            .child(head)
            .child(body.grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })),
    )
}

#[cfg(test)]
#[path = "land_block_words_tests.rs"]
mod land_block_words_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_it_cannot_land_is_said_in_electrons_words() {
        let f = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let say = |block: LandBlock| block_sentence(Some(&block), false, "Wren", Some("main")).unwrap();
        assert_eq!(say(LandBlock::Nothing), "Nothing on Wren's branch is new to main.");
        assert_eq!(block_sentence(None, true, "Wren", Some("main")).unwrap(), "Wren is working. Land it when the turn ends.");
        assert_eq!(say(LandBlock::Detached), "Your checkout is not on a branch, so there is nowhere to land it. Check out a branch, then read it again.");
        assert_eq!(say(LandBlock::OldGit(Some("2.30.1".into()))), "Landing needs git 2.38 or newer, to check for conflicts without touching your files; this machine has 2.30.1.");
        assert_eq!(say(LandBlock::OldGit(None)), "Landing needs git 2.38 or newer, to check for conflicts without touching your files; this machine has an older one.");
        assert_eq!(say(LandBlock::Unsaved(f(&["a.py", "b.py", "c.py", "d.py"]))), "Wren's folder has changes no turn saved yet (a.py, b.py and 2 more). Send Wren a message and that turn saves them.");
        assert_eq!(say(LandBlock::Markers(f(&["cart.py"]))), "Conflict markers are still in cart.py on Wren's branch.");
        assert_eq!(say(LandBlock::MarkersUnchecked), "Locust could not check Wren's branch for conflict markers, so it will not land it yet. Read it again.");
        assert_eq!(say(LandBlock::YourChanges(f(&["cart.py"]))), "You have unsaved changes in cart.py, which this landing would overwrite. Commit them or set them aside, then read it again.");
        assert_eq!(say(LandBlock::YourStaged(f(&["cart.py"]))), "You have staged changes in cart.py, and this landing would commit them with Wren's. Commit or unstage them, then read it again.");
        assert_eq!(say(LandBlock::YourMerge), "You have a merge, cherry-pick or revert of your own that is not finished. Finish it or stop it, then read it again.");
        assert_eq!(say(LandBlock::Moved), "Wren's branch or main has moved on since you read this, so nothing was landed. Read it again.");
        assert_eq!(say(LandBlock::Conflicts(f(&["cart.py", "tax.py"]))), "cart.py, tax.py were changed on main too, in the same places.");
        assert_eq!(block_sentence(Some(&LandBlock::Merging), false, "Wren", None).unwrap(), "Wren's merge with your branch is not finished.");
        assert_eq!(block_sentence(None, false, "Wren", Some("main")), None);
        assert_eq!(landed_sentence("Wren", "main", "8ec6c8c1234", 1, false), "Landed on main as 8ec6c8c: 1 file, one commit of yours.");
    }
}

#[cfg(test)]
mod race_tests {
    use super::*;

    /// The job keeps only the newest request: a turn ending while a landing is in flight must not send a read that
    /// would take the landing's answer's place.
    #[test]
    fn no_read_is_sent_while_a_landing_is_in_flight() {
        let mut s = State::default();
        s.review = Some(Review {
            teammate_id: "tm_codec".into(),
            name: "Codec".into(),
            folder: std::env::temp_dir(),
            review: None,
            preview: Some(LandPreview { branch: "locust/codec".into(), read_at: Default::default(), onto: Some("main".into()), files: vec![], draft: String::new(), block: None }),
            problem: None,
            showing: None,
            turn_text: None,
            note: None,
            editing: true,
            message: TextEdit::default(),
            working: true,
            was_running: true,
        });
        reread(&mut s);
        ask(&mut s, Ask::Turn("abc".into()));
        assert!(!s.review_job.is_pending(), "a read was sent while the landing was in flight");
        assert!(s.review.as_ref().unwrap().preview.is_some(), "the card was cleared under the landing");
    }
}

#[cfg(test)]
#[path = "review_changes_port_tests.rs"]
mod port_tests;

// The recorded diff renders hunks, not a second read of the live file. Observe
// the workspace at the real DiffView call without enabling line-note controls.
#[cfg(test)]
pub(super) type ColumnDiffFolders = Vec<(String, Option<std::path::PathBuf>)>;
#[cfg(test)]
thread_local! {
    pub(super) static COLUMN_DIFF_FOLDERS: std::cell::RefCell<Option<ColumnDiffFolders>> =
        const { std::cell::RefCell::new(None) };
}
