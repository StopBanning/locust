//! A turn on your cloud computer, in the thread: what became of its change (Electron `CloudTurn.tsx`
//! `CloudChangeCard`, 0.761-0.762, at main 3f8b2e0b2), drawn under the turn's work as `Thread.tsx` draws it. The
//! change stays on the cloud computer until the person brings it home (Apply), sends it to a pull request, or puts it
//! back (Discard), and the card is the only place any of the three starts: nothing runs without its press, Discard
//! asks first, and a press made on a card that has changed since it was drawn runs nothing.
//!
//! Line numbers below are CloudTurn.tsx's and shell.css's at 3f8b2e0b2. The marker that says where the turn ran is
//! messages.rs `cloud_marker` (`CloudMarker`, :19-29); the note `.lc-thread__note` is messages.rs `thread_note`; the
//! change as read is diff_view.rs (`DiffView`).
//!
//! What a card holds between frames (its `useState`s, :54-62) is kept here, by the turn's mission, as the component
//! kept its own. The pull request's message is a `TextEdit` the window's state lends the box (`Around::message`); a
//! place with no cloud computer to send it to is offered no pull request, as a card with no `onPullRequest` is not
//! (:243).

use super::*;
use crate::look::controls::{self as controls, Look, Tone};
use crate::look::type_;
use locust_core::cloud_turns::{CloudChangeFile, CloudPullRequest, CloudTurnOutcome, CloudTurnState, PublicCloudTurn};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// :32: how many files the card lists before it says how many more.
pub(crate) const FILES_LISTED: usize = 6;

/// :75, while what an ended turn changed there is being read.
pub(crate) const READING_WHAT_IT_CHANGED: &str = "Reading what it changed on your cloud computer…";
/// :76.
pub(crate) const NOTHING_CHANGED: &str = "No files changed on your cloud computer";
/// :77.
pub(crate) const PUT_BACK: &str = "Its change was put back on your cloud computer";
/// :79.
pub(crate) const COULD_NOT_BE_READ: &str = "What it changed on your cloud computer could not be read.";
/// :86.
pub(crate) const BROUGHT_HOME: &str = "Brought into this folder";
/// :95.
pub(crate) const SENT_TO_A_PULL_REQUEST: &str = "Sent to a pull request on GitHub";
/// :110.
pub(crate) const OPEN_ON_GITHUB: &str = "Open on GitHub";
/// :161, the card's region.
pub(crate) const REGION: &str = "The change on your cloud computer";
/// :164, its heading.
pub(crate) const TITLE: &str = "The change is on your cloud computer";
/// :174.
pub(crate) const NOT_HERE_YET: &str = "not here yet";
/// :223.
pub(crate) const ASK: &str = "Put the cloud copy back to where this conversation began there?";
/// :232.
pub(crate) const SHOW_THE_CHANGE: &str = "Show the change";
pub(crate) const HIDE_THE_CHANGE: &str = "Hide the change";
/// :238, Apply's title.
pub(crate) const APPLY_TITLE: &str = "Its change comes into this folder, not committed, so you can look before you keep it";
/// :264, the card's foot beside its buttons.
pub(crate) const NOTE_BUTTONS: &str =
    "Apply brings it into this folder, not committed, so you can look before you keep it. Or reply below: the next turn carries on from it there.";
/// :262, the foot while a new pull request's message is written.
pub(crate) const NOTE_NEW_PULL_REQUEST: &str = "The first line is its title. It goes to GitHub on a branch of its own, holding only this change and committed as you: nothing else in this folder goes with it.";
/// :268.
pub(crate) const READING_THE_CHANGE: &str = "Reading the change…";
/// :269.
pub(crate) const DID_NOT_ANSWER: &str = "Your cloud computer did not answer. Try again in a moment.";
/// App.tsx:9095 and :9108 at 3f8b2e0b2: what Apply, Discard and a pull request answer with no desktop bridge.
pub(crate) const NOT_READY: &str = "Locust is not ready yet.";

/// :263: the foot while more is added to the conversation's open pull request.
pub(crate) fn note_add_to(number: u64) -> String {
    format!("It goes to pull request #{number} as one more commit, made as you: nothing else in this folder goes with it.")
}

/// :197 and :253, the pull request's button and group: a new one, or one more commit on the conversation's own.
fn pull_request_words(open: Option<&CloudPullRequest>) -> String {
    open.map_or_else(|| "Open a pull request".to_owned(), |pr| format!("Add to pull request #{}", pr.number))
}

/// `cloudChangeWords` (shared/cloud-computer.ts at 3f8b2e0b2): every count said, zeros too.
pub(crate) fn change_words(files: &[CloudChangeFile]) -> String {
    let added: u64 = files.iter().map(|f| f.added).sum();
    let removed: u64 = files.iter().map(|f| f.removed).sum();
    format!("{} {} · +{added} −{removed}", files.len(), if files.len() == 1 { "file" } else { "files" })
}

/// What the window asks of the cloud computer for a card (App.tsx:9093-9124 `threadCloud`): each answers what went
/// wrong, or None once it is done. Each may take a while, so the card asks off the window's thread and the answer
/// lands at a later frame; `wake` says one has.
pub(crate) trait Host: Send + Sync {
    /// `onPatch`: the change as a unified diff, or None when the cloud computer did not answer.
    fn patch(&self, mission_id: &str) -> Option<String>;
    /// `onApply`.
    fn apply(&self, mission_id: &str) -> Option<String>;
    /// `onDiscard`.
    fn discard(&self, mission_id: &str) -> Option<String>;
    /// `onPullRequest`; asked only of a host that `opens_pull_requests`.
    fn pull_request(&self, mission_id: &str, message: &str) -> Option<String>;
    /// Whether this host has `onPullRequest` (:243).
    fn opens_pull_requests(&self) -> bool;
    /// An answer has landed: the window should draw.
    fn wake(&self) {}
}

/// The card's host where the window has a cloud computer: each of the card's asks is one request to its owner
/// (cloud_service.rs `Request::Patch`, `Apply`, `Discard`, `PullRequest`), read on the card's own worker, never on the
/// window's thread. An answer that is not the one asked for is said, as a refusal, and never asked again.
pub(crate) struct Owner {
    pub(crate) port: Arc<dyn crate::cloud_window::Port>,
    pub(crate) waker: Option<rune::Waker>,
}

impl Owner {
    fn answer(&self, request: locust_core::cloud_service::Request) -> Result<locust_core::cloud_service::Reply, String> {
        let answer = self.port.ask(request)?;
        let (tell, heard) = std::sync::mpsc::channel();
        answer.on_answer(Arc::new(move || { let _ = tell.send(()); }));
        loop {
            if let Some(answer) = answer.poll() {
                return answer.map_err(locust_core::cloud_turns::CloudComputerError::words);
            }
            heard.recv().map_err(|_| DID_NOT_ANSWER.to_owned())?;
        }
    }
}

impl Host for Owner {
    fn patch(&self, mission_id: &str) -> Option<String> {
        match self.answer(locust_core::cloud_service::Request::Patch(mission_id.to_owned())) {
            Ok(locust_core::cloud_service::Reply::Patch(patch)) => patch,
            _ => None,
        }
    }
    fn apply(&self, mission_id: &str) -> Option<String> {
        acted(self.answer(locust_core::cloud_service::Request::Apply(mission_id.to_owned())))
    }
    fn discard(&self, mission_id: &str) -> Option<String> {
        acted(self.answer(locust_core::cloud_service::Request::Discard(mission_id.to_owned())))
    }
    fn pull_request(&self, mission_id: &str, message: &str) -> Option<String> {
        use locust_core::cloud_turns::CloudPullRequestAction;
        let request = locust_core::cloud_service::Request::PullRequest { mission_id: mission_id.to_owned(), message: message.to_owned() };
        match self.answer(request) {
            Ok(locust_core::cloud_service::Reply::PullRequest(CloudPullRequestAction::Ok { .. })) => None,
            Ok(locust_core::cloud_service::Reply::PullRequest(CloudPullRequestAction::Err { message })) => Some(message),
            Ok(_) => Some(DID_NOT_ANSWER.to_owned()),
            Err(message) => Some(message),
        }
    }
    fn opens_pull_requests(&self) -> bool {
        true
    }
    fn wake(&self) {
        if let Some(waker) = &self.waker {
            waker();
        }
    }
}

/// Apply's and Discard's answer (App.tsx:9093-9108 at 3f8b2e0b2 `cloudTurnAct`): done, or what went wrong.
fn acted(answer: Result<locust_core::cloud_service::Reply, String>) -> Option<String> {
    use locust_core::cloud_turns::CloudTurnAction;
    match answer {
        Ok(locust_core::cloud_service::Reply::TurnAction(CloudTurnAction::Ok { .. })) => None,
        Ok(locust_core::cloud_service::Reply::TurnAction(CloudTurnAction::Err { message })) => Some(message),
        Ok(_) => Some(DID_NOT_ANSWER.to_owned()),
        Err(message) => Some(message),
    }
}

/// Which press is under way (:55 `busy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Busy {
    Apply,
    Discard,
    PullRequest,
}

/// The change as read for Show (:54 `shown`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) loading: bool,
    pub(crate) patch: Option<String>,
}

/// One card's state between frames (:54-62).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Card {
    pub(crate) shown: Option<Shown>,
    pub(crate) busy: Option<Busy>,
    pub(crate) problem: Option<String>,
    pub(crate) confirming: bool,
    /// The message is being written (`composing !== undefined`); its words are in the lent `TextEdit`.
    pub(crate) composing: bool,
    /// The person's message, kept when a send is refused (:61).
    pub(crate) kept: Option<String>,
    /// Why Open on GitHub opened nothing (:62).
    pub(crate) refusal: Option<String>,
}

/// The card a press was drawn on: busy, asking, writing. A press made on one never runs on another.
type Form = (Option<Busy>, bool, bool);

impl Card {
    fn form(&self) -> Form {
        (self.busy, self.confirming, self.composing)
    }
}

enum Landed {
    Patch(Option<String>),
    Acted(Option<String>),
    Sent { words: String, said: Option<String> },
}

type Inbox = Arc<Mutex<Vec<(String, Landed)>>>;

#[derive(Default)]
struct Cards {
    by_mission: HashMap<String, Card>,
    inbox: Inbox,
}

thread_local! {
    static CARDS: RefCell<Cards> = RefCell::new(Cards::default());
}

/// A card's state as its next frame will draw it.
#[cfg(test)]
pub(crate) fn card_of(mission_id: &str) -> Card {
    land();
    CARDS.with(|c| c.borrow().by_mission.get(mission_id).cloned().unwrap_or_default())
}

/// Whether an answer has come back that no frame has drawn yet: the cloud computer's poll (cloud_window.rs) asks
/// this and redraws.
pub(crate) fn answers_waiting() -> bool {
    CARDS.with(|c| !c.borrow().inbox.lock().unwrap_or_else(|e| e.into_inner()).is_empty())
}

fn with_card<R>(mission_id: &str, f: impl FnOnce(&mut Card) -> R) -> R {
    CARDS.with(|c| f(c.borrow_mut().by_mission.entry(mission_id.to_owned()).or_default()))
}

/// The answers that came back since the last frame, in the order they came: each promise's `then` and `finally`.
fn land() {
    let landed: Vec<(String, Landed)> = CARDS.with(|c| std::mem::take(&mut *c.borrow().inbox.lock().unwrap_or_else(|e| e.into_inner())));
    for (mission_id, answer) in landed {
        with_card(&mission_id, |card| match answer {
            // :125: the change as read, whatever was pressed since (Electron's `then` does not ask either).
            Landed::Patch(patch) => card.shown = Some(Shown { loading: false, patch }),
            // :131-137.
            Landed::Acted(said) => {
                if said.is_some() {
                    card.problem = said;
                }
                card.busy = None;
                card.confirming = false;
            }
            // :145-153: done, the card becomes the line that names the pull request; refused, it goes back to its
            // buttons with the reason, and the words wait for the next press.
            Landed::Sent { words, said } => {
                card.composing = false;
                card.kept = said.as_ref().map(|_| words);
                if said.is_some() {
                    card.problem = said;
                }
                card.busy = None;
            }
        });
    }
}

/// Asks the host off the window's thread and lands its answer; with no host, lands at once what Electron answers
/// with no desktop bridge.
fn ask(host: Option<&Arc<dyn Host>>, mission_id: &str, asked: impl FnOnce(&dyn Host) -> Landed + Send + 'static, unready: Landed) {
    let inbox = CARDS.with(|c| c.borrow().inbox.clone());
    let Some(host) = host.cloned() else {
        inbox.lock().unwrap_or_else(|e| e.into_inner()).push((mission_id.to_owned(), unready));
        return;
    };
    let mission_id = mission_id.to_owned();
    std::thread::spawn(move || {
        let answer = asked(host.as_ref());
        inbox.lock().unwrap_or_else(|e| e.into_inner()).push((mission_id, answer));
        host.wake();
    });
}

/// Where the window keeps the pull request's message for a turn, lent to the box.
pub(crate) type Message<S> = Rc<dyn for<'a> Fn(&'a mut S, &str) -> &'a mut TextEdit>;

/// What a card needs from the thread it is drawn in (Thread.tsx `cloudCardFor` at 3f8b2e0b2).
pub(crate) struct Around<'h, S> {
    /// The cloud computer's answers, where this window has one.
    pub(crate) host: Option<Arc<dyn Host>>,
    /// The pull request's message: where the state keeps it, and what it holds now for this turn.
    pub(crate) message: Option<(Message<S>, TextEdit)>,
    /// What the person asked for the turns this change holds, oldest first (`cloudAsksFor`).
    pub(crate) asks: Vec<String>,
    /// The teammate whose change it is, named in the draft.
    pub(crate) teammate: Option<String>,
    /// Open on GitHub, as the host opens an address: why not, or Ok.
    pub(crate) open_link: Rc<dyn Fn(&mut S, &str) -> Result<(), String>>,
    /// The window's clock, for "Brought into this folder 3 minutes ago".
    pub(crate) now_ms: i64,
    /// The change as DiffView draws a file of it.
    pub(crate) diff: &'h dyn Fn(&locust_core::changes::File) -> El,
}

/// `.lc-cloudchange__counts`, `__files` and `.lc-review__path`: `--lc-text-mono-caption`, 11.5 mono.
const CAPTION: rune::TextStyle = type_::SIDEBAR_MONO_CAPTION.lh(11.5 * type_::LEADING);
/// `--lc-text-description`, 13: the ask, the note, the problem and the home line's words.
const DESCRIPTION: rune::TextStyle = type_::BODY;
/// `.lc-commit__label` (shell.css:23563-23566), as Commit's own.
const MESSAGE_LABEL: rune::TextStyle = type_::SIDEBAR_CAPTION.lh(11.5 * type_::LEADING);
/// `.lc-commit__message` (shell.css:23586-23602): mono caption at a line height of 1.5.
const MESSAGE_FACE: rune::TextStyle = type_::SIDEBAR_MONO_CAPTION.lh(11.5 * 1.5);

/// `LineCounts` (LineCounts.tsx:14-21) in a flex row, where the space between collapses into the row's gap: no side
/// that is zero, the added in `.lc-diff__addmark`, the removed in `.lc-diff__delmark`.
fn count_els(l: &Look, added: u64, removed: u64) -> Vec<El> {
    let mut els = Vec::new();
    if added > 0 {
        els.push(text(format!("+{added}")).font(CAPTION).color(l.c("diff-add-mark")));
    }
    if removed > 0 {
        els.push(text(format!("−{removed}")).font(CAPTION).color(l.c("diff-del-mark")));
    }
    els
}

/// `.lc-button` with an icon before its words (`<Icon size={13} />`), drawn as `controls::button` draws one.
fn icon_button(l: &Look, icon: &'static rune::Icon, label: &str, disabled: bool) -> El {
    crate::cloud_window::cloud_icon_button(l, icon, label, disabled)
}

/// The card for one ended cloud turn, or None where Electron draws nothing (`carried`, :73).
pub(crate) fn card<S: 'static>(turn: &PublicCloudTurn, around: &Around<'_, S>, p: &Palette) -> Option<El> {
    land();
    let l = Look::of(p);
    let key = format!("cloud-turn-{}", turn.mission_id);
    let note = |words: &str| super::thread_note(words, p).key(format!("{key}-note"));
    let files = turn.files.clone().unwrap_or_default();
    match turn.state {
        CloudTurnState::Carried => return None,
        // :75: the thread draws it only once the turn has ended; what it changed there is being read.
        CloudTurnState::Working => return Some(note(READING_WHAT_IT_CHANGED).role("status")),
        CloudTurnState::None => return Some(note(NOTHING_CHANGED)),
        CloudTurnState::Discarded => return Some(note(PUT_BACK)),
        CloudTurnState::Failed => {
            return Some(note(format!("{COULD_NOT_BE_READ} {}", turn.problem.as_deref().unwrap_or("")).trim()));
        }
        CloudTurnState::Home | CloudTurnState::Pr => return Some(went(turn, &files, around, &l, &key)),
        CloudTurnState::There => {}
    }

    let mission = turn.mission_id.clone();
    let card = CARDS.with(|c| c.borrow().by_mission.get(&mission).cloned().unwrap_or_default());
    let drawn = card.form();
    let open = turn.open_pull_request.as_ref();
    let lends = around.host.as_ref().is_some_and(|h| h.opens_pull_requests()).then_some(around.message.as_ref()).flatten();
    let writing = card.composing && lends.is_some();
    let busy = card.busy.is_some();
    let sp = |name: &str| l.t.px(name);

    // :162-176, the head: the cloud, the title, and its counts, "not here yet".
    let added: u64 = files.iter().map(|f| f.added).sum();
    let removed: u64 = files.iter().map(|f| f.removed).sum();
    let mut said = format!("{} {} · ", files.len(), if files.len() == 1 { "file" } else { "files" });
    let mut spans = Vec::new();
    // :167-173: counts that are both zero draw nothing, and their dot goes with them. Inline, the space between the
    // two counts is a space.
    if added + removed > 0 {
        if added > 0 {
            let at = said.len();
            said.push_str(&format!("+{added}"));
            spans.push(rune::Span::new(at, said.len()).color(l.c("diff-add-mark")));
        }
        if added > 0 && removed > 0 {
            said.push(' ');
        }
        if removed > 0 {
            let at = said.len();
            said.push_str(&format!("−{removed}"));
            spans.push(rune::Span::new(at, said.len()).color(l.c("diff-del-mark")));
        }
        said.push_str(" · ");
    }
    said.push_str(NOT_HERE_YET);
    let head = row()
        .w_full()
        .flex_wrap()
        .gaps(sp("space-2"), sp("space-4"))
        .center_y()
        .key(format!("{key}-head"))
        .child(controls::glyph(&l, &crate::look::icons::CLOUD, 15.0, Some(l.c("text-secondary"))))
        .child(
            text(TITLE)
                .key(format!("{key}-title"))
                .font(rune::TextStyle { weight: 600.0, ..type_::BODY_INHERITED })
                .color(l.c("text-name"))
                .role("heading")
                .grow(1.0),
        )
        .child(rune::rich(said, spans).key(format!("{key}-counts")).font(CAPTION).color(l.c("text-muted")));

    // :177-189, the files: six, then how many more.
    let mut listed = col().w_full().gap(sp("space-2")).key(format!("{key}-files"));
    for file in files.iter().take(FILES_LISTED) {
        let mut line = row()
            .w_full()
            .gap(sp("space-4"))
            .min_w(0.0)
            .key(format!("{key}-file/{}", file.path))
            .child(text(file.path.clone()).font(CAPTION).color(l.c("text-secondary")).min_w(0.0).shrink().truncate());
        if file.binary {
            line = line.child(text("binary").font(CAPTION).color(l.c("text-muted")));
        } else {
            line = line.children(count_els(&l, file.added, file.removed));
        }
        listed = listed.child(line);
    }
    if files.len() > FILES_LISTED {
        listed = listed.child(
            text(format!("and {} more", files.len() - FILES_LISTED)).key(format!("{key}-more")).font(CAPTION).color(l.c("text-muted")),
        );
    }

    // `.lc-cloudchange` (shell.css:22647-22655).
    let mut body = col()
        .w_full()
        .gap(sp("space-4"))
        .px(sp("space-6"))
        .py(sp("space-5"))
        .radius(l.t.px("radius-card"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c("border-card"))
        .border_layout()
        .role("region")
        .label(REGION)
        .key(key.clone())
        .child(head)
        .child(listed);
    // :190.
    if let Some(problem) = &card.problem {
        body = body.child(text(problem.clone()).key(format!("{key}-problem")).font(DESCRIPTION).color(l.c("amber-text")).role("alert").wrap());
    }

    if let (true, Some((lens, typed))) = (writing, lends) {
        body = body.child(composer(&mission, open, &card, lens, typed, around.host.clone(), &l, &key, drawn));
    } else if card.confirming {
        // :221-228, Discard asks first.
        let (m, h) = (mission.clone(), around.host.clone());
        let discard = controls::button(&l, if card.busy == Some(Busy::Discard) { "Discarding…" } else { "Discard" }, Tone::Danger, busy)
            .key(format!("{key}-discard"))
            .on_press(move |_: &mut S| act(&m, h.as_ref(), Busy::Discard, drawn));
        let m = mission.clone();
        let keep = controls::button(&l, "Keep it", Tone::Neutral, busy).key(format!("{key}-keep")).on_press(move |_: &mut S| {
            with_card(&m, |c| {
                if c.form() == drawn && c.busy.is_none() {
                    c.confirming = false;
                }
            })
        });
        // `.lc-cloudchange__actions` (:22724-22729) and `__ask` (:22730-22734), the ask a whole row of its own.
        body = body.child(
            row()
                .w_full()
                .flex_wrap()
                .gap(sp("space-3"))
                .center_y()
                .role("group")
                .label("Discard the change")
                .key(format!("{key}-asking"))
                .child(text(ASK).key(format!("{key}-ask")).font(DESCRIPTION).color(l.c("text-secondary")).w_full().wrap())
                .child(discard)
                .child(keep),
        );
    } else {
        // :229-257, the buttons.
        let showing = card.shown.is_some();
        let (m, h) = (mission.clone(), around.host.clone());
        // :231: Show is never disabled.
        let show_button = icon_button(&l, &crate::look::icons::DIFF, if showing { HIDE_THE_CHANGE } else { SHOW_THE_CHANGE }, false)
            .expanded(showing)
            .key(format!("{key}-show"))
            .on_press(move |_: &mut S| show(&m, h.as_ref(), showing));
        let (m, h) = (mission.clone(), around.host.clone());
        let apply = controls::primary_button(&l, if card.busy == Some(Busy::Apply) { "Applying…" } else { "Apply to this folder" }, busy)
            .help(APPLY_TITLE)
            .key(format!("{key}-apply"))
            .on_press(move |_: &mut S| act(&m, h.as_ref(), Busy::Apply, drawn));
        let mut actions = row().w_full().flex_wrap().gap(sp("space-3")).center_y().key(format!("{key}-actions")).child(show_button).child(apply);
        if let Some((lens, _)) = lends {
            let draft = locust_core::folder_commit::commit_draft(&around.asks, around.teammate.as_deref());
            let (m, lens) = (mission.clone(), lens.clone());
            actions = actions.child(
                icon_button(&l, &crate::pull_request_chip::GITHUB_MARK, &pull_request_words(open), busy)
                    .key(format!("{key}-pull-request"))
                    .on_press(move |s: &mut S| {
                        let words = with_card(&m, |c| {
                            if c.form() != drawn || c.busy.is_some() {
                                return None;
                            }
                            // :249-250: the reason goes, and the box opens on the kept words or a fresh draft.
                            c.problem = None;
                            c.composing = true;
                            Some(c.kept.clone().unwrap_or_else(|| draft.clone()))
                        });
                        if let Some(words) = words {
                            // :68-71: the box takes the keys as it opens.
                            let edit = lens(s, &m);
                            *edit = TextEdit::new(words);
                            edit.focused = true;
                        }
                    }),
            );
        }
        let m = mission.clone();
        actions = actions.child(controls::button(&l, "Discard…", Tone::Neutral, busy).key(format!("{key}-discard-ask")).on_press(
            move |_: &mut S| {
                with_card(&m, |c| {
                    if c.form() == drawn && c.busy.is_none() {
                        c.confirming = true;
                    }
                })
            },
        ));
        body = body.child(actions);
    }

    // :259-265, the foot (`.lc-cloudchange__note`, shell.css:22735-22740).
    let foot = if writing { open.map_or_else(|| NOTE_NEW_PULL_REQUEST.to_owned(), |pr| note_add_to(pr.number)) } else { NOTE_BUTTONS.to_owned() };
    body = body.child(text(foot).key(format!("{key}-foot")).font(DESCRIPTION).color(l.c("text-muted")).w_full().wrap());

    // :266-284, the change as read, in `.lc-review__files` (shell.css:21059-21063).
    if let Some(shown) = &card.shown {
        let mut read = col().w_full().gap(sp("space-4")).key(format!("{key}-change"));
        if shown.loading {
            read = read.child(text(READING_THE_CHANGE).key(format!("{key}-reading")).font(DESCRIPTION).color(l.c("text-muted")));
        }
        if !shown.loading && shown.patch.is_none() {
            read = read.child(text(DID_NOT_ANSWER).key(format!("{key}-silent")).font(DESCRIPTION).color(l.c("text-muted")).wrap());
        }
        for file in shown.patch.as_deref().map(locust_core::changes::parse).unwrap_or_default() {
            let (a, r) = file.counts();
            // `.lc-review__path` (shell.css:21065-21085).
            let mut path = row()
                .w_full()
                .gap(sp("space-2"))
                .mb(sp("space-2"))
                .child(text(file.path.clone()).font(CAPTION).color(l.c("text-primary")).min_w(0.0).shrink().truncate());
            if file.status != "MODIFIED" {
                path = path.child(text(file.status.to_lowercase()).font(CAPTION).color(l.c("text-muted")));
            }
            path = path.children(count_els(&l, a as u64, r as u64));
            read = read.child(
                col().w_full().role("region").label(file.path.clone()).key(format!("{key}-change/{}", file.path)).child(path).child((around.diff)(&file)),
            );
        }
        body = body.child(read);
    }
    Some(body)
}

/// :191-220, the message and its two buttons while the pull request is written.
#[allow(clippy::too_many_arguments)]
fn composer<S: 'static>(
    mission: &str,
    open: Option<&CloudPullRequest>,
    card: &Card,
    lens: &Message<S>,
    typed: &TextEdit,
    host: Option<Arc<dyn Host>>,
    l: &Look,
    key: &str,
    drawn: Form,
) -> El {
    let sp = |name: &str| l.t.px(name);
    let busy = card.busy.is_some();
    let (edit_lens, m) = (lens.clone(), mission.to_owned());
    let (escape_lens, em) = (lens.clone(), mission.to_owned());
    // `.lc-commit__message` (shell.css:23586-23602, focus :23609-23613), as Commit's box draws it.
    let message_box = rune::text_input(typed, MESSAGE_FACE)
        .key(format!("{key}-message"))
        .label("Message")
        .disabled(busy)
        .spellcheck(true)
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
        .on_edit(move |s: &mut S| edit_lens(s, &m))
        // :208-210: Escape puts the box away unless a send is under way; Return writes a new line and sends nothing.
        .on_input_key(move |s: &mut S, event: &rune::KeyEvent, _: &mut rune::Tx| {
            if event.key != rune::Key::Escape {
                return false;
            }
            let closed = with_card(&em, |c| {
                let close = c.busy.is_none() && c.composing;
                if close {
                    c.composing = false;
                }
                close
            });
            if closed {
                escape_lens(s, &em).focused = false;
            }
            closed
        });
    let label = match (card.busy == Some(Busy::PullRequest), open) {
        (true, None) => "Opening…".to_owned(),
        (true, Some(_)) => "Adding…".to_owned(),
        (false, None) => "Open the pull request".to_owned(),
        (false, Some(pr)) => format!("Add to pull request #{}", pr.number),
    };
    let (m, send_lens) = (mission.to_owned(), lens.clone());
    // :213: never with no words, and never while one is under way.
    let send_button = controls::primary_button(l, &label, busy || typed.text.trim().is_empty()).key(format!("{key}-send")).on_press(
        move |s: &mut S| {
            let words = send_lens(s, &m).text.clone();
            send(&m, host.as_ref(), &words, drawn);
        },
    );
    let m = mission.to_owned();
    let cancel_lens = lens.clone();
    let cancel = controls::button(l, "Cancel", Tone::Neutral, busy).key(format!("{key}-cancel")).on_press(move |s: &mut S| {
        let closed = with_card(&m, |c| {
            let close = c.form() == drawn && c.busy.is_none();
            if close {
                c.composing = false;
            }
            close
        });
        // The box goes, and its focus with it (the textarea unmounts).
        if closed {
            cancel_lens(s, &m).focused = false;
        }
    });
    // `.lc-cloudchange__pr` (shell.css:22673-22677).
    col()
        .w_full()
        .gap(sp("space-3"))
        .role("group")
        .label(pull_request_words(open))
        .key(format!("{key}-writing"))
        .child(text("Message").key(format!("{key}-message-label")).font(MESSAGE_LABEL).color(l.c("text-muted")))
        .child(message_box)
        .child(row().w_full().flex_wrap().gap(sp("space-3")).center_y().child(send_button).child(cancel))
}

/// :119-126, Show the change and Hide the change, as the press was drawn: shown, it hides; hidden, it reads the
/// change, once however often it is pressed before the next frame.
fn show(mission_id: &str, host: Option<&Arc<dyn Host>>, drawn_showing: bool) {
    let read = with_card(mission_id, |c| {
        if drawn_showing {
            c.shown = None;
            return false;
        }
        if c.shown.is_some() {
            return false;
        }
        c.shown = Some(Shown { loading: true, patch: None });
        true
    });
    if read {
        let m = mission_id.to_owned();
        // App.tsx:9119 at 3f8b2e0b2: with no bridge the patch is undefined, and the card says the cloud computer did
        // not answer.
        ask(host, mission_id, move |h| Landed::Patch(h.patch(&m)), Landed::Patch(None));
    }
}

/// :127-138, Apply and Discard: from the card the press was drawn on and never while one is under way; Discard only
/// from its ask (:224), Apply only from the buttons (:239).
fn act(mission_id: &str, host: Option<&Arc<dyn Host>>, which: Busy, drawn: Form) {
    let go = with_card(mission_id, |c| {
        if c.form() != drawn || c.busy.is_some() || (which == Busy::Discard) != c.confirming || c.composing {
            return false;
        }
        c.busy = Some(which);
        c.problem = None;
        true
    });
    if go {
        let m = mission_id.to_owned();
        ask(
            host,
            mission_id,
            move |h| Landed::Acted(if which == Busy::Apply { h.apply(&m) } else { h.discard(&m) }),
            Landed::Acted(Some(NOT_READY.to_owned())),
        );
    }
}

/// :139-154, the pull request's send: the words in the box when it is pressed, never empty, once.
fn send(mission_id: &str, host: Option<&Arc<dyn Host>>, words: &str, drawn: Form) {
    let Some(host) = host.filter(|h| h.opens_pull_requests()) else { return };
    if words.trim().is_empty() {
        return;
    }
    let go = with_card(mission_id, |c| {
        if c.form() != drawn || c.busy.is_some() || !c.composing {
            return false;
        }
        c.busy = Some(Busy::PullRequest);
        c.problem = None;
        true
    });
    if go {
        let (m, w) = (mission_id.to_owned(), words.to_owned());
        let kept = words.to_owned();
        ask(
            Some(host),
            mission_id,
            move |h| {
                let said = h.pull_request(&m, &w);
                Landed::Sent { words: w, said }
            },
            Landed::Sent { words: kept, said: Some(NOT_READY.to_owned()) },
        );
    }
}

/// :81-117, a change that went somewhere: home, and when, or to a pull request, with a way to open it.
fn went<S: 'static>(turn: &PublicCloudTurn, files: &[CloudChangeFile], around: &Around<'_, S>, l: &Look, key: &str) -> El {
    let sp = |name: &str| l.t.px(name);
    // `.lc-cloudchange.is-home` (shell.css:22656-22665): the card's edge, no fill, one row that wraps.
    let mut line = row()
        .w_full()
        .flex_wrap()
        .gaps(sp("space-3"), sp("space-4"))
        .center_y()
        .px(sp("space-5"))
        .py(sp("space-3"))
        .radius(l.t.px("radius-card"))
        .border(1.0, l.c("border-card"))
        .border_layout()
        .role("status")
        .key(key.to_owned());
    let counts = |line: El| {
        if files.is_empty() {
            line
        } else {
            line.child(text(change_words(files)).key(format!("{key}-counts")).font(CAPTION).color(l.c("text-muted")))
        }
    };
    if turn.state == CloudTurnState::Home {
        let now = chrono::DateTime::from_timestamp_millis(around.now_ms).unwrap_or_default();
        let when = turn.applied_at.as_deref().and_then(|at| locust_core::home_team_state::ago_label(at, now));
        let said = when.map_or_else(|| BROUGHT_HOME.to_owned(), |when| format!("{BROUGHT_HOME} {when}"));
        // :84 and shell.css:22666-22668, the check in green.
        line = line
            .child(controls::glyph(l, &crate::look::icons::CHECK, 13.0, Some(l.c("green"))))
            .child(text(said).key(format!("{key}-words")).font(DESCRIPTION).color(l.c("text-secondary")));
        return counts(line);
    }
    let request = turn.pull_request.as_ref();
    let said = request.map_or_else(|| SENT_TO_A_PULL_REQUEST.to_owned(), |pr| format!("Sent to pull request #{}", pr.number));
    // :94 and shell.css:22670-22672, GitHub's mark in the line's own grey.
    line = line
        .child(controls::glyph(l, &crate::pull_request_chip::GITHUB_MARK, 13.0, Some(l.c("text-secondary"))))
        .child(text(said).key(format!("{key}-words")).font(DESCRIPTION).color(l.c("text-secondary")));
    if let Some(into) = request.and_then(|pr| pr.into.as_deref()) {
        line = line.child(text(format!("into {into}")).key(format!("{key}-into")).font(CAPTION).color(l.c("text-muted")));
    }
    line = counts(line);
    if let Some(pr) = request {
        // :98-111: a button that asks the host, which may refuse an address and says why; never an anchor.
        // `.lc-commit__link` (shell.css:23634-23641): lime words, underlined.
        let ink = l.c("lime-text");
        let (m, url, opener) = (turn.mission_id.clone(), pr.url.clone(), around.open_link.clone());
        line = line.child(
            rune::rich(OPEN_ON_GITHUB, vec![rune::Span { underline: Some(ink), ..rune::Span::new(0, OPEN_ON_GITHUB.len()) }])
                .key(format!("{key}-open"))
                .font(DESCRIPTION)
                .color(ink)
                .focusable(true)
                .focus_ring(2.0, 2.0, l.c("focus-ring"))
                .role("button")
                .label(OPEN_ON_GITHUB)
                .on_press(move |s: &mut S| {
                    let refusal = opener(s, &url).err();
                    with_card(&m, |c| c.refusal = refusal);
                }),
        );
    }
    if let Some(refusal) = CARDS.with(|c| c.borrow().by_mission.get(&turn.mission_id).and_then(|c| c.refusal.clone())) {
        // `.lc-cloudchange__problem` (shell.css:22741-22745).
        line = line.child(text(refusal).key(format!("{key}-refusal")).font(DESCRIPTION).color(l.c("amber-text")).wrap());
    }
    line
}

/// Every cloud turn the sidecar records, by mission (cloud-turns.json), each as `CloudTurns::turns` makes it public;
/// read within `recorded_places`' bounds and checks, a later file's record over an earlier's.
pub(crate) fn recorded_turns(files: &[std::path::PathBuf]) -> BTreeMap<String, PublicCloudTurn> {
    let mut found = BTreeMap::new();
    for file in files {
        found.extend(recorded_turns_in(file));
    }
    found
}

fn recorded_turns_in(file: &std::path::Path) -> BTreeMap<String, PublicCloudTurn> {
    use serde_json::Value;
    use std::io::Read;
    const LIMIT: u64 = 4 * 1024 * 1024;
    let Some(held) = std::fs::metadata(file).ok().filter(|m| m.is_file() && m.len() <= LIMIT).and_then(|_| std::fs::File::open(file).ok())
    else {
        return BTreeMap::new();
    };
    let mut data = Vec::new();
    if held.take(LIMIT + 1).read_to_end(&mut data).is_err() || data.len() as u64 > LIMIT {
        return BTreeMap::new();
    }
    let Ok(store) = serde_json::from_slice::<Value>(&data) else { return BTreeMap::new() };
    let (Some(tasks), Some(turns)) = (store["tasks"].as_object(), store["turns"].as_object()) else { return BTreeMap::new() };
    let request = |p: &Value| -> Option<CloudPullRequest> {
        Some(CloudPullRequest {
            number: p["number"].as_u64()?,
            url: p["url"].as_str()?.to_owned(),
            into: p["into"].as_str().filter(|b| locust_core::cloud_turns::safe_branch_name(b)).map(str::to_owned),
        })
    };
    turns
        .iter()
        .filter_map(|(id, held)| {
            if !locust_core::ledger::safe_id(id) || held["missionId"].as_str().is_some_and(|inner| inner != id) {
                return None;
            }
            let task_id = held["taskId"].as_str()?;
            locust_core::cloud_turns::cloud_task_dir(task_id).ok()?;
            let task = tasks.get(task_id)?;
            let codespace = task["codespace"].as_str().filter(|c| !c.is_empty())?;
            let repo = task["repo"].as_str()?;
            let (_, name) = repo.split_once('/')?;
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) {
                return None;
            }
            let state = match held["state"].as_str() {
                Some("working") => CloudTurnState::Working,
                Some("there") => CloudTurnState::There,
                Some("home") => CloudTurnState::Home,
                Some("pr") => CloudTurnState::Pr,
                Some("none") => CloudTurnState::None,
                Some("carried") => CloudTurnState::Carried,
                Some("discarded") => CloudTurnState::Discarded,
                _ => CloudTurnState::Failed,
            };
            let files = held["files"].as_array().map(|all| {
                all.iter()
                    .filter_map(|f| {
                        Some(CloudChangeFile {
                            path: f["path"].as_str()?.to_owned(),
                            added: f["added"].as_u64()?,
                            removed: f["removed"].as_u64()?,
                            binary: f["binary"].as_bool().unwrap_or(false),
                        })
                    })
                    .collect()
            });
            let pull_request = request(&held["pullRequest"]);
            // `public_turn`: the conversation's own pull request is offered only while its change waits there.
            let open_pull_request =
                (state == CloudTurnState::There).then(|| request(&task["pullRequest"])).flatten().map(|pr| CloudPullRequest { into: None, ..pr });
            Some((
                id.clone(),
                PublicCloudTurn {
                    mission_id: id.clone(),
                    codespace: codespace.to_owned(),
                    repo: repo.to_owned(),
                    branch: task["branch"].as_str().filter(|b| locust_core::cloud_turns::safe_branch_name(b)).map(str::to_owned),
                    task_id: task_id.to_owned(),
                    state,
                    files,
                    applied_at: held["appliedAt"].as_str().map(str::to_owned),
                    // As `recorded_places` says it: no secret, and no more than 400 characters of it.
                    problem: held["problem"]
                        .as_str()
                        .filter(|p| !p.trim().is_empty())
                        .map(|p| locust_core::secrets::redact_secrets(p).chars().take(400).collect()),
                    pull_request,
                    open_pull_request,
                    outcome: match held["outcome"].as_str() {
                        Some("home") => Some(CloudTurnOutcome::Home),
                        Some("pr") => Some(CloudTurnOutcome::Pr),
                        Some("discarded") => Some(CloudTurnOutcome::Discarded),
                        _ => None,
                    },
                },
            ))
        })
        .collect()
}

/// `cloudAsksFor` (Thread.tsx at 3f8b2e0b2): the turn's own words and those of the earlier turns carried into its
/// change, oldest first, the last five, each without its attachments.
pub(crate) fn asks_for(metas: &[ledger::Metadata], turn: &PublicCloudTurn, turns: &BTreeMap<String, PublicCloudTurn>) -> Vec<String> {
    let Some(up_to) = metas.iter().position(|m| m.mission_id == turn.mission_id) else { return Vec::new() };
    let asks: Vec<String> = metas[..=up_to]
        .iter()
        .filter(|m| {
            m.mission_id == turn.mission_id
                || turns.get(&m.mission_id).is_some_and(|t| t.task_id == turn.task_id && t.state == CloudTurnState::Carried && t.outcome.is_none())
        })
        .map(|m| locust_core::attachments::split_attachments(&m.prompt).0)
        .collect();
    asks[asks.len().saturating_sub(5)..].to_vec()
}

fn stored_turns(s: &State) -> Option<Rc<BTreeMap<String, PublicCloudTurn>>> {
    // Asked for every turn drawn; the files are looked at once a build.
    s.view_memo.cloud_turns(|| read_stored_turns(s))
}

fn read_stored_turns(s: &State) -> Option<Rc<BTreeMap<String, PublicCloudTurn>>> {
    let store = s.data.as_ref()?;
    // The native record over the Electron sidecar it imported, as `cloud_places` reads them.
    let mut files = vec![store.electron().join("cloud-turns.json")];
    if store.root() != store.electron() {
        files.push(store.root().join("cloud-turns.json"));
    }
    let revision = s.cloud_computer.switch.then(|| crate::drawn_engine_presentation(s).and_then(|reads| reads.cloud_revision)).flatten();
    Some(recorded(&files, revision))
}

/// False: a cloud turn whose files are elsewhere. True: a cloud turn whose files are here.
/// None: no cloud attribution recorded for this mission.
pub(super) fn files_here(s: &State, mission: &str) -> Option<bool> {
    let turns = stored_turns(s)?;
    let turn = turns.get(mission)?;
    Some(locust_core::cloud_turns::cloud_files_here(Some(turn)))
}

/// Thread.tsx:1244–1252: the receipt's own outcome decides where the
/// files are. If attribution was recorded but its sidecar is missing, the
/// caller must not assume that a similarly named local file is this one.
pub(super) fn files_elsewhere(s:&State,mission:&str)->Option<Option<&'static str>>{
    use locust_core::cloud_turns::{CloudTurnOutcome,CloudTurnState};
    let turns=stored_turns(s)?;
    let turn=turns.get(mission)?;
    if locust_core::cloud_turns::cloud_files_here(Some(turn)){return Some(None);}
    let said=match (turn.state,turn.outcome){
        (CloudTurnState::Pr,_)|(CloudTurnState::Carried,Some(CloudTurnOutcome::Pr))=>"In a pull request on GitHub, not in this folder",
        (CloudTurnState::Discarded,_)|(CloudTurnState::Carried,Some(CloudTurnOutcome::Discarded))=>"Put back on your cloud computer, not in this folder",
        _=>"On your cloud computer, not in this folder yet",
    };
    Some(Some(said))
}

/// The card for a turn in the window's thread, where that turn ran on the cloud computer.
pub(super) fn in_thread(s: &State, mission_id: &str, p: &Palette) -> Option<El> {
    let turns = stored_turns(s)?;
    let turn = turns.get(mission_id)?;
    let metas = s.ledger.as_ref().map(|pane| pane.snapshot.turn_metas.as_slice()).unwrap_or_default();
    let diff = |file: &locust_core::changes::File| {
        crate::diff_view::diff_view(s, crate::diff_view::Place::of("cloud-turn", file), file, false, None, (None, false), None, p)
    };
    // The cloud computer's owner answers the card while the window has one (cloud_window.rs); with none, the card
    // answers as Electron's does with no desktop bridge, and has no message to lend a pull request.
    let host = crate::cloud_window::card_port(s).map(|(port, waker)| Arc::new(Owner { port, waker }) as Arc<dyn Host>);
    let message: Option<(Message<State>, TextEdit)> = host.as_ref().map(|_| {
        let lend: Message<State> = Rc::new(|s: &mut State, mission: &str| {
            s.cloud_computer.pull_request_messages.entry(mission.to_owned()).or_default()
        });
        (lend, s.cloud_computer.pull_request_messages.get(mission_id).cloned().unwrap_or_default())
    });
    let around: Around<'_, State> = Around {
        host,
        message,
        asks: if turn.state == CloudTurnState::There { asks_for(metas, turn, &turns) } else { Vec::new() },
        teammate: selected_conversation(s).map(|(t, _)| t.name.clone()),
        // The window's opener says why it opened nothing (`openLink`'s answer, index.ts:6437-6459 at 3f8b2e0b2): a
        // web address only, and the browser's own failure. It answers at once, so it never throws (:107's catch).
        open_link: Rc::new(|s: &mut State, url: &str| {
            crate::published_cards::open_web_link(s, url);
            s.link_refusal.take().map_or(Ok(()), |(_, why)| Err(why))
        }),
        now_ms: super::wall_now_ms(),
        diff: &diff,
    };
    card(turn, &around, p)
}

/// The sidecar read again only when one of its files has changed, not every frame.
fn recorded(files: &[std::path::PathBuf], revision: Option<u64>) -> Rc<BTreeMap<String, PublicCloudTurn>> {
    type Seen = Vec<(std::path::PathBuf, Option<(std::time::SystemTime, u64)>)>;
    thread_local! {
        static READ: RefCell<Option<(Seen, Option<u64>, Rc<BTreeMap<String, PublicCloudTurn>>)>> = const { RefCell::new(None) };
    }
    let seen: Seen = files.iter().map(|f| (f.clone(), std::fs::metadata(f).ok().and_then(|m| Some((m.modified().ok()?, m.len()))))).collect();
    READ.with(|read| {
        let mut read = read.borrow_mut();
        if let Some((was, prior, turns)) = read.as_ref()
            && *was == seen && *prior == revision
        {
            return turns.clone();
        }
        let turns = Rc::new(recorded_turns(files));
        *read = Some((seen, revision, turns.clone()));
        turns
    })
}

#[cfg(test)]
#[path = "cloud_turn_port_tests.rs"]
mod cloud_turn_port_tests;

#[cfg(test)]
#[path = "cloud_turn_owner_tests.rs"]
mod cloud_turn_owner_tests;
