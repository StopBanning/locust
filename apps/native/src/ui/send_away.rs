//! A host send receipt belongs to the draft that dispatched it, not the pane that happens to be visible.

use super::*;

pub(super) struct Origin {
    pub(super) draft_key: String,
    pub(super) queue_key: Option<String>,
    pub(super) words: String,
    // A queue or a card may send a different message without owning the box's chips.
    pub(super) files: Option<Vec<String>>,
}

/// One press of Send. Electron gives each its own key (App.tsx:5771 `pending:N`) and its run remembers its own mode.
#[derive(Default)]
pub(super) struct Start {
    attempt: u64,
    mode: Option<String>,
}

pub(super) struct Detached {
    origin: Origin,
    start: Start,
    /// What was on screen for it, so its row can put it back.
    flight: Option<Flight>,
    window_send_id: Option<String>,
    stop_when_named: Option<String>,
    request: Latest<Result<Started, String>>,
    queued: Option<composer::QueuedRow>,
    originals: Vec<composer::QueuedRow>,
    scout: Option<(String, String, Option<String>)>,
    from_card: bool,
}

impl Detached {
    /// Its sidebar row while it has no id: the key and what was sent. The start on screen keeps the teammate's plain
    /// `pending:<teammate>`, so one left behind adds its attempt.
    pub(super) fn row(&self) -> Option<(String, &Flight)> {
        let flight = self.flight.as_ref().filter(|flight| flight.conversation_id.is_none())?;
        Some((format!("pending:{}:{}", flight.teammate_id, self.start.attempt), flight))
    }

    pub(super) fn attempt(&self) -> u64 { self.start.attempt }

    /// The mark its record carries, while the record and the starting row would be the same conversation twice.
    pub(super) fn awaiting_send_id(&self) -> Option<&str> {
        self.row()?;
        self.window_send_id.as_deref()
    }
}

/// Where the start on screen sits among the ones left behind. A running turn that is no start of ours goes first.
pub(super) fn attempt_on_screen(s: &State) -> u64 {
    if s.send_origin.is_some() { s.send_start.attempt } else { u64::MAX }
}

pub(super) fn pending_here(s: &State) -> bool {
    let key = conversation_draft_key(s);
    s.detached_sends.iter().any(|send| key.as_deref() == Some(send.origin.draft_key.as_str()))
}

/// Whether an unanswered send from here keeps the box from sending. A reply waits for the one before it.
/// A new conversation does not (Electron boxDrafts.ts:11–13, App.tsx:5771: every start has its own row),
/// unless queued messages still belong to the earlier start: both starts share one queue key.
pub(super) fn blocks_send(s: &State) -> bool {
    if !pending_here(s) { return false; }
    if composer_target(s).is_none_or(|target| target.conversation_id().is_some()) { return true; }
    let Some(key) = conversation_draft_key(s) else { return true };
    s.queue_io.writing()
        || s.queue_rows.iter().any(|row| row.key == key)
        || s.detached_sends.iter().any(|send| send.origin.draft_key == key && send.queued.is_some())
}

/// A send leaves the box. Messages queued from now on belong to it, not to an earlier start from the same place.
pub(super) fn begin(s: &mut State, origin: Origin) {
    for earlier in &mut s.detached_sends {
        if earlier.origin.draft_key == origin.draft_key { earlier.origin.queue_key = None; }
    }
    s.send_origin = Some(origin);
    s.send_starts += 1;
    s.send_start = Start { attempt: s.send_starts, mode: s.composer_mode.clone() };
}

/// Whether the messages queued under the box's key are the start's on screen. Every start from one place shares that
/// key, and only one of them may own what waits under it.
pub(super) fn owns_queue(s: &State) -> bool {
    s.send_origin.as_ref().is_none_or(|origin| origin.queue_key.is_some())
}

/// A start the person left, still with the host, owns what waits under `key`.
pub(super) fn holds_queue(s: &State, key: &str) -> bool {
    s.detached_sends.iter().any(|send| send.origin.queue_key.as_deref() == Some(key))
}

/// A message is about to be queued on the start on screen, so what waits under the shared key becomes that start's.
/// False while the key still holds, or is being written with, another start's message.
pub(super) fn claim_queue(s: &mut State) -> bool {
    if owns_queue(s) { return true; }
    let Some(key) = s.send_origin.as_ref().map(|origin| origin.draft_key.clone()) else { return true };
    if s.queue_io.blocked() || s.queue_rows.iter().any(|row| row.key == key) {
        s.composer_note = Some("Not queued: a message is still waiting for another new conversation here. Your words are in the box.".into());
        return false;
    }
    for other in &mut s.detached_sends {
        if other.origin.draft_key == key { other.origin.queue_key = None; }
    }
    if let Some(origin) = &mut s.send_origin { origin.queue_key = Some(key); }
    true
}

/// The box is on the row of a send still starting from `key`. Electron gives that row its own key (`pending:N`);
/// here it shares the new conversation's, so the attached send says which of the two is on screen.
fn on_a_starting_row(s: &State, key: &str) -> bool {
    s.send_origin.as_ref().is_some_and(|origin| origin.draft_key == key)
}

/// A new conversation that has no id yet is on screen.
pub(super) fn on_starting_row(s: &State) -> bool {
    pages::is(s, pages::Page::Conversation)
        && s.flight.as_ref().is_some_and(|flight| flight.conversation_id.is_none())
        && conversation_draft_key(s).is_some_and(|key| on_a_starting_row(s, &key))
}

/// boxDrafts.ts:109–140: back on the new conversation, an earlier refused start goes before what the box holds,
/// with its files and its reason, once.
pub(super) fn deliver_held(s: &mut State) -> bool {
    if !s.drafts.holds_any() { return false; }
    let Some(key) = conversation_draft_key(s) else { return false };
    if on_a_starting_row(s, &key) { return false; }
    let Some(held) = s.drafts.take_held(&key) else { return false };
    let text = composer::Drafts::restored_text(&held.words, &s.draft.text);
    s.draft.replace_text(text);
    composer::drafts::add_unique_files(&mut s.attached, held.files);
    if held.why.is_some() { s.draft_return_note = held.why; }
    true
}

pub(super) fn detach(s: &mut State) -> bool {
    let Some(origin) = s.send_origin.take() else { return false };
    // Latest may already have an answer (not pending) that has not yet been polled.
    // Move that slot intact instead of cancelling or superseding its request.
    let fresh = s.send_waker.clone().map(Latest::new).unwrap_or_default();
    s.detached_sends.push(Detached {
        origin,
        start: std::mem::take(&mut s.send_start),
        flight: s.flight.take(),
        window_send_id: s.window_send_id.take(),
        stop_when_named: s.stop_when_named.take(),
        request: std::mem::replace(&mut s.sending, fresh),
        queued: s.queue_in_flight.take(),
        originals: std::mem::take(&mut s.queue_originals),
        scout: s.scout.in_flight_comment_card.take(),
        from_card: s.decision_press.take().is_some(),
    });
    true
}

/// App.tsx:7614–7647 `openMission` for a run still starting ("listed under its pending key"): its sidebar row puts it
/// back on screen as it was left. False when `row` is no start's. The box stays the new conversation's however often
/// this happens (boxDrafts.ts:128 "a row opened again from the list replaces nothing"): the start keeps its origin.
pub(super) fn open_row(s: &mut State, row: &str, tx: &mut Tx) -> bool {
    let on_screen = s.flight.as_ref().filter(|flight| s.send_origin.is_some() && flight.conversation_id.is_none())
        .map(|flight| format!("pending:{}", flight.teammate_id));
    if on_screen.as_deref() == Some(row) {
        // Settings and the other covering pages leave it attached.
        if !pages::is(s, pages::Page::Conversation) { pages::show(s, pages::Page::Conversation); }
        return true;
    }
    let found = s.detached_sends.iter().enumerate()
        .find_map(|(at, send)| send.row().filter(|(id, _)| id == row).map(|(_, flight)| (at, flight.teammate_id.clone())));
    let Some((at, teammate)) = found else { return false };
    let Some(index) = s.teammates.iter().position(|mate| mate.id == teammate) else {
        s.status = "That teammate is no longer in the team.".into();
        s.status_tone = StatusTone::Muted;
        return true;
    };
    // Off the list before what is on screen joins it.
    let send = s.detached_sends.remove(at);
    let previous = conversation_draft_key(s);
    tx.settle();
    leave_ledger(s);
    pages::show_without_draft(s, pages::Page::Conversation);
    // A queue press still being saved belongs to the start it was made on, though both boxes share a key.
    s.page_visit = s.page_visit.wrapping_add(1);
    // A start on screen is left like any other conversation, and gets a row of its own.
    crate::detach(s);
    if let Some(key) = &previous { s.diff_notes.put(key); }
    s.own_turn = None;
    s.picks.remove(&teammate);
    s.model_menu = None;
    s.mode_menu = false;
    s.tagged.clear();
    s.at_dismissed = None;
    s.selected = index;
    s.conversations.insert(teammate.clone(), Conversation::default());

    s.composer_mode = send.start.mode.clone();
    s.send_origin = Some(send.origin);
    s.send_start = send.start;
    s.flight = send.flight;
    // The same slot, answered or not: the next poll reads it as the start on screen.
    s.sending = send.request;
    s.window_send_id = send.window_send_id;
    if send.queued.is_some() {
        s.queue_in_flight = send.queued;
        s.queue_originals = send.originals;
    }
    s.scout.in_flight_comment_card = send.scout;
    s.stop_when_named = send.stop_when_named;
    set_status(s, &teammate, "Sending…", StatusTone::Muted);
    if s.stop_when_named.is_some() { s.status = "Stopping…".into(); }
    switch_recent_draft(s, previous);
    s.diff_notes.switch(conversation_draft_key(s));
    tx.scroll_to_bottom("messages");
    true
}

/// A transport failure is not the host saying that nothing started. The record can still arrive.
pub(super) fn unconfirmed(error: &str) -> bool {
    error.starts_with("Locust's engine did not answer:")
        || error.starts_with("The request could not reach Locust's engine:")
        || error == "Locust's engine gave an answer that could not be read."
        || error == "The engine's message has no conversationId."
        || error == "Locust answered with something that isn't JSON."
        || error == engine::DOWN
}

pub(super) fn unconfirmed_note(error: &str) -> String {
    format!("Send not confirmed. Check the conversation before sending again. {error}")
}

pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    let mut old = std::mem::take(&mut s.detached_sends);
    let before = old.len();
    old.retain_mut(|send| {
        // Check pending first. The answer could land between two queries; reading in reverse would drop it.
        if send.request.is_pending() { return true; }
        let Some(result) = send.request.take() else { return false };
        changed = true;
        match result {
            Ok(started) => {
                issue_list::reload_on_receipt(s);
                if let Some((card, teammate, _)) = send.scout.take() {
                    scout_cards::sent_comment(s, card, started.conversation_id.clone(), teammate);
                }
                if let Some(key) = &send.origin.queue_key {
                    queue_accepted(s, key, &started.conversation_id);
                }
                if send.stop_when_named.take().is_some() {
                    stop_away(s, started.conversation_id.clone());
                }
                // Only the list receives a late success. The attached branch in main owns the visible pane.
                refresh_recent(s);
            }
            Err(error) => {
                thread_view::forget_run_folders();
                let unconfirmed = unconfirmed(&error);
                let held = send.queued.take().is_some_and(|row| {
                    let originals = std::mem::take(&mut send.originals);
                    if unconfirmed {
                        composer_wiring::keep_unacknowledged(s, row, originals);
                        true
                    } else {
                        composer_wiring::requeue_detached(s, row, originals, &error)
                    }
                });
                let key = &send.origin.draft_key;
                if unconfirmed {
                    refresh_recent(s);
                    s.send_refusals.insert(key.clone(), unconfirmed_note(&error));
                } else if !held && !send.from_card {
                    return_draft(s, &send.origin, &error);
                } else {
                    s.send_refusals.insert(key.clone(), error);
                }
            }
        }
        false
    });
    changed |= before != old.len();
    s.detached_sends = old;
    changed |= poll_stops(s);
    changed
}

/// A Stop sent for a start the person had left. It has a slot of its own: `State::stopping` is the Stop of the
/// conversation on screen, which draws it, and a second request there would drop the first.
pub(super) struct AwayStop {
    conversation: String,
    answer: Latest<Result<String, String>>,
}

/// App.tsx:6139-6162: stopped while it was still starting, so its turn is cancelled as soon as it has a name, whatever
/// is on screen. A start opened again took its press with it (`open_row`), and `stop_press_ui::named` sends that one.
fn stop_away(s: &mut State, conversation: String) {
    let native = s.engine == Some(Kind::Native);
    // Both marks hold one conversation. The one on screen keeps its own.
    let shown = s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.as_ref());
    if s.stopped_by_you.is_none() || s.stopped_by_you.as_ref() != shown {
        s.stopped_by_you = Some(conversation.clone());
    }
    // Opened before its turn has ended, it does not offer Stop again. Through the door this mark is a conversation,
    // not a turn, and would still be there for a later turn.
    if native && !stop_press_ui::acknowledged_here(s) {
        s.stop_acknowledged = Some(conversation.clone());
    }
    let answer = s.send_waker.clone().map(Latest::new).unwrap_or_default();
    answer.request(conversation.clone(), move |id| stop_press_ui::stop_by_id(native, &id));
    s.away_stops.push(AwayStop { conversation, answer });
}

/// A Stop that failed says so where a failed Stop always does. One that was taken says nothing: what is on screen is
/// another conversation's.
fn poll_stops(s: &mut State) -> bool {
    let mut changed = false;
    for stop in std::mem::take(&mut s.away_stops) {
        if stop.answer.is_pending() {
            s.away_stops.push(stop);
            continue;
        }
        changed = true;
        if let Some(Err(error)) = stop.answer.take() {
            // It may still be running, so Stop is offered on it again.
            if s.stop_acknowledged.as_ref() == Some(&stop.conversation) { s.stop_acknowledged = None; }
            // App.tsx:6148: a run that ended by itself first gets no words, and these would be read as the shown one's.
            if error == stop_press_ui::ALREADY_ENDED { continue; }
            s.status = error;
            s.status_tone = StatusTone::Red;
        }
    }
    changed
}

pub(super) const RETURNED_ELSEWHERE: &str =
    "Your last message was not sent. It is back in the box of the conversation you wrote it in.";

/// Composer.tsx:1323–1340 receives the send's original words and files, not the assembled host prompt.
pub(super) fn return_draft(s: &mut State, origin: &Origin, why: &str) {
    // boxDrafts.ts:142–148: a later start's row is not this send's box, even from the same place.
    let later_start = on_a_starting_row(s, &origin.draft_key);
    if !later_start && conversation_draft_key(s).as_ref() == Some(&origin.draft_key) {
        let text = composer::Drafts::restored_text(&origin.words, &s.draft.text);
        s.draft.replace_text(text);
        // The live box gets the same attachment list that was cleared on Send.
        if let Some(files) = &origin.files { s.attached.clone_from(files); }
        s.draft_return_note = Some(why.to_owned());
    } else {
        let files = origin.files.as_deref().unwrap_or_default();
        if later_start {
            s.drafts.hold(&origin.draft_key, &origin.words, files, why);
        } else {
            s.drafts.return_to(&origin.draft_key, &origin.words, files, Some(why));
        }
        if matches!(s.page, pages::Page::Home | pages::Page::Conversation) {
            s.draft_return_note = Some(RETURNED_ELSEWHERE.to_owned());
        }
    }
}

pub(super) fn queue_accepted(s: &mut State, from: &str, to: &str) {
    s.queue_rows = composer::queue::requeued_rows(&s.queue_rows, from, to);
    if s.queue_send_now.as_deref() == Some(from) {
        s.queue_send_now = Some(to.to_owned());
    }
    persist_queue(s);
}

pub(super) fn refusal(s: &State) -> Option<&String> {
    let key = conversation_draft_key(s)?;
    // The note is about an earlier send, not the one now starting in this box.
    if on_a_starting_row(s, &key) { return None; }
    s.send_refusals.get(&key)
}
